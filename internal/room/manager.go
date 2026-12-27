package room

import (
	"fmt"
	"log"
	"math/rand"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"
)

type Manager struct {
	mu        sync.Mutex
	rooms     map[string]*Room
	subnetSeq int
	dataDir   string
}

func NewManager(dataDir string) (*Manager, error) {
	if strings.TrimSpace(dataDir) == "" {
		dataDir = "./data/rooms"
	}
	abs, err := filepath.Abs(dataDir)
	if err != nil {
		return nil, fmt.Errorf("解析dataDir失败: %w", err)
	}
	if err := os.MkdirAll(abs, 0o755); err != nil {
		return nil, fmt.Errorf("创建目录失败 %s: %w", abs, err)
	}
	return &Manager{
		rooms:     make(map[string]*Room),
		subnetSeq: 0,
		dataDir:   abs,
	}, nil
}

func (m *Manager) DataDir() string { return m.dataDir }

type CreateResult struct {
	RoomCode   string `json:"room_code"`
	SubnetBase string `json:"subnet_base"`
	VirtualIP  string `json:"virtual_ip"`
}

type JoinResult struct {
	RoomCode   string `json:"room_code"`
	SubnetBase string `json:"subnet_base"`
	VirtualIP  string `json:"virtual_ip"`
}

// 创建新房间 (っ˘ڡ˘ς)
func (m *Manager) CreateRoom(username, realIP string) (*CreateResult, error) {
	if strings.TrimSpace(username) == "" {
		return nil, fmt.Errorf("username 不能为空")
	}

	m.mu.Lock()
	defer m.mu.Unlock()

	var code string
	for i := 0; i < 100; i++ {
		code = generateRoomCode()
		if _, exists := m.rooms[code]; !exists {
			break
		}
	}
	if code == "" {
		return nil, fmt.Errorf("生成房间代码失败")
	}

	m.subnetSeq++
	subnetBase := fmt.Sprintf("10.%d.1.", m.subnetSeq)

	room := newRoom(code, subnetBase)
	vip, err := room.Alloc().Allocate()
	if err != nil {
		return nil, fmt.Errorf("分配IP失败: %w", err)
	}
	room.addMember(newMember(username, vip, realIP))
	m.rooms[code] = room

	if err := room.writeState(m.dataDir); err != nil {
		log.Printf("[SCVLAN][ROOM][WARN] 持久化失败 %s: %v", code, err)
	}

	log.Printf("[SCVLAN][ROOM][CREATE] %s 网段=%s 创建者=%s(%s) IP=%s",
		code, subnetBase, username, realIP, vip)

	return &CreateResult{
		RoomCode:   code,
		SubnetBase: subnetBase,
		VirtualIP:  vip,
	}, nil
}

func (m *Manager) JoinRoom(roomCode, username, realIP string) (*JoinResult, error) {
	roomCode = strings.ToUpper(strings.TrimSpace(roomCode))
	if roomCode == "" {
		return nil, fmt.Errorf("room_code 不能为空")
	}
	if strings.TrimSpace(username) == "" {
		return nil, fmt.Errorf("username 不能为空")
	}

	m.mu.Lock()
	defer m.mu.Unlock()

	room, ok := m.rooms[roomCode]
	if !ok {
		return nil, fmt.Errorf("房间 %s 不存在", roomCode)
	}

	if dup := room.findMemberByUsername(username); dup != nil {
		log.Printf("[SCVLAN][ROOM][JOIN][DUP] %s 用户=%s 已存在 IP=%s",
			roomCode, username, dup.VirtualIP)
		return &JoinResult{
			RoomCode:   roomCode,
			SubnetBase: room.SubnetBase,
			VirtualIP:  dup.VirtualIP,
		}, nil
	}

	vip, err := room.Alloc().Allocate()
	if err != nil {
		return nil, fmt.Errorf("分配IP失败: %w", err)
	}
	room.addMember(newMember(username, vip, realIP))

	if err := room.writeState(m.dataDir); err != nil {
		log.Printf("[SCVLAN][ROOM][WARN] 持久化失败 %s: %v", roomCode, err)
	}

	log.Printf("[SCVLAN][ROOM][JOIN] %s 用户=%s(%s) IP=%s 总成员=%d",
		roomCode, username, realIP, vip, room.count())

	return &JoinResult{
		RoomCode:   roomCode,
		SubnetBase: room.SubnetBase,
		VirtualIP:  vip,
	}, nil
}

func (m *Manager) ListMembers(roomCode string) ([]*Member, error) {
	roomCode = strings.ToUpper(strings.TrimSpace(roomCode))

	m.mu.Lock()
	defer m.mu.Unlock()

	room, ok := m.rooms[roomCode]
	if !ok {
		return nil, fmt.Errorf("房间 %s 不存在", roomCode)
	}
	return room.listMembers(), nil
}

func (m *Manager) LeaveRoom(roomCode, virtualIP string) error {
	roomCode = strings.ToUpper(strings.TrimSpace(roomCode))
	virtualIP = strings.TrimSpace(virtualIP)
	if roomCode == "" || virtualIP == "" {
		return fmt.Errorf("room_code 和 virtual_ip 不能为空")
	}

	m.mu.Lock()
	defer m.mu.Unlock()

	room, ok := m.rooms[roomCode]
	if !ok {
		return fmt.Errorf("房间 %s 不存在", roomCode)
	}

	member := room.removeMember(virtualIP)
	if member == nil {
		log.Printf("[SCVLAN][ROOM][LEAVE][NOMATCH] %s IP=%s 没找到(可能重复退出)",
			roomCode, virtualIP)
		return nil
	}

	room.Alloc().Release(member.VirtualIP)
	log.Printf("[SCVLAN][ROOM][LEAVE] %s 用户=%s(%s) IP=%s 剩余=%d",
		roomCode, member.Username, member.RealIP, member.VirtualIP, room.count())

	if room.count() == 0 {
		room.removeState(m.dataDir)
		delete(m.rooms, roomCode)
		log.Printf("[SCVLAN][ROOM][DESTROY] %s 无人,销毁", roomCode)
	} else {
		_ = room.writeState(m.dataDir)
	}
	return nil
}

type HeartbeatInfo struct {
	UDPPort    int
	IPv6       string
	HasIPv6    bool
	PublicIP   string
	PublicPort int
}

func (m *Manager) Heartbeat(roomCode, virtualIP string, info HeartbeatInfo) {
	roomCode = strings.ToUpper(strings.TrimSpace(roomCode))
	virtualIP = strings.TrimSpace(virtualIP)
	if roomCode == "" || virtualIP == "" {
		return
	}

	m.mu.Lock()
	defer m.mu.Unlock()

	room, ok := m.rooms[roomCode]
	if !ok {
		return
	}
	if mem, ok := room.members[virtualIP]; ok {
		mem.LastSeen = time.Now()
		if info.UDPPort > 0 {
			mem.UDPPort = info.UDPPort
		}
		mem.HasIPv6 = info.HasIPv6
		if info.IPv6 != "" {
			mem.IPv6 = info.IPv6
		}
		if info.PublicIP != "" {
			mem.PublicIP = info.PublicIP
		}
		if info.PublicPort > 0 {
			mem.PublicPort = info.PublicPort
		}
	}
}

// 清理没心跳的僵尸 ʕノ•ᴥ•ʔノ
func (m *Manager) reapStaleMembers(timeout time.Duration) {
	m.mu.Lock()
	defer m.mu.Unlock()

	now := time.Now()
	for code, room := range m.rooms {
		stale := room.listMembers()
		for _, member := range stale {
			if now.Sub(member.LastSeen) > timeout {
				room.removeMember(member.VirtualIP)
				room.Alloc().Release(member.VirtualIP)
				log.Printf("[SCVLAN][ROOM][REAP] %s 用户=%s(%s) 心跳超时(%.0fs),踢出",
					code, member.Username, member.VirtualIP, timeout.Seconds())
			}
		}
		if room.count() == 0 {
			room.removeState(m.dataDir)
			delete(m.rooms, code)
			log.Printf("[SCVLAN][ROOM][DESTROY] %s 无人,销毁", code)
		} else {
			_ = room.writeState(m.dataDir)
		}
	}
}

func (m *Manager) ReaperLoop(interval, timeout time.Duration) {
	log.Printf("[SCVLAN][REAPER] 启动, 间隔=%.0fs 超时=%.0fs",
		interval.Seconds(), timeout.Seconds())
	ticker := time.NewTicker(interval)
	defer ticker.Stop()
	for range ticker.C {
		m.reapStaleMembers(timeout)
	}
}

func (m *Manager) RoomsCount() int {
	m.mu.Lock()
	defer m.mu.Unlock()
	return len(m.rooms)
}

func (m *Manager) HasMember(roomCode, virtualIP string) bool {
	roomCode = strings.ToUpper(strings.TrimSpace(roomCode))
	virtualIP = strings.TrimSpace(virtualIP)
	m.mu.Lock()
	defer m.mu.Unlock()
	room, ok := m.rooms[roomCode]
	if !ok {
		return false
	}
	_, exist := room.members[virtualIP]
	return exist
}

func (m *Manager) SubnetOf(roomCode string) (string, error) {
	roomCode = strings.ToUpper(strings.TrimSpace(roomCode))
	m.mu.Lock()
	defer m.mu.Unlock()
	room, ok := m.rooms[roomCode]
	if !ok {
		return "", fmt.Errorf("房间 %s 不存在", roomCode)
	}
	return room.SubnetBase, nil
}

func (m *Manager) UsedIPCount() int {
	m.mu.Lock()
	defer m.mu.Unlock()
	n := 0
	for _, r := range m.rooms {
		n += r.Alloc().UsedCount()
	}
	return n
}

// 关掉所有房间并清掉JSON
func (m *Manager) DestroyAll() int {
	m.mu.Lock()
	defer m.mu.Unlock()
	n := len(m.rooms)
	for code, room := range m.rooms {
		room.removeState(m.dataDir)
		delete(m.rooms, code)
	}
	log.Printf("[SCVLAN][SHUTDOWN] 销毁全部 %d 个房间, 清空 %s", n, m.dataDir)
	return n
}

const codeAlphabet = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789"

func generateRoomCode() string {
	r := rand.New(rand.NewSource(time.Now().UnixNano() + rand.Int63()))
	var b strings.Builder
	b.WriteString("SCVLAN-")
	for i := 0; i < 3; i++ {
		b.WriteByte(codeAlphabet[r.Intn(len(codeAlphabet))])
	}
	b.WriteByte('-')
	for i := 0; i < 3; i++ {
		b.WriteByte(codeAlphabet[r.Intn(len(codeAlphabet))])
	}
	return b.String()
}

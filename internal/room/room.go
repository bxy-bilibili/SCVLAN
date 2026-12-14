//房间结构qwq
package room

import (
	"encoding/json"
	"log"
	"os"
	"path/filepath"
	"scvlan-signaling/internal/ipalloc"
	"sync"
	"time"
)

//房间qwq
type Room struct {
	Code       string             `json:"room_code"`
	SubnetBase string             `json:"subnet_base"`
	CreatedAt  time.Time          `json:"created_at"`
	allocator  *ipalloc.Allocator
	members    map[string]*Member
	mu         sync.RWMutex
}

//新建房间qwq
func newRoom(code, subnetBase string) *Room {
	return &Room{
		Code:       code,
		SubnetBase: subnetBase,
		CreatedAt:  time.Now(),
		allocator:  ipalloc.New(subnetBase),
		members:    make(map[string]*Member),
	}
}

//拿分配器qwq
func (r *Room) Alloc() *ipalloc.Allocator { return r.allocator }

//加成员qwq
func (r *Room) addMember(m *Member) {
	r.mu.Lock()
	defer r.mu.Unlock()
	r.members[m.VirtualIP] = m
}

//删成员qwq
func (r *Room) removeMember(virtualIP string) *Member {
	r.mu.Lock()
	defer r.mu.Unlock()
	m, ok := r.members[virtualIP]
	if !ok {
		return nil
	}
	delete(r.members, virtualIP)
	return m
}

//查IP存在qwq
func (r *Room) hasMember(virtualIP string) bool {
	r.mu.RLock()
	defer r.mu.RUnlock()
	_, ok := r.members[virtualIP]
	return ok
}

//按用户名查qwq
func (r *Room) findMemberByUsername(username string) *Member {
	r.mu.RLock()
	defer r.mu.RUnlock()
	for _, m := range r.members {
		if m.Username == username {
			return m
		}
	}
	return nil
}

//成员列表qwq
func (r *Room) listMembers() []*Member {
	r.mu.RLock()
	defer r.mu.RUnlock()
	out := make([]*Member, 0, len(r.members))
	for _, m := range r.members {
		out = append(out, m)
	}
	return out
}

//成员数qwq
func (r *Room) count() int {
	r.mu.RLock()
	defer r.mu.RUnlock()
	return len(r.members)
}

//JSON文件路径qwq
func (r *Room) StateFile(dataDir string) string {
	return filepath.Join(dataDir, r.Code+".json")
}

//序列化快照qwq
type jsonSnapshot struct {
	RoomCode   string    `json:"room_code"`
	SubnetBase string    `json:"subnet_base"`
	CreatedAt  time.Time `json:"created_at"`
	Members    []*Member `json:"members"`
}

//写JSONqwq
func (r *Room) writeState(dataDir string) error {
	r.mu.RLock()
	snap := jsonSnapshot{
		RoomCode:   r.Code,
		SubnetBase: r.SubnetBase,
		CreatedAt:  r.CreatedAt,
		Members:    make([]*Member, 0, len(r.members)),
	}
	for _, m := range r.members {
		snap.Members = append(snap.Members, m)
	}
	r.mu.RUnlock()

	path := r.StateFile(dataDir)
	tmp := path + ".tmp"

	data, err := json.MarshalIndent(snap, "", "  ")
	if err != nil {
		return err
	}
	if err := os.WriteFile(tmp, data, 0o644); err != nil {
		return err
	}
	if err := os.Rename(tmp, path); err != nil {
		os.Remove(tmp)
		return err
	}
	log.Printf("[SCVLAN][ROOM] 持久化 %s -> %s", r.Code, path)
	return nil
}

//删JSONqwq
func (r *Room) removeState(dataDir string) {
	path := r.StateFile(dataDir)
	if err := os.Remove(path); err != nil && !os.IsNotExist(err) {
		log.Printf("[SCVLAN][ROOM][WARN] 删除失败 %s: %v", path, err)
	} else {
		log.Printf("[SCVLAN][ROOM] 已删除 %s", path)
	}
}

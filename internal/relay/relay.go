package relay

import (
	"bytes"
	"context"
	"fmt"
	"net"
	"strings"
	"sync"
	"time"
)

const maxInbox = 1024

type inbox struct {
	queue  [][]byte
	notify chan struct{}
}

// HTTP 长轮询中转队列 qwq
type Hub struct {
	mu      sync.Mutex
	inboxes map[string]*inbox
}

func NewHub() *Hub {
	return &Hub{inboxes: make(map[string]*inbox)}
}

func inboxKey(room, vip string) string {
	return strings.ToUpper(strings.TrimSpace(room)) + "|" + strings.TrimSpace(vip)
}

func (h *Hub) getInbox(key string) *inbox {
	if ib, ok := h.inboxes[key]; ok {
		return ib
	}
	ib := &inbox{notify: make(chan struct{}, 1)}
	h.inboxes[key] = ib
	return ib
}

func (h *Hub) Push(room, toVip string, pkt []byte) bool {
	if len(pkt) == 0 {
		return false
	}
	key := inboxKey(room, toVip)
	h.mu.Lock()
	ib := h.getInbox(key)
	if len(ib.queue) >= maxInbox {
		ib.queue = ib.queue[1:]
	}
	cp := make([]byte, len(pkt))
	copy(cp, pkt)
	ib.queue = append(ib.queue, cp)
	h.mu.Unlock()
	select {
	case ib.notify <- struct{}{}:
	default:
	}
	return true
}

func (h *Hub) Poll(ctx context.Context, room, vip string, max int, timeout time.Duration) [][]byte {
	if max <= 0 {
		max = 128
	}
	key := inboxKey(room, vip)
	h.mu.Lock()
	ib := h.getInbox(key)
	h.mu.Unlock()

	timer := time.NewTimer(timeout)
	defer timer.Stop()
	for {
		h.mu.Lock()
		if n := len(ib.queue); n > 0 {
			if n > max {
				n = max
			}
			out := make([][]byte, n)
			copy(out, ib.queue[:n])
			ib.queue = ib.queue[n:]
			h.mu.Unlock()
			return out
		}
		h.mu.Unlock()

		select {
		case <-ctx.Done():
			return nil
		case <-timer.C:
			return nil
		case <-ib.notify:
		}
	}
}

// UDP 中转: SCVPR1 <room> <vip>\n + 原始IPv4包 qwq
type UDPServer struct {
	conn     *net.UDPConn
	isMember func(room, vip string) bool
	mu       sync.Mutex
	peers    map[string]*udpPeer
}

type udpPeer struct {
	addr *net.UDPAddr
	last time.Time
}

func StartUDP(port int, isMember func(room, vip string) bool) (*UDPServer, error) {
	conn, err := net.ListenUDP("udp4", &net.UDPAddr{IP: net.IPv4zero, Port: port})
	if err != nil {
		return nil, err
	}
	s := &UDPServer{
		conn:     conn,
		isMember: isMember,
		peers:    make(map[string]*udpPeer),
	}
	go s.serve()
	return s, nil
}

func (s *UDPServer) Close() {
	if s != nil && s.conn != nil {
		_ = s.conn.Close()
	}
}

func (s *UDPServer) serve() {
	buf := make([]byte, 65535)
	lastClean := time.Now()
	for {
		n, from, err := s.conn.ReadFromUDP(buf)
		if err != nil {
			return
		}
		now := time.Now()
		if now.Sub(lastClean) > 30*time.Second {
			lastClean = now
			s.cleanup(now)
		}
		room, vip, payload, ok := parseFrame(buf[:n])
		if !ok || !s.isMember(room, vip) {
			continue
		}
		key := inboxKey(room, vip)
		s.mu.Lock()
		s.peers[key] = &udpPeer{addr: from, last: now}
		s.mu.Unlock()

		if len(payload) < 20 || (payload[0]>>4) != 4 {
			continue // 登记包
		}
		dst := fmt.Sprintf("%d.%d.%d.%d", payload[16], payload[17], payload[18], payload[19])
		if dst == vip || !s.isMember(room, dst) {
			continue
		}
		s.mu.Lock()
		peer := s.peers[inboxKey(room, dst)]
		s.mu.Unlock()
		if peer == nil {
			continue
		}
		header := fmt.Sprintf("SCVPR1 %s %s\n", room, vip)
		frame := make([]byte, 0, len(header)+len(payload))
		frame = append(frame, header...)
		frame = append(frame, payload...)
		_, _ = s.conn.WriteToUDP(frame, peer.addr)
	}
}

func (s *UDPServer) cleanup(now time.Time) {
	s.mu.Lock()
	defer s.mu.Unlock()
	for k, p := range s.peers {
		if now.Sub(p.last) > 120*time.Second {
			delete(s.peers, k)
		}
	}
}

func parseFrame(b []byte) (room, vip string, payload []byte, ok bool) {
	if !bytes.HasPrefix(b, []byte("SCVPR1 ")) {
		return "", "", nil, false
	}
	i := bytes.IndexByte(b, '\n')
	if i < 0 {
		return "", "", nil, false
	}
	fields := strings.Fields(string(b[len("SCVPR1 "):i]))
	if len(fields) < 2 {
		return "", "", nil, false
	}
	return strings.ToUpper(fields[0]), fields[1], b[i+1:], true
}

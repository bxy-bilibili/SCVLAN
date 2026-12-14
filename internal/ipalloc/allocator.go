//IP分配器qwq
package ipalloc

import (
	"fmt"
	"net"
	"sync"
)

const (
	startSuffix = 2
	endSuffix   = 254
)

//分配器结构体qwq
type Allocator struct {
	mu         sync.Mutex
	base       string
	used       map[int]bool
	nextSuffix int
}

//创建分配器qwq
func New(base string) *Allocator {
	return &Allocator{
		base:       base,
		used:       make(map[int]bool),
		nextSuffix: startSuffix,
	}
}

//拿网段前缀qwq
func (a *Allocator) Base() string { return a.base }

//分配IPqwq
func (a *Allocator) Allocate() (string, error) {
	a.mu.Lock()
	defer a.mu.Unlock()

	for suffix := a.nextSuffix; suffix <= endSuffix; suffix++ {
		if !a.used[suffix] {
			a.used[suffix] = true
			a.nextSuffix = suffix + 1
			return fmt.Sprintf("%s%d", a.base, suffix), nil
		}
	}
	for suffix := startSuffix; suffix < a.nextSuffix; suffix++ {
		if !a.used[suffix] {
			a.used[suffix] = true
			a.nextSuffix = suffix + 1
			return fmt.Sprintf("%s%d", a.base, suffix), nil
		}
	}
	return "", fmt.Errorf("网段 %s0/24 已耗尽", a.base)
}

//释放IPqwq
func (a *Allocator) Release(ip string) {
	a.mu.Lock()
	defer a.mu.Unlock()
	suffix, ok := parseSuffix(ip)
	if !ok {
		return
	}
	delete(a.used, suffix)
	if suffix < a.nextSuffix {
		a.nextSuffix = suffix
	}
}

//已分配数qwq
func (a *Allocator) UsedCount() int {
	a.mu.Lock()
	defer a.mu.Unlock()
	return len(a.used)
}

//解析尾号qwq
func parseSuffix(ip string) (int, bool) {
	parsed := net.ParseIP(ip)
	if parsed == nil {
		return 0, false
	}
	ipv4 := parsed.To4()
	if ipv4 == nil {
		return 0, false
	}
	return int(ipv4[3]), true
}

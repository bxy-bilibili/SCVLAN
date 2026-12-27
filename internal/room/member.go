package room

import "time"

type Member struct {
	Username   string    `json:"username"`
	VirtualIP  string    `json:"virtual_ip"`
	RealIP     string    `json:"real_ip,omitempty"`
	UDPPort    int       `json:"udp_port,omitempty"`
	IPv6       string    `json:"ipv6,omitempty"`
	HasIPv6    bool      `json:"has_ipv6"`
	PublicIP   string    `json:"public_ip,omitempty"`
	PublicPort int       `json:"public_port,omitempty"`
	JoinedAt   time.Time `json:"joined_at"`
	LastSeen   time.Time `json:"last_seen"`
}

func newMember(username, virtualIP, realIP string) *Member {
	now := time.Now()
	return &Member{
		Username:  username,
		VirtualIP: virtualIP,
		RealIP:    realIP,
		JoinedAt:  now,
		LastSeen:  now,
	}
}

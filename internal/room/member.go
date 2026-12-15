package room

import "time"

type Member struct {
	Username  string    `json:"username"`
	VirtualIP string    `json:"virtual_ip"`
	RealIP    string    `json:"real_ip,omitempty"`
	UDPPort   int       `json:"udp_port,omitempty"`
	JoinedAt  time.Time `json:"joined_at"`
	LastSeen  time.Time `json:"last_seen"`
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

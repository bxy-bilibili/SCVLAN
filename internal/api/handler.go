package api

import (
	"net/http"
	"scvlan-signaling/internal/relay"
	"scvlan-signaling/internal/room"
	"time"

	"github.com/gin-gonic/gin"
)

type Handler struct {
	Rooms        *room.Manager
	Relay        *relay.Hub
	RelayMode    string
	RelayUDPPort int
}

func NewHandler(rooms *room.Manager) *Handler {
	return &Handler{Rooms: rooms}
}

func clientIP(c *gin.Context) string { return c.ClientIP() }

type errorResp struct {
	Error string `json:"error"`
}

func bindError(c *gin.Context, err error) bool {
	if err != nil {
		c.JSON(http.StatusBadRequest, errorResp{Error: err.Error()})
		return true
	}
	return false
}

func fail(c *gin.Context, httpCode int, msg string) {
	c.JSON(httpCode, errorResp{Error: msg})
}

type createRoomReq struct {
	Username string `json:"username" binding:"required"`
}

func (h *Handler) CreateRoom(c *gin.Context) {
	var req createRoomReq
	if err := c.ShouldBindJSON(&req); bindError(c, err) {
		return
	}
	res, err := h.Rooms.CreateRoom(req.Username, clientIP(c))
	if err != nil {
		fail(c, http.StatusInternalServerError, err.Error())
		return
	}
	c.JSON(http.StatusOK, res)
}

type joinRoomReq struct {
	RoomCode string `json:"room_code" binding:"required"`
	Username string `json:"username" binding:"required"`
}

func (h *Handler) JoinRoom(c *gin.Context) {
	var req joinRoomReq
	if err := c.ShouldBindJSON(&req); bindError(c, err) {
		return
	}
	res, err := h.Rooms.JoinRoom(req.RoomCode, req.Username, clientIP(c))
	if err != nil {
		fail(c, http.StatusBadRequest, err.Error())
		return
	}
	c.JSON(http.StatusOK, res)
}

type listMembersResp struct {
	RoomCode string         `json:"room_code"`
	Members  []*room.Member `json:"members"`
}

func (h *Handler) ListMembers(c *gin.Context) {
	code := c.Param("room_code")
	members, err := h.Rooms.ListMembers(code)
	if err != nil {
		fail(c, http.StatusNotFound, err.Error())
		return
	}
	c.JSON(http.StatusOK, listMembersResp{RoomCode: code, Members: members})
}

type leaveRoomReq struct {
	RoomCode  string `json:"room_code" binding:"required"`
	VirtualIP string `json:"virtual_ip" binding:"required"`
}

func (h *Handler) LeaveRoom(c *gin.Context) {
	var req leaveRoomReq
	if err := c.ShouldBindJSON(&req); bindError(c, err) {
		return
	}
	if err := h.Rooms.LeaveRoom(req.RoomCode, req.VirtualIP); err != nil {
		fail(c, http.StatusBadRequest, err.Error())
		return
	}
	c.JSON(http.StatusOK, gin.H{"ok": true})
}

type heartbeatReq struct {
	RoomCode   string `json:"room_code" binding:"required"`
	VirtualIP  string `json:"virtual_ip" binding:"required"`
	UDPPort    int    `json:"udp_port"`
	IPv6       string `json:"ipv6"`
	HasIPv6    bool   `json:"has_ipv6"`
	PublicIP   string `json:"public_ip"`
	PublicPort int    `json:"public_port"`
}

func (h *Handler) Heartbeat(c *gin.Context) {
	var req heartbeatReq
	if err := c.ShouldBindJSON(&req); bindError(c, err) {
		return
	}
	h.Rooms.Heartbeat(req.RoomCode, req.VirtualIP, room.HeartbeatInfo{
		UDPPort:    req.UDPPort,
		IPv6:       req.IPv6,
		HasIPv6:    req.HasIPv6,
		PublicIP:   req.PublicIP,
		PublicPort: req.PublicPort,
	})
	c.JSON(http.StatusOK, gin.H{"ok": true})
}

type mappingEntry struct {
	Username   string `json:"username"`
	VirtualIP  string `json:"virtual_ip"`
	RealIP     string `json:"real_ip"`
	UDPPort    int    `json:"udp_port"`
	IPv6       string `json:"ipv6"`
	HasIPv6    bool   `json:"has_ipv6"`
	PublicIP   string `json:"public_ip"`
	PublicPort int    `json:"public_port"`
}

type mappingResp struct {
	RoomCode   string                  `json:"room_code"`
	SubnetBase string                  `json:"subnet_base"`
	Mapping    map[string]mappingEntry `json:"mapping"`
	UpdatedAt  time.Time               `json:"updated_at"`
}

func (h *Handler) Mapping(c *gin.Context) {
	code := c.Param("room_code")
	members, err := h.Rooms.ListMembers(code)
	if err != nil {
		fail(c, http.StatusNotFound, err.Error())
		return
	}
	subnet, _ := h.Rooms.SubnetOf(code)
	mapping := make(map[string]mappingEntry, len(members))
	for _, m := range members {
		mapping[m.VirtualIP] = mappingEntry{
			Username:   m.Username,
			VirtualIP:  m.VirtualIP,
			RealIP:     m.RealIP,
			UDPPort:    m.UDPPort,
			IPv6:       m.IPv6,
			HasIPv6:    m.HasIPv6,
			PublicIP:   m.PublicIP,
			PublicPort: m.PublicPort,
		}
	}
	c.JSON(http.StatusOK, mappingResp{
		RoomCode:   code,
		SubnetBase: subnet,
		Mapping:    mapping,
		UpdatedAt:  time.Now(),
	})
}

func (h *Handler) Health(c *gin.Context) {
	c.JSON(http.StatusOK, gin.H{
		"status":   "ok",
		"rooms":    h.Rooms.RoomsCount(),
		"ip_used":  h.Rooms.UsedIPCount(),
		"data_dir": h.Rooms.DataDir(),
	})
}

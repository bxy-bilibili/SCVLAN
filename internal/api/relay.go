package api

import (
	"encoding/base64"
	"fmt"
	"net/http"
	"scvlan-signaling/internal/relay"
	"strconv"
	"strings"
	"time"

	"github.com/gin-gonic/gin"
)

func (h *Handler) SetRelay(hub *relay.Hub, mode string, udpPort int) {
	h.Relay = hub
	h.RelayMode = mode
	h.RelayUDPPort = udpPort
}

func (h *Handler) RelayInfo(c *gin.Context) {
	c.JSON(http.StatusOK, gin.H{
		"mode":     h.RelayMode,
		"udp_port": h.RelayUDPPort,
	})
}

type relayPushReq struct {
	RoomCode  string   `json:"room_code" binding:"required"`
	VirtualIP string   `json:"virtual_ip" binding:"required"`
	Packets   []string `json:"packets"`
}

func (h *Handler) RelayPush(c *gin.Context) {
	var req relayPushReq
	if err := c.ShouldBindJSON(&req); bindError(c, err) {
		return
	}
	roomCode := strings.ToUpper(strings.TrimSpace(req.RoomCode))
	vip := strings.TrimSpace(req.VirtualIP)
	if !h.Rooms.HasMember(roomCode, vip) {
		fail(c, http.StatusNotFound, "成员不在房间内")
		return
	}
	if h.Relay == nil {
		fail(c, http.StatusServiceUnavailable, "中转未启用")
		return
	}
	if len(req.Packets) > 256 {
		fail(c, http.StatusBadRequest, "packets 过多")
		return
	}
	forwarded := 0
	for _, s := range req.Packets {
		raw, err := base64.StdEncoding.DecodeString(s)
		if err != nil || len(raw) < 20 || len(raw) > 4096 || (raw[0]>>4) != 4 {
			continue
		}
		dst := fmt.Sprintf("%d.%d.%d.%d", raw[16], raw[17], raw[18], raw[19])
		if dst == vip || !h.Rooms.HasMember(roomCode, dst) {
			continue
		}
		if h.Relay.Push(roomCode, dst, raw) {
			forwarded++
		}
	}
	c.JSON(http.StatusOK, gin.H{"ok": true, "forwarded": forwarded})
}

func (h *Handler) RelayPoll(c *gin.Context) {
	roomCode := strings.ToUpper(strings.TrimSpace(c.Query("room_code")))
	vip := strings.TrimSpace(c.Query("virtual_ip"))
	if roomCode == "" || vip == "" {
		fail(c, http.StatusBadRequest, "room_code 和 virtual_ip 不能为空")
		return
	}
	if !h.Rooms.HasMember(roomCode, vip) {
		fail(c, http.StatusNotFound, "成员不在房间内")
		return
	}
	if h.Relay == nil {
		fail(c, http.StatusServiceUnavailable, "中转未启用")
		return
	}
	timeoutMs, err := strconv.Atoi(c.Query("timeout"))
	if err != nil || timeoutMs <= 0 {
		timeoutMs = 15000
	}
	if timeoutMs > 25000 {
		timeoutMs = 25000
	}
	if timeoutMs < 1000 {
		timeoutMs = 1000
	}
	pkts := h.Relay.Poll(c.Request.Context(), roomCode, vip, 128, time.Duration(timeoutMs)*time.Millisecond)
	out := make([]string, 0, len(pkts))
	for _, p := range pkts {
		out = append(out, base64.StdEncoding.EncodeToString(p))
	}
	c.JSON(http.StatusOK, gin.H{"ok": true, "packets": out})
}

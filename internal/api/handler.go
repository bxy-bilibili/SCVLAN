// Package api 封装 Gin HTTP 层。
// 所有业务逻辑在 room.Manager 里，这里只做参数校验 → 调用 → 返回 JSON。
package api

import (
	"net/http"
	"scvlan-signaling/internal/room"

	"github.com/gin-gonic/gin"
)

// Handler 持有 Manager 引用。
type Handler struct {
	Rooms *room.Manager
}

// NewHandler 构造 Handler。
func NewHandler(rooms *room.Manager) *Handler {
	return &Handler{Rooms: rooms}
}

// clientIP 从 Gin 上下文提取客户端真实 IP（支持 IPv4/IPv6）。
// Gin 会优先取 X-Forwarded-For 的最后一个有效地址，其次 RemoteAddr。
func clientIP(c *gin.Context) string { return c.ClientIP() }

// -----------------------------------------------------------------------------
// 通用响应
// -----------------------------------------------------------------------------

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

// -----------------------------------------------------------------------------
// CreateRoom POST /api/room/create
// -----------------------------------------------------------------------------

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

// -----------------------------------------------------------------------------
// JoinRoom POST /api/room/join
// -----------------------------------------------------------------------------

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

// -----------------------------------------------------------------------------
// ListMembers GET /api/room/:room_code/members
// -----------------------------------------------------------------------------

type listMembersResp struct {
	RoomCode   string         `json:"room_code"`
	SubnetBase string         `json:"subnet_base"`
	Members    []*room.Member `json:"members"`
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

// -----------------------------------------------------------------------------
// LeaveRoom POST /api/room/leave
// -----------------------------------------------------------------------------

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

// -----------------------------------------------------------------------------
// Heartbeat POST /api/room/heartbeat
// -----------------------------------------------------------------------------

type heartbeatReq struct {
	RoomCode  string `json:"room_code" binding:"required"`
	VirtualIP string `json:"virtual_ip" binding:"required"`
}

func (h *Handler) Heartbeat(c *gin.Context) {
	var req heartbeatReq
	if err := c.ShouldBindJSON(&req); bindError(c, err) {
		return
	}
	h.Rooms.Heartbeat(req.RoomCode, req.VirtualIP)
	c.JSON(http.StatusOK, gin.H{"ok": true})
}

// -----------------------------------------------------------------------------
// Health GET /health
// -----------------------------------------------------------------------------

func (h *Handler) Health(c *gin.Context) {
	c.JSON(http.StatusOK, gin.H{
		"status":  "ok",
		"rooms":   h.Rooms.RoomsCount(),
		"ip_used": h.Rooms.UsedIPCount(),
		"data_dir": h.Rooms.DataDir(),
	})
}

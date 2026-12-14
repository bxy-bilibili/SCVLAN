//HTTP处理qwq
package api

import (
	"net/http"
	"scvlan-signaling/internal/room"

	"github.com/gin-gonic/gin"
)

//Handlerqwq
type Handler struct {
	Rooms *room.Manager
}

//NewHandlerqwq
func NewHandler(rooms *room.Manager) *Handler {
	return &Handler{Rooms: rooms}
}

//拿真实IPqwq
func clientIP(c *gin.Context) string { return c.ClientIP() }

//错误响应qwq
type errorResp struct {
	Error string `json:"error"`
}

//绑定错误qwq
func bindError(c *gin.Context, err error) bool {
	if err != nil {
		c.JSON(http.StatusBadRequest, errorResp{Error: err.Error()})
		return true
	}
	return false
}

//失败qwq
func fail(c *gin.Context, httpCode int, msg string) {
	c.JSON(httpCode, errorResp{Error: msg})
}

//创建房间请求qwq
type createRoomReq struct {
	Username string `json:"username" binding:"required"`
}

//CreateRoomqwq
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

//加入房间请求qwq
type joinRoomReq struct {
	RoomCode string `json:"room_code" binding:"required"`
	Username string `json:"username" binding:"required"`
}

//JoinRoomqwq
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

//成员列表响应qwq
type listMembersResp struct {
	RoomCode string         `json:"room_code"`
	Members  []*room.Member `json:"members"`
}

//ListMembersqwq
func (h *Handler) ListMembers(c *gin.Context) {
	code := c.Param("room_code")

	members, err := h.Rooms.ListMembers(code)
	if err != nil {
		fail(c, http.StatusNotFound, err.Error())
		return
	}
	c.JSON(http.StatusOK, listMembersResp{RoomCode: code, Members: members})
}

//退出请求qwq
type leaveRoomReq struct {
	RoomCode  string `json:"room_code" binding:"required"`
	VirtualIP string `json:"virtual_ip" binding:"required"`
}

//LeaveRoomqwq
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

//心跳请求qwq
type heartbeatReq struct {
	RoomCode  string `json:"room_code" binding:"required"`
	VirtualIP string `json:"virtual_ip" binding:"required"`
}

//Heartbeatqwq
func (h *Handler) Heartbeat(c *gin.Context) {
	var req heartbeatReq
	if err := c.ShouldBindJSON(&req); bindError(c, err) {
		return
	}
	h.Rooms.Heartbeat(req.RoomCode, req.VirtualIP)
	c.JSON(http.StatusOK, gin.H{"ok": true})
}

//Healthqwq
func (h *Handler) Health(c *gin.Context) {
	c.JSON(http.StatusOK, gin.H{
		"status":   "ok",
		"rooms":    h.Rooms.RoomsCount(),
		"ip_used":  h.Rooms.UsedIPCount(),
		"data_dir": h.Rooms.DataDir(),
	})
}

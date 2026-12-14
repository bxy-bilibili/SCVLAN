package api

import (
	"github.com/gin-gonic/gin"
)

func Register(engine *gin.Engine, h *Handler) {
	api := engine.Group("/api")
	{
		api.POST("/room/create", h.CreateRoom)
		api.POST("/room/join", h.JoinRoom)
		api.GET("/room/:room_code/members", h.ListMembers)
		api.POST("/room/leave", h.LeaveRoom)
		api.POST("/room/heartbeat", h.Heartbeat)
	}

	engine.GET("/health", h.Health)
}

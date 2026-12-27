package api

import (
	"github.com/gin-contrib/cors"
	"github.com/gin-gonic/gin"
)

func Register(engine *gin.Engine, h *Handler) {
	engine.Use(cors.New(cors.Config{
		AllowAllOrigins:  true,
		AllowMethods:     []string{"GET", "POST", "PUT", "DELETE", "OPTIONS"},
		AllowHeaders:     []string{"Origin", "Content-Type", "Accept"},
		ExposeHeaders:    []string{"Content-Length"},
		AllowCredentials: true,
	}))

	api := engine.Group("/api")
	{
		api.POST("/room/create", h.CreateRoom)
		api.POST("/room/join", h.JoinRoom)
		api.GET("/room/:room_code/members", h.ListMembers)
		api.GET("/room/:room_code/mapping", h.Mapping)
		api.POST("/room/leave", h.LeaveRoom)
		api.POST("/room/heartbeat", h.Heartbeat)
		api.GET("/relay/info", h.RelayInfo)
		api.POST("/relay/push", h.RelayPush)
		api.GET("/relay/poll", h.RelayPoll)
	}

	engine.GET("/health", h.Health)
}

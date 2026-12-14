package api

import (
	"net/http"
	"path/filepath"

	"github.com/gin-gonic/gin"
)

// Register 把所有 API + 前端静态页面挂到 engine 上。
// webRoot 是前端静态文件目录（绝对路径）。
func Register(engine *gin.Engine, h *Handler, webRoot string) {
	// --- API 组 ---
	api := engine.Group("/api")
	{
		api.POST("/room/create", h.CreateRoom)
		api.POST("/room/join", h.JoinRoom)
		api.GET("/room/:room_code/members", h.ListMembers)
		api.POST("/room/leave", h.LeaveRoom)
		api.POST("/room/heartbeat", h.Heartbeat)
	}

	// --- 健康检查 ---
	engine.GET("/health", h.Health)

	// --- 前端静态资源 ---
	// 根路径返回 index.html；其他静态文件按实际路径返回
	engine.GET("/", func(c *gin.Context) {
		c.File(filepath.Join(webRoot, "index.html"))
	})
	engine.StaticFS("/static", http.Dir(filepath.Join(webRoot)))
}

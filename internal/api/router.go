//路由注册qwq
package api

import (
	"net/http"
	"path/filepath"

	"github.com/gin-gonic/gin"
)

//Registerqwq
func Register(engine *gin.Engine, h *Handler, webRoot string) {
	api := engine.Group("/api")
	{
		api.POST("/room/create", h.CreateRoom)
		api.POST("/room/join", h.JoinRoom)
		api.GET("/room/:room_code/members", h.ListMembers)
		api.POST("/room/leave", h.LeaveRoom)
		api.POST("/room/heartbeat", h.Heartbeat)
	}

	engine.GET("/health", h.Health)

	engine.GET("/", func(c *gin.Context) {
		c.File(filepath.Join(webRoot, "index.html"))
	})
	engine.StaticFS("/static", http.Dir(filepath.Join(webRoot)))
}

package main

import (
	"log"
	"os"
	"path/filepath"
	"scvlan-signaling/internal/api"
	"scvlan-signaling/internal/room"
	"time"

	"github.com/gin-gonic/gin"
)

func resolveDataDir() string {
	if env := os.Getenv("SCVLAN_DATA_DIR"); env != "" {
		return env
	}
	abs, _ := filepath.Abs("data/rooms")
	return abs
}

// 启动喵 ٩(ˊᗜˋ*)و
func main() {
	dataDir := resolveDataDir()
	rooms, err := room.NewManager(dataDir)
	if err != nil {
		log.Fatalf("[SCVLAN] init room manager fail: %v", err)
	}
	log.Printf("[SCVLAN] data dir: %s", rooms.DataDir())

	// 后台清理(・ω<)★
	go rooms.ReaperLoop(10*time.Second, 60*time.Second)

	gin.SetMode(gin.ReleaseMode)
	engine := gin.New()
	engine.Use(gin.Recovery())

	api.Register(engine, api.NewHandler(rooms))

	addr := ":2026"
	log.Printf("[SCVLAN] signaling on %s", addr)
	if err := engine.Run(addr); err != nil {
		log.Fatalf("[SCVLAN] server fail: %v", err)
	}
}

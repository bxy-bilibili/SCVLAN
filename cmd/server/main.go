//入口qwq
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

//前端目录定位qwq
func resolveWebRoot() string {
	if env := os.Getenv("SCVLAN_WEB_ROOT"); env != "" {
		abs, _ := filepath.Abs(env)
		return abs
	}
	if exe, err := os.Executable(); err == nil {
		candidate := filepath.Join(filepath.Dir(exe), "..", "..", "web")
		if info, err := os.Stat(candidate); err == nil && info.IsDir() {
			abs, _ := filepath.Abs(candidate)
			return abs
		}
	}
	abs, _ := filepath.Abs("web")
	return abs
}

//持久化目录定位qwq
func resolveDataDir() string {
	if env := os.Getenv("SCVLAN_DATA_DIR"); env != "" {
		return env
	}
	abs, _ := filepath.Abs("data/rooms")
	return abs
}

//主程序qwq
func main() {
	dataDir := resolveDataDir()
	rooms, err := room.NewManager(dataDir)
	if err != nil {
		log.Fatalf("[SCVLAN] init room manager fail: %v", err)
	}
	log.Printf("[SCVLAN] data dir: %s", rooms.DataDir())

	go rooms.ReaperLoop(10*time.Second, 60*time.Second)

	gin.SetMode(gin.ReleaseMode)
	engine := gin.New()
	engine.Use(gin.Recovery())

	webRoot := resolveWebRoot()
	log.Printf("[SCVLAN] web dir: %s", webRoot)
	api.Register(engine, api.NewHandler(rooms), webRoot)

	addr := ":2026"
	log.Printf("[SCVLAN] signaling on %s", addr)
	log.Printf("[SCVLAN] desktop connects to http://localhost%s/", addr)
	if err := engine.Run(addr); err != nil {
		log.Fatalf("[SCVLAN] server fail: %v", err)
	}
}

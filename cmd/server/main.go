package main

import (
	"bufio"
	"context"
	"log"
	"net/http"
	"os"
	"os/signal"
	"path/filepath"
	"scvlan-signaling/internal/api"
	"scvlan-signaling/internal/config"
	"scvlan-signaling/internal/relay"
	"scvlan-signaling/internal/room"
	"scvlan-signaling/internal/stun"
	"strings"
	"syscall"
	"time"

	"github.com/gin-contrib/cors"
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

	go rooms.ReaperLoop(10*time.Second, 60*time.Second)

	gin.SetMode(gin.ReleaseMode)
	engine := gin.New()
	engine.Use(cors.New(cors.Config{
		AllowAllOrigins: true,
		AllowMethods:    []string{"GET", "POST", "PUT", "DELETE", "OPTIONS"},
		AllowHeaders:    []string{"Origin", "Content-Type", "Accept"},
		ExposeHeaders:   []string{"Content-Length"},
	}))
	engine.Use(gin.Recovery())

	cfg := config.Load()
	hub := relay.NewHub()
	var udpRelay *relay.UDPServer
	if cfg.RelayMode == "udp" {
		srv, err := relay.StartUDP(cfg.UDPPort, rooms.HasMember)
		if err != nil {
			log.Printf("[SCVLAN][RELAY][WARN] UDP 中转启动失败 :%d: %v", cfg.UDPPort, err)
		} else {
			udpRelay = srv
			log.Printf("[SCVLAN][RELAY] UDP 中转监听 :%d", cfg.UDPPort)
		}
	} else {
		log.Printf("[SCVLAN][RELAY] HTTP 中转已启用 /api/relay/*")
	}
	h := api.NewHandler(rooms)
	h.SetRelay(hub, cfg.RelayMode, cfg.UDPPort)
	api.Register(engine, h)

	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)

	engine.POST("/api/shutdown", func(c *gin.Context) {
		c.JSON(http.StatusOK, gin.H{"ok": true})
		go func() { time.Sleep(100 * time.Millisecond); stop() }()
	})

	addr := ":2026"
	srv := &http.Server{Addr: addr, Handler: engine}

	stunConns, err := stun.ListenAndServe("2026")
	if err != nil {
		log.Printf("[SCVLAN][STUN][WARN] 启动失败: %v", err)
	}

	go func() {
		log.Printf("[SCVLAN] signaling on %s", addr)
		if err := srv.ListenAndServe(); err != nil && err != http.ErrServerClosed {
			log.Fatalf("[SCVLAN] server fail: %v", err)
		}
	}()

	go func() {
		scanner := bufio.NewScanner(os.Stdin)
		for scanner.Scan() {
			line := strings.TrimSpace(strings.ToLower(scanner.Text()))
			if line == "stop" || line == "exit" || line == "quit" {
				log.Printf("[SCVLAN] stdin 收到 '%s', 准备退出...", line)
				stop()
				break
			}
		}
	}()

	<-ctx.Done()
	log.Printf("[SCVLAN] 收到退出信号, 关闭HTTP...")

	shutdownCtx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if err := srv.Shutdown(shutdownCtx); err != nil {
		log.Printf("[SCVLAN] HTTP shutdown 异常: %v", err)
	}

	for _, c := range stunConns {
		_ = c.Close()
	}
	if udpRelay != nil {
		udpRelay.Close()
	}
	rooms.DestroyAll()
	log.Printf("[SCVLAN] 已退出 拜拜")
}

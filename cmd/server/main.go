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
	"scvlan-signaling/internal/room"
	"strings"
	"syscall"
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
	srv := &http.Server{
		Addr:    addr,
		Handler: engine,
	}

	go func() {
		log.Printf("[SCVLAN] signaling on %s", addr)
		if err := srv.ListenAndServe(); err != nil && err != http.ErrServerClosed {
			log.Fatalf("[SCVLAN] server fail: %v", err)
		}
	}()

	// 优雅退出 qwq
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()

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

	rooms.DestroyAll()
	log.Printf("[SCVLAN] 已退出 拜拜")
}

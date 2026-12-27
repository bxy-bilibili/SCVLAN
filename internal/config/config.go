package config

import (
	"encoding/json"
	"log"
	"os"
	"path/filepath"
	"strings"
)

type Config struct {
	RelayMode string `json:"relay_mode"`
	UDPPort   int    `json:"udp_port"`
}

// 同目录 config.json, 第一次启动自动生成 qwq
func Load() *Config {
	path := configPath()
	def := &Config{RelayMode: "http", UDPPort: 20260}

	raw, err := os.ReadFile(path)
	if err != nil {
		if os.IsNotExist(err) {
			if err := writeDefault(path, def); err != nil {
				log.Printf("[SCVLAN][CONFIG][WARN] 生成 %s 失败: %v", path, err)
			} else {
				log.Printf("[SCVLAN][CONFIG] 已生成默认配置 %s", path)
			}
		} else {
			log.Printf("[SCVLAN][CONFIG][WARN] 读取 %s 失败: %v", path, err)
		}
		return def
	}

	c := &Config{RelayMode: "http", UDPPort: 20260}
	if err := json.Unmarshal(raw, c); err != nil {
		log.Printf("[SCVLAN][CONFIG][WARN] %s 格式错误, 使用默认值: %v", path, err)
		return def
	}
	c.RelayMode = strings.ToLower(strings.TrimSpace(c.RelayMode))
	if c.RelayMode != "http" && c.RelayMode != "udp" {
		log.Printf("[SCVLAN][CONFIG][WARN] relay_mode=%q 无效, 回退 http", c.RelayMode)
		c.RelayMode = "http"
	}
	if c.UDPPort <= 0 || c.UDPPort > 65535 {
		log.Printf("[SCVLAN][CONFIG][WARN] udp_port=%d 无效, 回退 20260", c.UDPPort)
		c.UDPPort = 20260
	}
	log.Printf("[SCVLAN][CONFIG] 已加载 %s relay_mode=%s udp_port=%d", path, c.RelayMode, c.UDPPort)
	return c
}

func configPath() string {
	exe, err := os.Executable()
	if err == nil {
		if dir := filepath.Dir(exe); dir != "" {
			return filepath.Join(dir, "config.json")
		}
	}
	abs, _ := filepath.Abs("config.json")
	return abs
}

func writeDefault(path string, c *Config) error {
	data, err := json.MarshalIndent(c, "", "  ")
	if err != nil {
		return err
	}
	data = append(data, '\n')
	return os.WriteFile(path, data, 0o644)
}

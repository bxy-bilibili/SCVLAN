// SCVLAN TUN 深度诊断工具 — 6 步测穿 TUN 全链路
// 管理员运行！需要 wintun.dll 在当前目录或 PATH
package main

import (
	"encoding/json"
	"flag"
	"fmt"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"sync"
	"time"

	"golang.zx2c4.com/wintun"
)

var (
	server = flag.String("server", "http://localhost:2026", "信令地址")
	dllDir = flag.String("dll", "", "wintun.dll 搜索目录 (留空=exe同目录)")
	keep   = flag.Bool("keep", false, "测试后保留 TUN 不清理")
)

type Step struct {
	No    int
	Kind  string // PASS / FAIL / SKIP / INFO
	Title string
	Msg   string
	Hint  string
	Dur   time.Duration
}

var gAdapter *wintun.Adapter
var gOnce sync.Once

func main() {
	flag.Parse()

	fmt.Println()
	fmt.Println("╭─────────────────────────────────────────────────╮")
	fmt.Println("│  SCVLAN TUN 深度诊断  v1.0                      │")
	fmt.Printf("│  GOOS=%s ARCH=%-31s│\n", runtime.GOOS, runtime.GOARCH)
	fmt.Printf("│  server=%-38s│\n", *server)
	fmt.Println("╰─────────────────────────────────────────────────╯")

	var steps []*Step

	// ─── Step 1: 环境自检 ───
	fmt.Println("\n─── 1. 环境自检 ───")
	st1 := stepEnvCheck()
	steps = append(steps, st1)
	if st1.Kind == "FAIL" {
		fmt.Println("\n⛔ 环境不满足，别往下走了")
		printSummary(steps)
		os.Exit(1)
	}

	// ─── Step 2: 创建 TUN (wintun) + netsh 设 IP ───
	fmt.Println("\n─── 2. 创建 TUN + 设置 IP ───")
	tunName, session, st2 := stepCreateTun()
	steps = append(steps, st2)
	if st2.Kind == "FAIL" {
		fmt.Println("\n⛔ TUN 创建失败，先看 wintun.dll 和管理员权限")
		printSummary(steps)
		os.Exit(1)
	}
	defer func() {
		if *keep {
			fmt.Println("\n  [keep] TUN 保留 SCVLAN-DIAG — 按 Enter 清理退出")
			_, _ = fmt.Scanln()
		}
		fmt.Println("  [cleanup] closing TUN + 删路由...")
		session.End()
		_ = gAdapter.Close()
		time.Sleep(300 * time.Millisecond)
		_ = exec.Command("route", "delete", "10.250.0.0", "mask", "255.255.255.0").Run()
		_ = exec.Command("netsh", "interface", "delete", "adapter", "name=SCVLAN-DIAG").Run()
		fmt.Println("  [cleanup] done")
	}()

	// ─── Step 3: 加系统路由 ───
	fmt.Println("\n─── 3. 注入系统路由 ───")
	subnet := "10.250.0.0/24"
	myVip := "10.250.0.42"
	steps = append(steps, stepAddRoute(tunName, subnet))

	// ─── Step 4: TUN 流量进出（ping 自己） ───
	fmt.Println("\n─── 4. TUN 流量进出测试 ───")
	steps = append(steps, stepTunTraffic(session, myVip))

	// ─── Step 5: 后端 API ───
	fmt.Println("\n─── 5. 后端 API 联通 ───")
	steps = append(steps, stepBackend(*server)...)

	// ─── Step 6: 深度注入（写 IP 包进 TUN RX） ───
	fmt.Println("\n─── 6. 深度注入：写 IP 包到 TUN ───")
	steps = append(steps, stepDeepProbe(session, myVip))

	printSummary(steps)
}

// ═══════════════════════════════════════════════════════════════
// Step 1
// ═══════════════════════════════════════════════════════════════
func stepEnvCheck() *Step {
	t0 := time.Now()
	s := &Step{No: 1, Kind: "PASS", Title: "环境自检"}

	if runtime.GOOS != "windows" {
		s.Kind, s.Msg, s.Hint = "FAIL", "非 Windows 系统", "此工具只支持 Windows + Wintun"
		s.Dur = time.Since(t0)
		printStep(s)
		return s
	}

	if !isRunAsAdmin() {
		s.Kind, s.Msg, s.Hint = "FAIL", "非管理员运行", "右键 PowerShell → 以管理员身份运行"
		s.Dur = time.Since(t0)
		printStep(s)
		return s
	}

	dllPath := findDLL(*dllDir)
	if dllPath == "" {
		s.Kind, s.Msg, s.Hint = "FAIL", "找不到 wintun.dll", "放 exe 同目录或用 -dll 指定"
		s.Dur = time.Since(t0)
		printStep(s)
		return s
	}

	if v, err := wintun.RunningVersion(); err == nil {
		s.Msg = fmt.Sprintf("admin=yes wintun=%s v%x", dllPath, v)
	} else {
		s.Msg = fmt.Sprintf("admin=yes wintun=%s (RunningVersion: %v)", dllPath, err)
	}

	s.Dur = time.Since(t0)
	printStep(s)
	return s
}

// ═══════════════════════════════════════════════════════════════
// Step 2 — CreateAdapter + netsh set IP
// ═══════════════════════════════════════════════════════════════
func stepCreateTun() (string, wintun.Session, *Step) {
	t0 := time.Now()
	s := &Step{No: 2, Kind: "FAIL", Title: "创建 TUN + 设 IP"}

	// 先清可能残留的
	_ = exec.Command("netsh", "interface", "delete", "adapter", "name=SCVLAN-DIAG").Run()
	time.Sleep(600 * time.Millisecond)

	adapter, err := wintun.CreateAdapter("SCVLAN-DIAG", "Auto", nil)
	if err != nil {
		msg := err.Error()
		hint := ""
		low := strings.ToLower(msg)
		if strings.Contains(low, "access") || strings.Contains(low, "denied") {
			hint = "管理员权限"
		} else if strings.Contains(low, "dll") {
			hint = "wintun.dll 路径"
		} else if strings.Contains(low, "exists") || strings.Contains(low, "name") {
			hint = "网卡名冲突，先手动 netsh interface delete adapter 清 SCVLAN-DIAG"
		}
		s.Msg, s.Hint = msg, hint
		s.Dur = time.Since(t0)
		printStep(s)
		return "", wintun.Session{}, s
	}
	gAdapter = adapter

	// Start session
	session, err := adapter.StartSession(0x20000)
	if err != nil {
		s.Msg, s.Hint = "StartSession: "+err.Error(), "Session capacity 0xFFFF 不够？"
		adapter.Close()
		s.Dur = time.Since(t0)
		printStep(s)
		return "", wintun.Session{}, s
	}

	// 等网卡出现在系统里
	time.Sleep(800 * time.Millisecond)

	// netsh interface ip set address name=SCVLAN-DIAG static 10.250.0.42 255.255.255.0
	out, err := exec.Command("netsh", "interface", "ipv4", "set", "address",
		"name=SCVLAN-DIAG", "static", "10.250.0.42", "255.255.255.0").CombinedOutput()
	if err != nil {
		session.End()
		adapter.Close()
		s.Msg = fmt.Sprintf("netsh set IP 失败: %v → %s", err, strings.TrimSpace(string(out)))
		s.Hint = "接口可能没起来"
		s.Dur = time.Since(t0)
		printStep(s)
		return "", wintun.Session{}, s
	}

	// 给 netsh 几秒生效
	time.Sleep(1500 * time.Millisecond)

	// 验证 IP 配置（不做硬失败，只 warn）
	out2, _ := exec.Command("netsh", "interface", "ipv4", "show", "config", "name=SCVLAN-DIAG").CombinedOutput()
	configStr := string(out2)
	fmt.Println("  📋 netsh show config SCVLAN-DIAG:")
	for _, ln := range strings.Split(configStr, "\n") {
		if strings.TrimSpace(ln) != "" {
			fmt.Println("     ", ln)
		}
	}

	// 启用
	_ = exec.Command("netsh", "interface", "set", "interface", "name=SCVLAN-DIAG", "enable").Run()
	time.Sleep(500 * time.Millisecond)

	s.Kind, s.Msg = "PASS", "TUN=SCVLAN-DIAG  IP=10.250.0.42  mask=255.255.255.0"
	if !strings.Contains(configStr, "10.250.0.42") {
		s.Kind = "INFO"
		s.Hint = "netsh 里暂时没看到 IP，可能还在同步，不影响"
	}
	s.Dur = time.Since(t0)
	printStep(s)
	return "SCVLAN-DIAG", session, s
}

// ═══════════════════════════════════════════════════════════════
// Step 3 — route add
// ═══════════════════════════════════════════════════════════════
func stepAddRoute(tunName, subnet string) *Step {
	t0 := time.Now()
	s := &Step{No: 3, Kind: "FAIL", Title: "系统路由"}

	ifIdx, err := findInterfaceIndex(tunName)
	if err != nil {
		s.Msg, s.Hint = "找不到接口: "+err.Error(), "route print iflist 看看编号"
		s.Dur = time.Since(t0)
		printStep(s)
		return s
	}

	// 先删再加（防止残留）
	_ = exec.Command("route", "delete", "10.250.0.0", "mask", "255.255.255.0").Run()
	time.Sleep(200 * time.Millisecond)

	out, err := exec.Command("route", "add", "10.250.0.0", "mask", "255.255.255.0",
		"10.250.0.42", "if", strconv.Itoa(ifIdx), "metric", "1").CombinedOutput()
	if err != nil {
		s.Msg = fmt.Sprintf("route add: %v → %s", err, strings.TrimSpace(string(out)))
		s.Hint = "手动 route add 试试，如果提示地址已存在就先 delete"
		s.Dur = time.Since(t0)
		printStep(s)
		return s
	}

	time.Sleep(400 * time.Millisecond)
	out2, _ := exec.Command("route", "print", "10.250.0.0").CombinedOutput()
	routeText := string(out2)
	if !strings.Contains(routeText, "10.250.0.0") {
		s.Msg = "route print 没找到 10.250.0.0/24"
		s.Hint = "route add exit 0 但可能没生效"
		s.Dur = time.Since(t0)
		printStep(s)
		return s
	}

	s.Kind, s.Msg = "PASS", fmt.Sprintf("route %s → if %d metric 1", subnet, ifIdx)
	s.Dur = time.Since(t0)
	printStep(s)

	// 打印 route 详情
	fmt.Println("  📋 route print 10.250.0.0:")
	for _, ln := range strings.Split(routeText, "\n") {
		if strings.TrimSpace(ln) != "" {
			fmt.Println("     ", ln)
		}
	}
	return s
}

// ═══════════════════════════════════════════════════════════════
// Step 4 — ping + ReceivePacket
// ═══════════════════════════════════════════════════════════════
func stepTunTraffic(session wintun.Session, myVip string) *Step {
	t0 := time.Now()
	s := &Step{No: 4, Kind: "FAIL", Title: "TUN 流量进出"}

	pkgCh := make(chan []byte, 32)
	done := make(chan struct{})

	// 后台 Reader goroutine
	go func() {
		defer close(done)
		for i := 0; i < 8; i++ {
			pkt, err := session.ReceivePacket()
			if err != nil {
				time.Sleep(200 * time.Millisecond)
				continue
			}
			cp := make([]byte, len(pkt))
			copy(cp, pkt)
			session.ReleaseReceivePacket(pkt)
			pkgCh <- cp
		}
	}()

	// ping
	fmt.Printf("  [ping] ping %s (4 包)...\n", myVip)
	ping := exec.Command("ping", "-n", "4", "-w", "400", myVip)
	pingOut, _ := ping.CombinedOutput()
	pingStr := strings.TrimSpace(string(pingOut))
	for i, ln := range strings.Split(pingStr, "\n") {
		if i >= 6 {
			break
		}
		fmt.Println("    ", ln)
	}

	// 等 goroutine 收包
	timeout := time.After(6 * time.Second)
	var captured [][]byte
loop:
	for len(captured) < 8 {
		select {
		case p := <-pkgCh:
			captured = append(captured, p)
			if len(p) >= 20 {
				src := fmt.Sprintf("%d.%d.%d.%d", p[12], p[13], p[14], p[15])
				dst := fmt.Sprintf("%d.%d.%d.%d", p[16], p[17], p[18], p[19])
				proto := map[uint8]string{1: "ICMP", 6: "TCP", 17: "UDP"}[p[9]]
				fmt.Printf("    [TUN] proto=%s src=%s dst=%s len=%d\n", proto, src, dst, len(p))
			}
		case <-done:
			break loop
		case <-timeout:
			break loop
		}
	}

	if len(captured) == 0 {
		s.Msg = "ping 发了但 ReceivePacket 没收到任何包"
		s.Hint = "route 没生效？ping 没走 TUN？用 route print 10.250.0.0 确认"
		s.Dur = time.Since(t0)
		printStep(s)
		return s
	}

	icmpCount := 0
	for _, p := range captured {
		if len(p) >= 20 && p[0]>>4 == 4 && p[9] == 1 {
			icmpCount++
		}
	}

	if icmpCount == 0 {
		s.Kind = "INFO"
		s.Msg = fmt.Sprintf("抓到 %d 个包但全不是 ICMP", len(captured))
	} else {
		s.Kind = "PASS"
		s.Msg = fmt.Sprintf("TUN 收到 %d 包，其中 %d 个 ICMP ✅", len(captured), icmpCount)
	}
	s.Dur = time.Since(t0)
	printStep(s)
	return s
}

// ═══════════════════════════════════════════════════════════════
// Step 5 — 后端
// ═══════════════════════════════════════════════════════════════
func stepBackend(srv string) []*Step {
	var arr []*Step

	st0 := &Step{No: 5, Kind: "FAIL", Title: "后端 health"}
	t0 := time.Now()
	r, err := http.Get(srv + "/health")
	if err != nil {
		st0.Msg, st0.Hint = "health: "+err.Error(), "后端没启动？先 go run ./cmd/server"
	} else {
		r.Body.Close()
		if r.StatusCode == 200 {
			st0.Kind = "PASS"
			st0.Msg = "health OK"
		} else {
			st0.Msg = fmt.Sprintf("status=%d", r.StatusCode)
		}
	}
	st0.Dur = time.Since(t0)
	printStep(st0)
	arr = append(arr, st0)
	if st0.Kind != "PASS" {
		return arr
	}

	st1 := &Step{No: 5, Kind: "PASS", Title: "房间流程"}
	t1 := time.Now()
	ca := doPost(srv+"/api/room/create", map[string]string{"username": "diag-A"})
	if ca["error"] != nil {
		st1.Kind, st1.Msg, st1.Hint = "FAIL", "create: "+fmt.Sprint(ca["error"]), "后端 /api/room/create 有问题"
	} else {
		roomCode := ca["room_code"].(string)
		vipA := ca["virtual_ip"].(string)
		subnet := ca["subnet_base"].(string)
		st1.Msg = fmt.Sprintf("room=%s vip=%s subnet=%s", roomCode, vipA, subnet)

		join := doPost(srv+"/api/room/join", map[string]string{"room_code": roomCode, "username": "diag-B"})
		if join["error"] == nil {
			st1.Msg += fmt.Sprintf(" B_vip=%s", join["virtual_ip"])
		} else {
			st1.Kind, st1.Hint = "INFO", "B join 失败(单实例也正常)"
		}

		doPost(srv+"/api/room/heartbeat", map[string]interface{}{
			"room_code": roomCode, "virtual_ip": vipA, "udp_port": 51234,
		})

		mg := doGet(srv + "/api/room/" + roomCode + "/mapping")
		if mg["error"] == nil {
			st1.Msg += fmt.Sprintf(" mapping=%d", len(mg["mapping"].(map[string]interface{})))
		}

		doPost(srv+"/api/room/leave", map[string]string{"room_code": roomCode, "virtual_ip": vipA})
	}
	st1.Dur = time.Since(t1)
	printStep(st1)
	arr = append(arr, st1)
	return arr
}

// ═══════════════════════════════════════════════════════════════
// Step 6 — SendPacket 往 TUN 写（模拟 UDP 回包到 OS）
// ═══════════════════════════════════════════════════════════════
func stepDeepProbe(session wintun.Session, myVip string) *Step {
	t0 := time.Now()
	s := &Step{No: 6, Kind: "INFO", Title: "深度注入 SendPacket"}

	// 构造一个 ICMP Echo Request: src=10.250.0.1 dst=10.250.0.42
	pkt := make([]byte, 28)
	pkt[0] = 0x45                         // v4 IHL=5
	binaryBEPutUint16(pkt[2:4], 28)       // total length
	binaryBEPutUint16(pkt[4:6], 0x1234)   // ID
	pkt[8] = 64                           // TTL
	pkt[9] = 1                            // Proto ICMP
	copy(pkt[12:16], []byte{10, 250, 0, 1})
	copy(pkt[16:20], []byte{10, 250, 0, 42})
	binaryBEPutUint16(pkt[10:12], ipChecksum(pkt[:20]))
	pkt[20] = 8 // ICMP Echo Request
	binaryBEPutUint16(pkt[24:26], 1)
	binaryBEPutUint16(pkt[26:28], 1)
	binaryBEPutUint16(pkt[22:24], ipChecksum(pkt[20:]))

	fmt.Printf("  [probe] 构造 ICMP Echo src=10.250.0.1 dst=%s len=%d\n", myVip, len(pkt))

	// 后台收 ReceivePacket —— OS 收到注入的 Echo 后应该发 Echo Reply
	txCh := make(chan []byte, 16)
	go func() {
		deadline := time.Now().Add(5 * time.Second)
		for time.Now().Before(deadline) {
			p, err := session.ReceivePacket()
			if err != nil {
				time.Sleep(200 * time.Millisecond)
				continue
			}
			cp := make([]byte, len(p))
			copy(cp, p)
			session.ReleaseReceivePacket(p)
			select {
			case txCh <- cp:
			default:
			}
		}
	}()

	// SendPacket 注入 TUN (void 返回)
	session.SendPacket(pkt)
	fmt.Println("    ✅ IP 包已注入 TUN RX (发往 OS)")

	// 等 OS 回 Echo Reply
	timeout := time.After(5 * time.Second)
	replies := 0
probeLoop:
	for {
		select {
		case p := <-txCh:
			if len(p) >= 20 {
				dst := fmt.Sprintf("%d.%d.%d.%d", p[16], p[17], p[18], p[19])
				proto := p[9]
				if proto == 1 && dst == "10.250.0.1" {
					replies++
					fmt.Println("    [OS→TUN] 检测到 ICMP Echo Reply 回 10.250.0.1 ✅")
				}
			}
		case <-timeout:
			break probeLoop
		}
	}

	s.Msg = fmt.Sprintf("注入 IP 包 → OS 发回 ICMP Reply: %d 个", replies)
	if replies >= 1 {
		s.Kind, s.Hint = "PASS", "🎉 端到端验证通过：TUN RX→OS→TUN TX 完整环路 OK"
	} else {
		s.Kind, s.Hint = "INFO", "没看到 Reply 也不一定是问题，OS 可能不回自己发的回环"
	}
	s.Dur = time.Since(t0)
	printStep(s)
	return s
}

// ═══════════════════════════════════════════════════════════════
// 辅助
// ═══════════════════════════════════════════════════════════════

func printStep(s *Step) {
	icon := map[string]string{"PASS": "✅", "FAIL": "❌", "SKIP": "⏭️", "INFO": "ℹ️"}[s.Kind]
	fmt.Printf("  %s [%s] %s  (%v)\n", icon, s.Kind, s.Msg, s.Dur.Round(time.Millisecond))
	if s.Hint != "" {
		fmt.Printf("       → %s\n", s.Hint)
	}
}

func printSummary(steps []*Step) {
	fmt.Println()
	pass, fail, skip, info := 0, 0, 0, 0
	for _, s := range steps {
		switch s.Kind {
		case "PASS":
			pass++
		case "FAIL":
			fail++
		case "SKIP":
			skip++
		case "INFO":
			info++
		}
	}
	fmt.Println("╭──────────────────────────────────────╮")
	fmt.Printf("│ 结果: ✅%d ❌%d ⏭️%d ℹ️%-12d│\n", pass, fail, skip, info)
	if fail == 0 {
		fmt.Println("│  🎉 核心链路通了！                   │")
	} else {
		fmt.Println("│  先把 ❌ 的步骤搞定                   │")
	}
	fmt.Println("╰──────────────────────────────────────╯")

	fmt.Println("\n━━━ 终极诊断 ━━━")
	if fail > 0 {
		for _, s := range steps {
			if s.Kind == "FAIL" {
				switch s.No {
				case 1:
					fmt.Println("🔗 环境问题 — 先搞定管理员 + wintun.dll")
				case 2:
					fmt.Println("🔗 TUN 创建失败 — wintun.dll 版本/管理员/网卡冲突")
				case 3:
					fmt.Println("🔗 路由加不上 — 手动 route add 看看具体报错")
				case 4:
					fmt.Println("🔗 流量没进 TUN — 90% 是路由问题，ping 没走 TUN")
				case 5:
					fmt.Println("🔗 后端没跑 / API 有 bug")
				}
			}
		}
	} else {
		fmt.Println("🎯 一切正常！多机时：双方都跑后端 + 自己建 TUN + 互有 mapping → UDP 转发")
	}
}

func isRunAsAdmin() bool {
	if runtime.GOOS != "windows" {
		return os.Geteuid() == 0
	}
	// net session 返回 0 = 管理员，非 0 = 非管理员
	cmd := exec.Command("net", "session")
	err := cmd.Run()
	return err == nil
}

func findDLL(dir string) string {
	var candidates []string
	if dir != "" {
		candidates = append(candidates, filepath.Join(dir, "wintun.dll"))
	}
	if exe, err := os.Executable(); err == nil {
		candidates = append(candidates, filepath.Join(filepath.Dir(exe), "wintun.dll"))
	}
	candidates = append(candidates, "wintun.dll")
	for _, p := range candidates {
		if info, err := os.Stat(p); err == nil && info.Size() > 0 {
			abs, _ := filepath.Abs(p)
			return abs
		}
	}
	return ""
}

func findInterfaceIndex(name string) (int, error) {
	out, err := exec.Command("route", "print", "iflist").CombinedOutput()
	if err != nil {
		return 0, err
	}
	for _, ln := range strings.Split(string(out), "\n") {
		ln = strings.TrimSpace(ln)
		if ln == "" || strings.HasPrefix(ln, "Interface List") {
			continue
		}
		parts := strings.Fields(ln)
		if len(parts) >= 2 {
			if idx, e := strconv.Atoi(parts[0]); e == nil && strings.Contains(ln, name) {
				return idx, nil
			}
		}
	}
	return 0, fmt.Errorf("interface %s not found in route iflist", name)
}

func doPost(u string, b interface{}) map[string]interface{} {
	bj, _ := json.Marshal(b)
	r, err := http.Post(u, "application/json", strings.NewReader(string(bj)))
	if err != nil {
		return map[string]interface{}{"error": err.Error()}
	}
	defer r.Body.Close()
	var o map[string]interface{}
	json.NewDecoder(r.Body).Decode(&o)
	return o
}

func doGet(u string) map[string]interface{} {
	r, err := http.Get(u)
	if err != nil {
		return map[string]interface{}{"error": err.Error()}
	}
	defer r.Body.Close()
	var o map[string]interface{}
	json.NewDecoder(r.Body).Decode(&o)
	return o
}

func binaryBEPutUint16(b []byte, v uint16) {
	b[0] = byte(v >> 8)
	b[1] = byte(v & 0xff)
}

func ipChecksum(data []byte) uint16 {
	var sum uint32
	n := len(data)
	for i := 0; i < n-1; i += 2 {
		sum += uint32(data[i])<<8 | uint32(data[i+1])
	}
	if n%2 == 1 {
		sum += uint32(data[n-1]) << 8
	}
	for sum>>16 != 0 {
		sum = sum&0xffff + sum>>16
	}
	return uint16(^sum)
}

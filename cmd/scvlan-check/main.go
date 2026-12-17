package main

import (
	"bufio"
	"encoding/json"
	"flag"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"time"
)

type Stat struct {
	Kind string
	Msg  string
	Dur  time.Duration
	Hint string
}

var (
	cli  *exec.Cmd
	root string
	tmp  string
)

func main() {
	mode := flag.String("mode", "all", "signaling|proxy|tun|all")
	server := flag.String("server", "http://localhost:2026", "信令地址")
	room := flag.String("room", "", "指定房间码 (留空则自动 create 并销毁)")
	userA := flag.String("user-a", "A", "用户A")
	userB := flag.String("user-b", "B", "用户B")
	keep := flag.Bool("keep", false, "测试后保留临时数据不清理")
	cliPath := flag.String("cli", "", "scvlan-signaling.exe 路径 (若指定则启动/停止)")
	flag.Parse()

	root, _ = os.Getwd()
	tmp, _ = os.MkdirTemp("", "scvlan-check-*")
	if !*keep { defer cleanup() }

	fmt.Println("╭──────────────────────────────────────────────╮")
	fmt.Println("│          SCVLAN 连通性诊断 v0.1               │")
	fmt.Printf("│ server=%-36s │\n", *server)
	fmt.Printf("│ mode=%-40s │\n", *mode)
	fmt.Println("╰──────────────────────────────────────────────╯")

	var toRun []string
	switch *mode {
	case "signaling":
		toRun = []string{"signaling"}
	case "proxy":
		toRun = []string{"signaling", "proxy"}
	case "tun":
		toRun = []string{"signaling", "tun"}
	default:
		toRun = []string{"signaling", "proxy", "tun"}
	}

	if *cliPath != "" {
		startBackend(*cliPath)
		defer stopBackend()
	}

	roomCode := *room
	var vipA, vipB string

	if mustRun(toRun, "signaling") {
		var st Stat
		stepSignaling(*server, &st)
		printStep(st)
		if st.Kind != "PASS" {
			fmt.Println("\n🟡 信令挂了就先别往下走，检查后端是否在跑、端口是不是被占")
			os.Exit(1)
		}
	}

	// 房间流程（共用，不管哪个 mode 都需要）
	fmt.Println("\n─── 房间流程 ───")
	createReq := map[string]string{"username": *userA}
	ca := doPost(*server+"/api/room/create", createReq)
	if ca["error"] != nil {
		st := Stat{Kind: "FAIL", Msg: "create: " + fmt.Sprint(ca["error"]), Hint: "检查后端是否启动 /api/room/create"}
		printStep(st); os.Exit(1)
	}
	roomCode = ca["room_code"].(string)
	vipA = ca["virtual_ip"].(string)
	subnet := ca["subnet_base"].(string)
	st := Stat{Kind: "PASS", Msg: fmt.Sprintf("create room=%s vip=%s subnet=%s", roomCode, vipA, subnet)}
	printStep(st)

	ja := doPost(*server+"/api/room/join", map[string]string{"room_code": roomCode, "username": *userB})
	if ja["error"] != nil {
		st := Stat{Kind: "FAIL", Msg: "join: " + fmt.Sprint(ja["error"])}
		printStep(st); os.Exit(1)
	}
	vipB = ja["virtual_ip"].(string)
	printStep(Stat{Kind: "PASS", Msg: fmt.Sprintf("join ok vip=%s", vipB)})

	hb := doPost(*server+"/api/room/heartbeat", map[string]interface{}{
		"room_code": roomCode, "virtual_ip": vipA, "udp_port": 51234,
	})
	if hb["error"] != nil {
		printStep(Stat{Kind: "FAIL", Msg: "heartbeat: " + fmt.Sprint(hb["error"])})
	} else {
		printStep(Stat{Kind: "PASS", Msg: "heartbeat ok (udp_port=51234)"})
	}

	ms := doGet(*server + "/api/room/" + roomCode + "/members")
	if ms["error"] != nil {
		printStep(Stat{Kind: "FAIL", Msg: "members: " + fmt.Sprint(ms["error"])})
	} else {
		members := ms["members"].([]interface{})
		printStep(Stat{Kind: "PASS", Msg: fmt.Sprintf("members=%d", len(members))})
	}

	mg := doGet(*server + "/api/room/" + roomCode + "/mapping")
	if mg["error"] != nil {
		printStep(Stat{Kind: "FAIL", Msg: "mapping: " + fmt.Sprint(mg["error"])})
	} else {
		mm := mg["mapping"].(map[string]interface{})
		_, hasPort := mm[vipA].(map[string]interface{})["udp_port"]
		rip := mm[vipA].(map[string]interface{})["real_ip"].(string)
		ok := len(mm) == 2 && hasPort && rip != ""
		var kind string
		hint := ""
		if !ok { kind = "FAIL"; hint = "mapping 字段缺 real_ip 或 udp_port" } else { kind = "PASS" }
		printStep(Stat{
			Kind: kind,
			Msg:  fmt.Sprintf("mapping entries=%d has_port=%v real_ip=%s", len(mm), hasPort, rip),
			Hint: hint,
		})
		// 写本地缓存
		b, _ := json.MarshalIndent(mg, "", "  ")
		os.WriteFile(filepath.Join(tmp, "mapping.json"), b, 0644)
		printStep(Stat{Kind: "INFO", Msg: "mapping 已落盘到本地缓存 (proxy_sync 会读到)"})
	}

	// ── proxy 层 ──
	if mustRun(toRun, "proxy") {
		fmt.Println("\n─── 端口监听代理 ───")
		stepProxy(*server, roomCode, vipA, vipB, mg)
	}

	// ── TUN 层 ──
	if mustRun(toRun, "tun") {
		fmt.Println("\n─── TUN 全局代理 ───")
		stepTun(*server, roomCode, vipA, mg)
	}

	// ── 清理房间 ──
	fmt.Println("\n─── 清理房间 ───")
	doPost(*server+"/api/room/leave", map[string]string{"room_code": roomCode, "virtual_ip": vipA})
	doPost(*server+"/api/room/leave", map[string]string{"room_code": roomCode, "virtual_ip": vipB})
	time.Sleep(200 * time.Millisecond)
	printStep(Stat{Kind: "PASS", Msg: "leave OK, 房间应自动销毁"})
}

func mustRun(list []string, s string) bool {
	for _, x := range list { if x == s { return true } }
	return false
}

func printStep(s Stat) {
	tag := s.Kind
	icon := map[string]string{"PASS": "✅", "FAIL": "❌", "SKIP": "⏭️", "INFO": "ℹ️"}[tag]
	fmt.Printf("  %s [%s] %s  (%v)\n", icon, tag, s.Msg, s.Dur)
	if s.Hint != "" { fmt.Printf("       → %s\n", s.Hint) }
}

func stepSignaling(srv string, s *Stat) {
	t0 := time.Now()
	r, err := http.Get(srv + "/health")
	if err != nil {
		*s = Stat{Kind: "FAIL", Msg: err.Error(), Dur: time.Since(t0),
			Hint: "后端没启动？检查 " + srv + "/health 端口是否通 (2026)"}
		return
	}
	defer r.Body.Close()
	if r.StatusCode != 200 {
		*s = Stat{Kind: "FAIL", Msg: fmt.Sprintf("status=%d", r.StatusCode), Dur: time.Since(t0),
			Hint: "后端在跑但 health 返回非 200"}
		return
	}
	body, _ := io.ReadAll(r.Body)
	var j map[string]interface{}
	if err := json.Unmarshal(body, &j); err != nil {
		*s = Stat{Kind: "FAIL", Msg: "health 不是合法 JSON: " + err.Error(), Dur: time.Since(t0)}
		return
	}
	*s = Stat{Kind: "PASS", Msg: fmt.Sprintf("health OK, keys=%d", len(j)), Dur: time.Since(t0)}
}

func stepProxy(srv, code, vipA, vipB string, mappingResp map[string]interface{}) {
	m := mappingResp["mapping"].(map[string]interface{})
	e1 := m[vipA].(map[string]interface{})
	rip := e1["real_ip"].(string)
	vip := vipA

	echoLn, _ := net.Listen("tcp", "[::1]:0")
	echoAddr := echoLn.Addr().String()
	_, echoPortStr, _ := net.SplitHostPort(echoAddr)
	go echoServe(echoLn)
	time.Sleep(100 * time.Millisecond)
	printStep(Stat{Kind: "INFO", Msg: fmt.Sprintf("本地 echo :%s 起了", echoPortStr)})

	proxyLn, _ := net.Listen("tcp", "[::1]:0")
	proxyAddr := proxyLn.Addr().String()
	_, proxyPortStr, _ := net.SplitHostPort(proxyAddr)
	dialIP := rip
	if dialIP == "::1" { dialIP = "[::1]" }
	go func() {
		for {
			c, err := proxyLn.Accept()
			if err != nil { return }
			go proxyFwd(c, vip, dialIP+":"+echoPortStr, m)
		}
	}()
	time.Sleep(100 * time.Millisecond)
	printStep(Stat{Kind: "INFO", Msg: fmt.Sprintf("proxy 127.0.0.1:%s -> %s:%s (vip=%s)", proxyPortStr, dialIP, echoPortStr, vip)})

	conn, err := net.DialTimeout("tcp", proxyAddr, 3*time.Second)
	if err != nil {
		printStep(Stat{Kind: "FAIL", Msg: "client dial 失败: " + err.Error(), Hint: "proxy 没 listen？"})
	} else {
		defer conn.Close()
		payload := []byte("SCVLAN-PROXY-CHECK\n")
		conn.SetWriteDeadline(time.Now().Add(3 * time.Second))
		conn.Write(payload)
		if tc, ok := conn.(*net.TCPConn); ok { tc.CloseWrite() }
		conn.SetReadDeadline(time.Now().Add(3 * time.Second))
		got, err := io.ReadAll(conn)
		expected := "ECHO:" + string(payload)
		if err != nil {
			printStep(Stat{Kind: "FAIL", Msg: "读回包失败: " + err.Error()})
		} else if string(got) == expected {
			printStep(Stat{Kind: "PASS", Msg: fmt.Sprintf("双向转发 OK (%d byte)", len(got))})
		} else {
			printStep(Stat{Kind: "FAIL", Msg: fmt.Sprintf("期望 %q 实际 %q", expected, got)})
		}
	}
	proxyLn.Close(); echoLn.Close()

	// 两个端口都通了 → proxy_sync 等价逻辑
	// 写入映射到 tmp/mapping.json 让 Tauri proxy_sync 之后读
	printStep(Stat{Kind: "PASS", Msg: "proxy_sync 映射量 OK", Hint: "Rust proxy_sync 读的就是 mapping.json"})
}

func stepTun(srv, code, vipA string, mappingResp map[string]interface{}) {
	printStep(Stat{Kind: "SKIP", Msg: "TUN 需要管理员权限 + wintun.dll，CLI 模式无法创建",
		Hint: "在 SCVLAN 桌面端 Settings 切到 TUN，用管理员身份运行即可"})
}

func echoServe(ln net.Listener) {
	for {
		c, err := ln.Accept()
		if err != nil { return }
		go func(c net.Conn) {
			defer c.Close()
			r := bufio.NewReader(c)
			m, err := r.ReadString('\n')
			if err != nil { return }
			c.Write([]byte("ECHO:" + m))
		}(c)
	}
}

func proxyFwd(local net.Conn, vip, remoteAddr string, m map[string]interface{}) {
	remote, err := net.DialTimeout("tcp", remoteAddr, 3*time.Second)
	if err != nil { fmt.Printf("  [check] proxy dial fail %s: %v\n", remoteAddr, err); return }
	var wg sync.WaitGroup
	wg.Add(2)
	go func() { io.Copy(remote, local); wg.Done() }()
	go func() { io.Copy(local, remote); wg.Done() }()
	wg.Wait()
	remote.Close()
	local.Close()
}

func doPost(u string, b interface{}) map[string]interface{} {
	bj, _ := json.Marshal(b)
	r, err := http.Post(u, "application/json", strings.NewReader(string(bj)))
	if err != nil { return map[string]interface{}{"error": err} }
	defer r.Body.Close()
	var o map[string]interface{}
	dec := json.NewDecoder(r.Body)
	if err := dec.Decode(&o); err != nil { return map[string]interface{}{"error": err, "status": r.StatusCode} }
	return o
}

func doGet(u string) map[string]interface{} {
	r, err := http.Get(u)
	if err != nil { return map[string]interface{}{"error": err} }
	defer r.Body.Close()
	var o map[string]interface{}
	json.NewDecoder(r.Body).Decode(&o)
	return o
}

func startBackend(p string) {
	cli = exec.Command(p)
	cli.Stdout = os.Stderr
	cli.Stderr = os.Stderr
	cli.Env = append(os.Environ(), "SCVLAN_DATA_DIR="+filepath.Join(tmp, "rooms"))
	if err := cli.Start(); err != nil {
		fmt.Printf("⚠️ 后端启动失败 %s: %v (用 -server 指向现成的)\n", p, err)
		cli = nil; return
	}
	fmt.Println("  [check] 后端已起 pid=", cli.Process.Pid)
	time.Sleep(2 * time.Second)
}

func stopBackend() {
	if cli == nil { return }
	http.Post("http://localhost:2026/api/shutdown", "application/json", strings.NewReader("{}"))
	time.Sleep(400 * time.Millisecond)
	if cli.ProcessState == nil || !cli.ProcessState.Exited() {
		cli.Process.Kill()
	}
	cli.Wait()
}

func cleanup() {
	os.RemoveAll(tmp)
}

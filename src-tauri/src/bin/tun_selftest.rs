// TUN 命令行自测: 需要管理员 + 同目录 wintun.dll
#[path = "../tun_proxy.rs"]
mod tun_proxy;

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use tun_proxy::{PeerInfo, TunConfig, TunState};

fn main() {
    let args: Vec<String> = std::env::args().collect();

    // 只测 IPv6检测 + STUN 映射
    if let Some(pos) = args.iter().position(|a| a == "--probe") {
        let server = args
            .get(pos + 1)
            .cloned()
            .unwrap_or_else(|| "localhost:2026".into());
        let p = tun_proxy::net_probe(&server);
        println!("[probe] {} => {}", server, serde_json::to_string(&p).unwrap());
        return;
    }

    let vip = arg_or(&args, "--vip", "10.250.0.2");
    let subnet = arg_or(&args, "--subnet", "10.250.0.");
    let peer_vip = arg_or(&args, "--peer", "10.250.0.3");
    let dead_vip = "10.250.0.4";
    let v6_vip = "10.250.0.5";
    let late_vip = "10.250.0.6";
    let vip_addr: Ipv4Addr = vip.parse().expect("bad --vip");
    let peer_addr: Ipv4Addr = peer_vip.parse().expect("bad --peer");
    let dead_addr: Ipv4Addr = dead_vip.parse().expect("bad dead vip");
    let v6_vip_addr: Ipv4Addr = v6_vip.parse().expect("bad v6 vip");
    let subnet_net = format!("{}.0", subnet.trim_end_matches('.'));

    println!("[selftest] vip={} subnet={} peer={}", vip, subnet, peer_vip);

    // mock对端(v4)
    let peer_sock = UdpSocket::bind("127.0.0.1:0").expect("bind peer socket");
    let peer_port = peer_sock.local_addr().unwrap().port();
    peer_sock
        .set_read_timeout(Some(Duration::from_millis(100)))
        .ok();
    println!("[selftest] mock peer udp_port={}", peer_port);

    let mock_stop = Arc::new(AtomicBool::new(false));
    let req_seen = Arc::new(AtomicU32::new(0));
    let a_ok = Arc::new(AtomicBool::new(false));
    let e_ok = Arc::new(AtomicBool::new(false));

    // mock对端(v6 loopback)
    let v6_peer = UdpSocket::bind("[::1]:0").ok();
    let v6_peer_port = v6_peer
        .as_ref()
        .and_then(|s| s.local_addr().ok())
        .map(|a| a.port())
        .unwrap_or(0);
    println!(
        "[selftest] mock v6 peer port={} (has_v6={})",
        v6_peer_port,
        v6_peer.is_some()
    );

    {
        let sock = peer_sock.try_clone().expect("clone peer socket");
        let stop = mock_stop.clone();
        let req_seen = req_seen.clone();
        let a_ok = a_ok.clone();
        let peer_vip_s = peer_vip.clone();
        let vip_s = vip.clone();
        thread::spawn(move || {
            let mut buf = vec![0u8; 4096];
            while !stop.load(Ordering::SeqCst) {
                match sock.recv_from(&mut buf) {
                    Ok((n, from)) => {
                        let data = &buf[..n];
                        if data.starts_with(b"SCVP1 ") {
                            let text = String::from_utf8_lossy(data);
                            let parts: Vec<&str> = text.split_whitespace().collect();
                            if parts.len() >= 3 && (parts[1] == "HELLO" || parts[1] == "KEEP") {
                                let ack = format!("SCVP1 ACK {}", peer_vip_s);
                                let _ = sock.send_to(ack.as_bytes(), from);
                            }
                        } else if let Some((src, dst, icmp_type)) = parse_icmp(data) {
                            if icmp_type == 8 && dst == peer_vip_s {
                                println!("[selftest] B: 收到 Echo Request {} -> {}", src, dst);
                                req_seen.fetch_add(1, Ordering::SeqCst);
                                if let Some(reply) = make_echo_reply(data) {
                                    let _ = sock.send_to(&reply, from);
                                }
                            } else if icmp_type == 0 && src == vip_s && dst == peer_vip_s {
                                println!(
                                    "[selftest] A: 收到回包 from={} icmp_type={} {} -> {}",
                                    from, icmp_type, src, dst
                                );
                                a_ok.store(true, Ordering::SeqCst);
                            }
                        }
                    }
                    Err(_) => continue,
                }
            }
        });
    }

    if let Some(sock6) = v6_peer.as_ref() {
        let s = sock6.try_clone().expect("clone v6 socket");
        s.set_read_timeout(Some(Duration::from_millis(100))).ok();
        let stop = mock_stop.clone();
        let ok = e_ok.clone();
        let pv = v6_vip.to_string();
        let myv = vip.clone();
        thread::spawn(move || {
            let mut buf = vec![0u8; 4096];
            while !stop.load(Ordering::SeqCst) {
                match s.recv_from(&mut buf) {
                    Ok((n, from)) => {
                        let data = &buf[..n];
                        if data.starts_with(b"SCVP1 ") {
                            let text = String::from_utf8_lossy(data);
                            let parts: Vec<&str> = text.split_whitespace().collect();
                            if parts.len() >= 3 && (parts[1] == "HELLO" || parts[1] == "KEEP") {
                                let ack = format!("SCVP1 ACK {}", pv);
                                let _ = s.send_to(ack.as_bytes(), from);
                            }
                        } else if let Some((src, dst, icmp_type)) = parse_icmp(data) {
                            if icmp_type == 0 && src == myv && dst == pv {
                                println!(
                                    "[selftest] E: 收到IPv6直连回包 from={} {} -> {}",
                                    from, src, dst
                                );
                                ok.store(true, Ordering::SeqCst);
                            }
                        }
                    }
                    Err(_) => continue,
                }
            }
        });
    }

    // 延迟登记端口的对端, 用来验证对端TUN启动慢时不会误超时
    let late_sock = UdpSocket::bind("127.0.0.1:0").expect("bind late socket");
    let late_port = late_sock.local_addr().unwrap().port();
    late_sock
        .set_read_timeout(Some(Duration::from_millis(100)))
        .ok();
    {
        let sock = late_sock.try_clone().expect("clone late socket");
        let stop = mock_stop.clone();
        let lv = late_vip.to_string();
        thread::spawn(move || {
            let mut buf = vec![0u8; 4096];
            while !stop.load(Ordering::SeqCst) {
                match sock.recv_from(&mut buf) {
                    Ok((n, from)) => {
                        let data = &buf[..n];
                        if data.starts_with(b"SCVP1 ") {
                            let text = String::from_utf8_lossy(data);
                            let parts: Vec<&str> = text.split_whitespace().collect();
                            if parts.len() >= 3 && (parts[1] == "HELLO" || parts[1] == "KEEP") {
                                let ack = format!("SCVP1 ACK {}", lv);
                                let _ = sock.send_to(ack.as_bytes(), from);
                            }
                        }
                    }
                    Err(_) => continue,
                }
            }
        });
    }
    println!("[selftest] mock late peer udp_port={}", late_port);

    // 死端口, 用来验证打洞失败超时
    let dead_sock = UdpSocket::bind("127.0.0.1:0").expect("bind dead socket");
    let dead_port = dead_sock.local_addr().unwrap().port();
    drop(dead_sock);

    let state = TunState::new();
    let mut mapping = HashMap::new();
    mapping.insert(
        peer_vip.clone(),
        PeerInfo {
            real_ip: "127.0.0.1".into(),
            udp_port: peer_port,
            ipv6: None,
            has_ipv6: false,
            public_ip: Some("127.0.0.1".into()),
            public_port: peer_port,
        },
    );
    mapping.insert(
        dead_vip.to_string(),
        PeerInfo {
            real_ip: "127.0.0.1".into(),
            udp_port: dead_port,
            ipv6: None,
            has_ipv6: false,
            public_ip: Some("127.0.0.1".into()),
            public_port: dead_port,
        },
    );
    if v6_peer_port > 0 {
        mapping.insert(
            v6_vip.to_string(),
            PeerInfo {
                real_ip: "::1".into(),
                udp_port: v6_peer_port,
                ipv6: Some("::1".into()),
                has_ipv6: true,
                public_ip: None,
                public_port: 0,
            },
        );
    }
    // 初始还没登记端口(模拟对端TUN还在启动)
    mapping.insert(
        late_vip.to_string(),
        PeerInfo {
            real_ip: "127.0.0.1".into(),
            udp_port: 0,
            ipv6: None,
            has_ipv6: false,
            public_ip: None,
            public_port: 0,
        },
    );
    state.update_mapping(mapping);

    let t_start = Instant::now();
    let udp_port = match state.start(TunConfig {
        my_virtual_ip: vip.clone(),
        subnet_base: subnet.clone(),
        udp_listen_port: 0,
        stun_server: None,
        link_timeout_ms: Some(3000),
        room_code: String::new(),
        relay: None,
    }) {
        Ok(p) => p,
        Err(e) => {
            println!("[selftest] FAIL 启动 TUN 失败: {}", e);
            std::process::exit(1);
        }
    };
    let (has_v6, my_v6, pub_ip, pub_port) = state.net_info();
    println!(
        "[selftest] TUN started udp_port={} (耗时 {} ms) has_v6={} ipv6={} public={}:{}",
        udp_port,
        t_start.elapsed().as_millis(),
        has_v6,
        my_v6,
        pub_ip,
        pub_port
    );

    show_cmd(
        "powershell",
        &["-NoProfile", "-Command", "Get-NetIPAddress -InterfaceAlias SCVLAN -AddressFamily IPv4 | Format-List InterfaceAlias,IPAddress,PrefixLength,AddressState"],
    );
    show_cmd("netsh", &["interface", "ipv4", "show", "addresses", "name=SCVLAN"]);
    show_cmd("route", &["print", &subnet_net]);

    // 测试 G: 虚拟网关地址存在且本机可 ping 通
    let gw = format!("{}1", if subnet.ends_with('.') { subnet.clone() } else { format!("{}.", subnet) });
    let gw_present = Command::new("netsh")
        .args(["interface", "ipv4", "show", "addresses", "name=SCVLAN"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains(&gw))
        .unwrap_or(false);
    let gw_ping_ok = Command::new("ping")
        .args(["-n", "1", "-w", "1000", &gw])
        .output()
        .map(|o| o.stdout.windows(4).any(|w| w == b"TTL="))
        .unwrap_or(false);
    let test_g = gw_present && gw_ping_ok;
    println!(
        "[selftest] 测试G 虚拟网关 {}: address={} ping={} => {}",
        gw,
        gw_present,
        gw_ping_ok,
        status(test_g)
    );

    // 测试 H: 智能分流 (组网IP走SCVLAN, 公网IP走物理默认路由)
    let ext_aliases = find_route_aliases("8.8.8.8");
    let mesh_aliases = find_route_aliases(&peer_vip);
    let test_h = !ext_aliases.contains("SCVLAN") && mesh_aliases.contains("SCVLAN");
    println!(
        "[selftest] 测试H 智能分流: 8.8.8.8->[{}] {}->[{}] => {}",
        ext_aliases,
        peer_vip,
        mesh_aliases,
        status(test_h)
    );

    // 测试 J: 入站UDP防火墙放行规则已建立
    let fw_text = Command::new("netsh")
        .args(["advfirewall", "firewall", "show", "rule", "name=SCVLAN UDP-In"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    let test_j = fw_text.contains(&udp_port.to_string());
    println!(
        "[selftest] 测试J 防火墙UDP放行(端口{}): {} => {}",
        udp_port,
        test_j,
        status(test_j)
    );

    // 等握手: 活对端建立, 死对端失败, v6对端建立
    let mut live_ok = false;
    let mut dead_failed = false;
    let mut v6_linked = v6_peer_port == 0;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        let links = state.links_status();
        live_ok = links
            .iter()
            .any(|l| l.virtual_ip == peer_vip && l.state == "established" && l.mode == "punch");
        dead_failed = links
            .iter()
            .any(|l| l.virtual_ip == dead_vip && l.state == "failed");
        v6_linked = v6_peer_port == 0
            || links
                .iter()
                .any(|l| l.virtual_ip == v6_vip && l.state == "established");
        if live_ok && dead_failed && v6_linked {
            break;
        }
        thread::sleep(Duration::from_millis(150));
    }
    for l in state.links_status() {
        println!(
            "[selftest] link {} state={} mode={} remote={} peer_has_v6={}",
            l.virtual_ip, l.state, l.mode, l.remote_addr, l.peer_has_ipv6
        );
    }
    println!(
        "[selftest] 测试C 打洞握手: {}",
        if live_ok { "PASS" } else { "FAIL" }
    );
    println!(
        "[selftest] 测试D 打洞失败状态: {}",
        if dead_failed { "PASS" } else { "FAIL" }
    );
    println!(
        "[selftest] 测试F IPv6直连握手: {}",
        if v6_linked { "PASS" } else { "FAIL" }
    );

    // 测试 I: 对端端口未登记超过握手超时也不误判失败, 登记后能正常建立
    thread::sleep(Duration::from_millis(1200));
    let status_before: Vec<(String, String)> = state
        .links_status()
        .into_iter()
        .map(|l| (l.virtual_ip, l.state))
        .collect();
    let late_connecting = status_before
        .iter()
        .any(|(v, s)| v == late_vip && s == "connecting");
    let mut updated = state.list_mappings();
    if let Some(info) = updated.get_mut(late_vip) {
        info.udp_port = late_port;
        info.public_ip = Some("127.0.0.1".into());
        info.public_port = late_port;
    }
    state.update_mapping(updated);
    let mut late_established = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if state
            .links_status()
            .iter()
            .any(|l| l.virtual_ip == late_vip && l.state == "established" && l.mode == "punch")
        {
            late_established = true;
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let test_i = late_connecting && late_established;
    println!(
        "[selftest] 测试I 延迟登记端口: before={} connected={} => {}",
        late_connecting,
        late_established,
        status(test_i)
    );

    let tun_target = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), udp_port);
    let tun_target6 = SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), udp_port);

    // 测试 A: 模拟对端主动 ping 我 (v4打洞链路)
    let req = build_echo_request(peer_addr, vip_addr, 0x4242, 1, b"scvlan-selftest");
    let _ = peer_sock.send_to(&req, tun_target);
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline && !a_ok.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(50));
    }
    let test_a = a_ok.load(Ordering::SeqCst);
    println!(
        "[selftest] 测试A 对端ping我: {}",
        if test_a { "PASS" } else { "FAIL" }
    );

    // 测试 E: 模拟对端通过 IPv6 直连 ping 我
    let mut test_e = false;
    if let Some(sock6) = v6_peer.as_ref() {
        let req6 = build_echo_request(v6_vip_addr, vip_addr, 0x4333, 1, b"scvlan-v6");
        let _ = sock6.send_to(&req6, tun_target6);
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline && !e_ok.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(50));
        }
        test_e = e_ok.load(Ordering::SeqCst);
    }
    println!(
        "[selftest] 测试E IPv6直连ping我: {}",
        if test_e { "PASS" } else { "FAIL" }
    );

    // 测试 B: 我 ping 对端 (系统 ping → TUN → UDP → mock peer 回 Reply)
    let ping_out = Command::new("ping")
        .args(["-n", "3", "-w", "1000", &peer_vip])
        .output();
    let mut test_b = false;
    match ping_out {
        Ok(o) => {
            let text = String::from_utf8_lossy(&o.stdout);
            for line in text.lines() {
                if !line.trim().is_empty() {
                    println!("[ping] {}", line.trim());
                }
            }
            let raw = o.stdout.clone();
            let has_ttl = raw.windows(4).any(|w| w == b"TTL=");
            test_b = has_ttl && req_seen.load(Ordering::SeqCst) > 0;
        }
        Err(e) => println!("[selftest] B: ping 执行失败: {}", e),
    }
    println!(
        "[selftest] 测试B 我ping对端: {} (mock peer 收到 {} 个 Echo Request)",
        if test_b { "PASS" } else { "FAIL" },
        req_seen.load(Ordering::SeqCst)
    );

    // 清理
    mock_stop.store(true, Ordering::SeqCst);
    state.stop();
    thread::sleep(Duration::from_millis(400));
    println!("[selftest] --- 停止 TUN 后 ---");
    show_cmd("netsh", &["interface", "ipv4", "show", "addresses", "name=SCVLAN"]);
    show_cmd("route", &["print", &subnet_net]);

    let ok = test_a
        && test_b
        && live_ok
        && dead_failed
        && v6_linked
        && test_e
        && test_g
        && test_h
        && test_j
        && test_i;
    println!(
        "[selftest] 总结: A={} B={} C={} D={} E={} F={} G={} H={} I={} J={} => {}",
        status(test_a),
        status(test_b),
        status(live_ok),
        status(dead_failed),
        status(test_e),
        status(v6_linked),
        status(test_g),
        status(test_h),
        status(test_i),
        status(test_j),
        if ok { "ALL PASS" } else { "FAILED" }
    );
    if !ok {
        std::process::exit(2);
    }
    let _ = dead_addr;
}

fn status(ok: bool) -> &'static str {
    if ok { "PASS" } else { "FAIL" }
}

fn find_route_aliases(dst: &str) -> String {
    let ps = format!(
        "Find-NetRoute -RemoteIPAddress {} | ForEach-Object {{ $_.InterfaceAlias }}",
        dst
    );
    match Command::new("powershell")
        .args(["-NoProfile", "-Command", &ps])
        .output()
    {
        Ok(o) => String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(","),
        Err(_) => String::new(),
    }
}

fn arg_or(args: &[String], key: &str, def: &str) -> String {
    args.iter()
        .position(|a| a == key)
        .and_then(|i| args.get(i + 1).cloned())
        .unwrap_or_else(|| def.to_string())
}

fn show_cmd(prog: &str, args: &[&str]) {
    match Command::new(prog).args(args).output() {
        Ok(o) => {
            let text = String::from_utf8_lossy(&o.stdout);
            for line in text.lines() {
                if !line.trim().is_empty() {
                    println!("[diag] {}", line);
                }
            }
            let err = String::from_utf8_lossy(&o.stderr);
            if !err.trim().is_empty() {
                println!("[diag][stderr] {}", err.trim());
            }
            if !o.status.success() {
                println!("[diag] exit={}", o.status.code().unwrap_or(-1));
            }
        }
        Err(e) => println!("[diag] {} 执行失败: {}", prog, e),
    }
}

fn build_echo_request(src: Ipv4Addr, dst: Ipv4Addr, id: u16, seq: u16, payload: &[u8]) -> Vec<u8> {
    let total_len = 20 + 8 + payload.len();
    let mut p = vec![0u8; total_len];
    p[0] = 0x45;
    p[2..4].copy_from_slice(&(total_len as u16).to_be_bytes());
    p[4..6].copy_from_slice(&(id.wrapping_add(0x1000)).to_be_bytes());
    p[8] = 64;
    p[9] = 1;
    p[12..16].copy_from_slice(&src.octets());
    p[16..20].copy_from_slice(&dst.octets());
    let ip_csum = checksum(&p[..20]);
    p[10..12].copy_from_slice(&ip_csum.to_be_bytes());

    p[20] = 8;
    p[21] = 0;
    p[24..26].copy_from_slice(&id.to_be_bytes());
    p[26..28].copy_from_slice(&seq.to_be_bytes());
    p[28..].copy_from_slice(payload);
    let icmp_csum = checksum(&p[20..]);
    p[22..24].copy_from_slice(&icmp_csum.to_be_bytes());
    p
}

fn make_echo_reply(req: &[u8]) -> Option<Vec<u8>> {
    if req.len() < 28 || (req[0] >> 4) != 4 || req[9] != 1 {
        return None;
    }
    let ihl = ((req[0] & 0x0f) as usize) * 4;
    if req.len() < ihl + 8 || req[ihl] != 8 {
        return None;
    }
    let mut p = req.to_vec();
    let src = req[12..16].to_vec();
    let dst = req[16..20].to_vec();
    p[12..16].copy_from_slice(&dst);
    p[16..20].copy_from_slice(&src);
    p[10] = 0;
    p[11] = 0;
    let ip_csum = checksum(&p[..ihl]);
    p[10..12].copy_from_slice(&ip_csum.to_be_bytes());
    p[ihl] = 0;
    p[ihl + 2] = 0;
    p[ihl + 3] = 0;
    let icmp_csum = checksum(&p[ihl..]);
    p[ihl + 2..ihl + 4].copy_from_slice(&icmp_csum.to_be_bytes());
    Some(p)
}

fn parse_icmp(pkt: &[u8]) -> Option<(String, String, u8)> {
    if pkt.len() < 28 || (pkt[0] >> 4) != 4 || pkt[9] != 1 {
        return None;
    }
    let ihl = ((pkt[0] & 0x0f) as usize) * 4;
    if pkt.len() < ihl + 2 {
        return None;
    }
    let src = format!("{}.{}.{}.{}", pkt[12], pkt[13], pkt[14], pkt[15]);
    let dst = format!("{}.{}.{}.{}", pkt[16], pkt[17], pkt[18], pkt[19]);
    Some((src, dst, pkt[ihl]))
}

fn checksum(data: &[u8]) -> u16 {
    let mut sum = 0u32;
    let mut chunks = data.chunks_exact(2);
    for c in &mut chunks {
        sum += u16::from_be_bytes([c[0], c[1]]) as u32;
    }
    if let Some(&b) = chunks.remainder().first() {
        sum += (b as u32) << 8;
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}

// TUN 命令行自测: 需要管理员 + 同目录 wintun.dll
#[path = "../tun_proxy.rs"]
mod tun_proxy;

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use tun_proxy::{PeerInfo, TunConfig, TunState};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let vip = arg_or(&args, "--vip", "10.250.0.2");
    let subnet = arg_or(&args, "--subnet", "10.250.0.");
    let peer_vip = arg_or(&args, "--peer", "10.250.0.3");
    let hold_ms: u64 = arg_or(&args, "--hold", "0").parse().unwrap_or(0);
    let vip_addr: Ipv4Addr = vip.parse().expect("bad --vip");
    let peer_addr: Ipv4Addr = peer_vip.parse().expect("bad --peer");
    let subnet_net = format!("{}.0", subnet.trim_end_matches('.'));

    println!("[selftest] vip={} subnet={} peer={}", vip, subnet, peer_vip);

    let peer_sock = UdpSocket::bind("127.0.0.1:0").expect("bind peer socket");
    let peer_port = peer_sock.local_addr().unwrap().port();
    peer_sock
        .set_read_timeout(Some(Duration::from_millis(150)))
        .ok();
    println!("[selftest] mock peer udp_port={}", peer_port);

    let state = TunState::new();
    let mut mapping = HashMap::new();
    mapping.insert(
        peer_vip.clone(),
        PeerInfo {
            real_ip: "127.0.0.1".into(),
            udp_port: peer_port,
        },
    );
    state.update_mapping(mapping);

    let t_start = Instant::now();
    let udp_port = match state.start(TunConfig {
        my_virtual_ip: vip.clone(),
        subnet_base: subnet.clone(),
        udp_listen_port: 0,
    }) {
        Ok(p) => p,
        Err(e) => {
            println!("[selftest] FAIL 启动 TUN 失败: {}", e);
            std::process::exit(1);
        }
    };
    println!(
        "[selftest] TUN started udp_port={} (耗时 {} ms)",
        udp_port,
        t_start.elapsed().as_millis()
    );

    if hold_ms > 0 {
        println!("[selftest] hold {} ms ...", hold_ms);
        thread::sleep(Duration::from_millis(hold_ms));
    }

    show_cmd(
        "powershell",
        &["-NoProfile", "-Command", "Get-NetIPAddress -InterfaceAlias SCVLAN -AddressFamily IPv4 | Format-List InterfaceAlias,IPAddress,PrefixLength,AddressState"],
    );
    show_cmd("netsh", &["interface", "ipv4", "show", "addresses", "name=SCVLAN"]);
    show_cmd("route", &["print", &subnet_net]);

    let tun_target = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), udp_port);

    // 测试 A: 模拟对端主动 ping 我 (ICMP Echo Request 注入 → Windows 回 Reply)
    let mut test_a = false;
    let req = build_echo_request(peer_addr, vip_addr, 0x4242, 1, b"scvlan-selftest");
    if let Err(e) = peer_sock.send_to(&req, tun_target) {
        println!("[selftest] A: send_to 失败: {}", e);
    } else {
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut buf = vec![0u8; 4096];
        while Instant::now() < deadline {
            if let Ok((n, from)) = peer_sock.recv_from(&mut buf) {
                if let Some((src, dst, icmp_type)) = parse_icmp(&buf[..n]) {
                    println!(
                        "[selftest] A: 收到回包 from={} icmp_type={} {} -> {}",
                        from, icmp_type, src, dst
                    );
                    if icmp_type == 0 && src == vip && dst == peer_vip {
                        test_a = true;
                        break;
                    }
                }
            }
        }
    }
    println!(
        "[selftest] 测试A 对端ping我: {}",
        if test_a { "PASS" } else { "FAIL" }
    );

    // 测试 B: 我 ping 对端 (系统 ping → TUN → UDP → mock peer 回 Reply)
    let stop_resp = Arc::new(AtomicBool::new(false));
    let req_seen = Arc::new(AtomicU32::new(0));
    let resp_sock = peer_sock.try_clone().expect("clone peer socket");
    let stop2 = stop_resp.clone();
    let seen2 = req_seen.clone();
    let peer_str = peer_vip.clone();
    let resp_handle = thread::spawn(move || {
        let mut buf = vec![0u8; 4096];
        while !stop2.load(Ordering::SeqCst) {
            match resp_sock.recv_from(&mut buf) {
                Ok((n, from)) => {
                    if let Some((src, dst, icmp_type)) = parse_icmp(&buf[..n]) {
                        if icmp_type == 8 && dst == peer_str {
                            println!("[selftest] B: 收到 Echo Request {} -> {}", src, dst);
                            seen2.fetch_add(1, Ordering::SeqCst);
                            if let Some(reply) = make_echo_reply(&buf[..n]) {
                                let _ = resp_sock.send_to(&reply, from);
                            }
                        }
                    }
                }
                Err(_) => continue,
            }
        }
    });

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
    stop_resp.store(true, Ordering::SeqCst);
    let _ = resp_handle.join();
    println!(
        "[selftest] 测试B 我ping对端: {} (mock peer 收到 {} 个 Echo Request)",
        if test_b { "PASS" } else { "FAIL" },
        req_seen.load(Ordering::SeqCst)
    );

    // 清理
    state.stop();
    thread::sleep(Duration::from_millis(400));
    println!("[selftest] --- 停止 TUN 后 ---");
    show_cmd("netsh", &["interface", "ipv4", "show", "addresses", "name=SCVLAN"]);
    show_cmd("route", &["print", &subnet_net]);

    let ok = test_a && test_b;
    println!(
        "[selftest] 总结: A={} B={} => {}",
        if test_a { "PASS" } else { "FAIL" },
        if test_b { "PASS" } else { "FAIL" },
        if ok { "ALL PASS" } else { "FAILED" }
    );
    if !ok {
        std::process::exit(2);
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

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, serde::Deserialize)]
pub struct TunConfig {
    pub my_virtual_ip: String,
    pub subnet_base: String,
    #[serde(default)]
    pub udp_listen_port: u16,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PeerInfo {
    pub real_ip: String,
    #[serde(default)]
    pub udp_port: u16,
}

// TUN 全局代理状态 qwq
pub struct TunState {
    running: Mutex<bool>,
    mapping: Arc<Mutex<HashMap<String, PeerInfo>>>,
    udp_port: Mutex<u16>,
    tun_name: Mutex<Option<String>>,
    last_subnet: Mutex<Option<String>>,
    last_vip: Mutex<Option<String>>,
    stop_flag: Arc<AtomicBool>,
    #[cfg(windows)]
    session: Mutex<Option<Arc<wintun::Session>>>,
}

impl TunState {
    pub fn new() -> Self {
        TunState {
            running: Mutex::new(false),
            mapping: Arc::new(Mutex::new(HashMap::new())),
            udp_port: Mutex::new(0),
            tun_name: Mutex::new(None),
            last_subnet: Mutex::new(None),
            last_vip: Mutex::new(None),
            stop_flag: Arc::new(AtomicBool::new(false)),
            #[cfg(windows)]
            session: Mutex::new(None),
        }
    }

    pub fn update_mapping(&self, m: HashMap<String, PeerInfo>) {
        *self.mapping.lock().unwrap() = m;
    }

    pub fn list_mappings(&self) -> HashMap<String, PeerInfo> {
        self.mapping.lock().unwrap().clone()
    }

    pub fn set_udp_port(&self, port: u16) {
        *self.udp_port.lock().unwrap() = port;
    }

    pub fn udp_port(&self) -> u16 {
        *self.udp_port.lock().unwrap()
    }

    pub fn tun_name(&self) -> Option<String> {
        self.tun_name.lock().unwrap().clone()
    }

    pub fn is_running(&self) -> bool {
        *self.running.lock().unwrap()
    }

    pub fn last_subnet(&self) -> Option<String> {
        self.last_subnet.lock().unwrap().clone()
    }

    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        *self.running.lock().unwrap() = false;
        *self.udp_port.lock().unwrap() = 0;

        #[cfg(windows)]
        {
            if let Some(sess) = self.session.lock().unwrap().take() {
                let _ = sess.shutdown();
            }
            // 等读写线程退出, 释放 Session 后 Wintun 网卡和路由会自动消失
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        *self.last_vip.lock().unwrap() = None;
        *self.last_subnet.lock().unwrap() = None;
    }

    #[cfg(not(windows))]
    pub fn start(&self, _cfg: TunConfig) -> Result<u16, String> {
        Err("TUN 全局代理目前仅支持 Windows".into())
    }
}

#[cfg(windows)]
impl TunState {
    pub fn start(&self, cfg: TunConfig) -> Result<u16, String> {
        use std::net::{IpAddr, Ipv4Addr, UdpSocket};
        use std::process::Command;
        use std::thread;
        use std::time::Duration;

        if self.is_running() {
            self.stop();
            thread::sleep(Duration::from_millis(200));
        }
        self.stop_flag.store(false, Ordering::SeqCst);

        let my_ip: Ipv4Addr = cfg
            .my_virtual_ip
            .trim()
            .parse()
            .map_err(|e| format!("虚拟IP解析失败 '{}': {}", cfg.my_virtual_ip, e))?;
        let prefix: u8 = if cfg.subnet_base.matches('.').count() >= 3 { 24 } else { 16 };
        let mask = prefix_to_mask(prefix);
        let subnet_net = format!("{}.0", cfg.subnet_base.trim_end_matches('.'));
        let subnet_cidr = format!("{}/{}", subnet_net, prefix);

        let wintun = unsafe { wintun::load() }
            .map_err(|e| format!("加载 wintun.dll 失败: {} (请把 wintun.dll 放在 scvlan.exe 同目录)", e))?;

        const ADAPTER_NAME: &str = "SCVLAN";
        let adapter = match wintun::Adapter::open(&wintun, ADAPTER_NAME) {
            Ok(a) => a,
            Err(_) => wintun::Adapter::create(&wintun, ADAPTER_NAME, "SCVLAN", None)
                .map_err(|e| format!("创建 Wintun 网卡失败: {} (需要管理员权限)", e))?,
        };

        // 刚创建的网卡可能还没就绪, 重试几次
        let mut last_err = String::new();
        let mut addr_ok = false;
        for _ in 0..10 {
            match adapter.set_network_addresses_tuple(IpAddr::V4(my_ip), IpAddr::V4(mask), None) {
                Ok(_) => {
                    addr_ok = true;
                    break;
                }
                Err(e) => {
                    last_err = e.to_string();
                    thread::sleep(Duration::from_millis(300));
                }
            }
        }
        if !addr_ok {
            return Err(format!("设置虚拟IP {} 失败: {}", my_ip, last_err));
        }

        let tun_name = ADAPTER_NAME.to_string();
        *self.tun_name.lock().unwrap() = Some(tun_name.clone());
        *self.last_vip.lock().unwrap() = Some(my_ip.to_string());
        *self.last_subnet.lock().unwrap() = Some(subnet_cidr.clone());

        // 先开会话, 网卡才会真正激活
        let session = Arc::new(
            adapter
                .start_session(wintun::MAX_RING_CAPACITY)
                .map_err(|e| format!("启动 Wintun 会话失败: {}", e))?,
        );
        *self.session.lock().unwrap() = Some(session.clone());

        // 等虚拟IP真正生效 (netsh 返回时地址可能还在 Preferred 过渡中)
        let mut ip_ready = false;
        let mut last_show = String::new();
        for _ in 0..100 {
            if let Ok(o) = Command::new("netsh")
                .args(["interface", "ipv4", "show", "addresses", &tun_name])
                .output()
            {
                last_show = String::from_utf8_lossy(&o.stdout).to_string();
                if last_show.contains(&my_ip.to_string()) {
                    ip_ready = true;
                    break;
                }
            }
            thread::sleep(Duration::from_millis(200));
        }
        if !ip_ready {
            return Err(format!(
                "虚拟IP {} 未生效 (网卡未就绪): {}",
                my_ip,
                last_show.trim().replace('\n', " | ")
            ));
        }

        // 给 UDP 封装留空间
        let _ = Command::new("netsh")
            .args(["interface", "ipv4", "set", "subinterface", &tun_name, "mtu=1400", "store=active"])
            .output();

        // 确保虚拟网段走 TUN (设IP后一般会自动生成, 补一条更稳)
        let _ = Command::new("netsh")
            .args(["interface", "ipv4", "add", "route", &subnet_cidr, &tun_name, "0.0.0.0", "metric=1", "store=active"])
            .output();

        // 放行来自虚拟网段(10/8)的 ICMP Echo, 让对端能 ping 通虚拟IP
        // 用 netsh 而不是 PowerShell CIM, 快很多 (网卡 GUID 每次重建, 按网段放行)
        let _ = Command::new("netsh")
            .args(["advfirewall", "firewall", "delete", "rule", "name=SCVLAN ICMPv4-In"])
            .output();
        let _ = Command::new("netsh")
            .args([
                "advfirewall", "firewall", "add", "rule", "name=SCVLAN ICMPv4-In",
                "dir=in", "action=allow", "protocol=icmpv4:8,any",
                "remoteip=10.0.0.0/8", "profile=any",
            ])
            .output();

        let bind_addr = format!("0.0.0.0:{}", cfg.udp_listen_port);
        let udp = Arc::new(
            UdpSocket::bind(&bind_addr).map_err(|e| format!("UDP 监听失败 {}: {}", bind_addr, e))?,
        );
        let actual_port = udp
            .local_addr()
            .map_err(|e| format!("获取UDP端口失败: {}", e))?
            .port();
        let _ = udp.set_read_timeout(Some(Duration::from_millis(100)));
        *self.udp_port.lock().unwrap() = actual_port;
        *self.running.lock().unwrap() = true;

        // TUN -> UDP
        let sess_r = session.clone();
        let udp_tx = udp.clone();
        let mapping = self.mapping.clone();
        let stop = self.stop_flag.clone();
        let my_ip_str = my_ip.to_string();
        thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let pkt = match sess_r.receive_blocking() {
                    Ok(p) => p,
                    Err(_) => break,
                };
                let data = pkt.bytes();
                if data.len() < 20 || (data[0] >> 4) != 4 {
                    continue;
                }
                let dst = format!("{}.{}.{}.{}", data[16], data[17], data[18], data[19]);
                if dst == my_ip_str {
                    continue;
                }
                let peer = mapping.lock().unwrap().get(&dst).cloned();
                if let Some(p) = peer {
                    if p.udp_port == 0 || p.real_ip.is_empty() {
                        continue;
                    }
                    let target = format_target(&p.real_ip, p.udp_port);
                    if let Ok(addr) = target.parse::<std::net::SocketAddr>() {
                        let _ = udp_tx.send_to(data, addr);
                    }
                }
            }
        });

        // UDP -> TUN
        let sess_w = session.clone();
        let udp_r = udp.clone();
        let stop2 = self.stop_flag.clone();
        thread::spawn(move || {
            let mut buf = vec![0u8; 65535];
            while !stop2.load(Ordering::SeqCst) {
                match udp_r.recv_from(&mut buf) {
                    Ok((n, _)) if n >= 20 && n <= 65535 => {
                        if (buf[0] >> 4) != 4 {
                            continue;
                        }
                        if let Ok(mut packet) = sess_w.allocate_send_packet(n as u16) {
                            packet.bytes_mut().copy_from_slice(&buf[..n]);
                            sess_w.send_packet(packet);
                        }
                    }
                    _ => continue,
                }
            }
        });

        Ok(actual_port)
    }
}

#[cfg(windows)]
fn format_target(real_ip: &str, port: u16) -> String {
    if real_ip.contains(':') {
        format!("[{}]:{}", real_ip, port)
    } else {
        format!("{}:{}", real_ip, port)
    }
}

#[cfg(windows)]
fn prefix_to_mask(prefix: u8) -> std::net::Ipv4Addr {
    let v = if prefix == 0 { 0u32 } else { (!0u32) << (32 - prefix) };
    std::net::Ipv4Addr::from(v)
}

impl Default for TunState {
    fn default() -> Self {
        Self::new()
    }
}

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const CTRL_PREFIX: &str = "SCVP1";
const KEEP_INTERVAL: Duration = Duration::from_secs(1);
const RX_TIMEOUT: Duration = Duration::from_secs(15);
const DEFAULT_LINK_TIMEOUT_MS: u64 = 15_000;
const V6_PUNCH_FALLBACK_AFTER: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, serde::Deserialize)]
pub struct RelayConfig {
    pub mode: String,
    #[serde(default)]
    pub udp_port: u16,
    #[serde(default)]
    pub server_addr: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct TunConfig {
    pub my_virtual_ip: String,
    pub subnet_base: String,
    #[serde(default)]
    pub udp_listen_port: u16,
    #[serde(default)]
    pub stun_server: Option<String>,
    #[serde(default)]
    pub link_timeout_ms: Option<u64>,
    #[serde(default)]
    pub room_code: String,
    #[serde(default)]
    pub relay: Option<RelayConfig>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct PeerInfo {
    pub real_ip: String,
    #[serde(default)]
    pub udp_port: u16,
    #[serde(default)]
    pub ipv6: Option<String>,
    #[serde(default)]
    pub has_ipv6: bool,
    #[serde(default)]
    pub public_ip: Option<String>,
    #[serde(default)]
    pub public_port: u16,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct LinkStatus {
    pub virtual_ip: String,
    pub state: String,
    pub mode: String,
    pub remote_addr: String,
    pub peer_has_ipv6: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct NetProbe {
    pub has_ipv6: bool,
    pub ipv6: String,
    pub public_ip: String,
    pub public_port: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LinkState {
    Connecting,
    Established,
    Failed,
}

#[derive(Debug, Clone)]
struct PeerLink {
    info: PeerInfo,
    state: LinkState,
    mode: &'static str,
    remote: Option<SocketAddr>,
    started: Instant,
    last_rx: Instant,
    last_tx: Instant,
}

impl PeerLink {
    fn new(info: PeerInfo, now: Instant) -> Self {
        Self {
            info,
            state: LinkState::Connecting,
            mode: "",
            remote: None,
            started: now,
            last_rx: now,
            last_tx: now,
        }
    }
}

#[derive(Default)]
struct LinkTable {
    peers: HashMap<String, PeerLink>,
}

#[derive(Debug, Clone, Default)]
struct ProbeNet {
    has_ipv6: bool,
    ipv6: String,
    public_ip: String,
    public_port: u16,
}

// TUN 全局代理状态 qwq
pub struct TunState {
    running: Mutex<bool>,
    mapping: Arc<Mutex<HashMap<String, PeerInfo>>>,
    links: Arc<Mutex<LinkTable>>,
    routed: Arc<Mutex<HashSet<String>>>,
    probe: Mutex<ProbeNet>,
    udp_port: Mutex<u16>,
    tun_name: Mutex<Option<String>>,
    last_subnet: Mutex<Option<String>>,
    last_vip: Mutex<Option<String>>,
    relay_out: Arc<Mutex<VecDeque<Vec<u8>>>>,
    stop_flag: Arc<AtomicBool>,
    #[cfg(windows)]
    session: Mutex<Option<Arc<wintun::Session>>>,
}

impl TunState {
    pub fn new() -> Self {
        TunState {
            running: Mutex::new(false),
            mapping: Arc::new(Mutex::new(HashMap::new())),
            links: Arc::new(Mutex::new(LinkTable::default())),
            routed: Arc::new(Mutex::new(HashSet::new())),
            probe: Mutex::new(ProbeNet::default()),
            udp_port: Mutex::new(0),
            tun_name: Mutex::new(None),
            last_subnet: Mutex::new(None),
            last_vip: Mutex::new(None),
            relay_out: Arc::new(Mutex::new(VecDeque::new())),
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

    pub fn net_info(&self) -> (bool, String, String, u16) {
        let p = self.probe.lock().unwrap();
        (p.has_ipv6, p.ipv6.clone(), p.public_ip.clone(), p.public_port)
    }

    pub fn links_status(&self) -> Vec<LinkStatus> {
        let t = self.links.lock().unwrap();
        let mut out: Vec<LinkStatus> = t
            .peers
            .iter()
            .map(|(vip, l)| LinkStatus {
                virtual_ip: vip.clone(),
                state: match l.state {
                    LinkState::Connecting => "connecting",
                    LinkState::Established => "established",
                    LinkState::Failed => "failed",
                }
                .into(),
                mode: l.mode.to_string(),
                remote_addr: l.remote.map(|a| a.to_string()).unwrap_or_default(),
                peer_has_ipv6: l.info.has_ipv6,
            })
            .collect();
        out.sort_by(|a, b| a.virtual_ip.cmp(&b.virtual_ip));
        out
    }

    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        *self.running.lock().unwrap() = false;
        *self.udp_port.lock().unwrap() = 0;
        self.links.lock().unwrap().peers.clear();
        self.relay_out.lock().unwrap().clear();
        *self.probe.lock().unwrap() = ProbeNet::default();

        #[cfg(windows)]
        {
            // 先摘掉智能分流加的 /32 路由 qwq
            if let Some(name) = self.tun_name.lock().unwrap().clone() {
                let vips: Vec<String> = {
                    let mut r = self.routed.lock().unwrap();
                    r.drain().collect()
                };
                for vip in vips {
                    del_host_route(&name, &vip);
                }
            }
            if let Some(sess) = self.session.lock().unwrap().take() {
                let _ = sess.shutdown();
            }
            remove_udp_rule();
            // 等读写线程退出, 释放 Session 后 Wintun 网卡和路由会自动消失
            std::thread::sleep(Duration::from_millis(200));
        }
        self.routed.lock().unwrap().clear();
        *self.last_vip.lock().unwrap() = None;
        *self.last_subnet.lock().unwrap() = None;
    }

    pub fn relay_drain(&self, max: usize) -> Vec<Vec<u8>> {
        let mut q = self.relay_out.lock().unwrap();
        let n = q.len().min(max.max(1));
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            if let Some(p) = q.pop_front() {
                out.push(p);
            }
        }
        out
    }

    #[cfg(windows)]
    pub fn relay_inject(&self, packets: &[Vec<u8>]) -> Result<usize, String> {
        let sess = self
            .session
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "TUN 未运行".to_string())?;
        let now = Instant::now();
        let mut injected = 0usize;
        for data in packets {
            if data.len() < 20 || data.len() > 4096 || (data[0] >> 4) != 4 {
                continue;
            }
            let src = format!("{}.{}.{}.{}", data[12], data[13], data[14], data[15]);
            let ok = {
                let mut t = self.links.lock().unwrap();
                if let Some(l) = t.peers.get_mut(&src) {
                    if l.state == LinkState::Established && l.mode == "relay" {
                        l.last_rx = now;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            };
            if !ok {
                continue;
            }
            if let Ok(mut pkt) = sess.allocate_send_packet(data.len() as u16) {
                pkt.bytes_mut().copy_from_slice(data);
                sess.send_packet(pkt);
                injected += 1;
            }
        }
        Ok(injected)
    }

    #[cfg(not(windows))]
    pub fn relay_inject(&self, _packets: &[Vec<u8>]) -> Result<usize, String> {
        Err("TUN 全局代理目前仅支持 Windows".into())
    }

    #[cfg(not(windows))]
    pub fn start(&self, _cfg: TunConfig) -> Result<u16, String> {
        Err("TUN 全局代理目前仅支持 Windows".into())
    }
}

pub fn b64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for c in data.chunks(3) {
        let b0 = c[0] as u32;
        let b1 = *c.get(1).unwrap_or(&0) as u32;
        let b2 = *c.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if c.len() > 1 { T[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if c.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
    }
    out
}

pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut vals = Vec::with_capacity(s.len());
    for b in s.bytes() {
        if b == b'=' {
            break;
        }
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'\r' | b'\n' | b' ' => continue,
            _ => return None,
        };
        vals.push(v);
    }
    let mut out = Vec::with_capacity(vals.len() * 3 / 4);
    for chunk in vals.chunks(4) {
        let len = chunk.len();
        if len < 2 {
            break;
        }
        let mut n = 0u32;
        for i in 0..4 {
            n = (n << 6) | (*chunk.get(i).unwrap_or(&0) as u32);
        }
        out.push(((n >> 16) & 0xff) as u8);
        if len > 2 {
            out.push(((n >> 8) & 0xff) as u8);
        }
        if len > 3 {
            out.push((n & 0xff) as u8);
        }
    }
    Some(out)
}

// 探测本机是否有公网IPv6 (UDP connect 不发包, 只看路由选的源地址) qwq
pub fn detect_ipv6() -> Option<String> {
    for dst in [
        "[2400:3200::1]:53",
        "[2001:4860:4860::8888]:53",
        "[240c::6666]:53",
    ] {
        let sock = match UdpSocket::bind("[::]:0") {
            Ok(s) => s,
            Err(_) => return None,
        };
        if sock.connect(dst).is_err() {
            continue;
        }
        if let Ok(SocketAddr::V6(a)) = sock.local_addr() {
            if is_global_v6(*a.ip()) {
                return Some(a.ip().to_string());
            }
        }
    }
    None
}

fn is_global_v6(ip: Ipv6Addr) -> bool {
    if ip.is_unspecified() || ip.is_loopback() || ip.is_multicast() {
        return false;
    }
    let s = ip.segments();
    // 只认全球单播 2000::/3, 链路本地/ULA 不算能直连
    (s[0] & 0xe000) == 0x2000
}

fn resolve_v4(server: &str) -> Option<SocketAddr> {
    if let Some(port) = server.strip_prefix("localhost:") {
        if let Ok(p) = port.parse::<u16>() {
            return Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), p));
        }
    }
    use std::net::ToSocketAddrs;
    server.to_socket_addrs().ok()?.find(|a| a.is_ipv4())
}

// 公共STUN服务器: 信令走Cloudflare/CDN时UDP到不了源站, 用公共服务拿公网映射 qwq
const PUBLIC_STUN_SERVERS: &[&str] = &[
    "stun.miwifi.com:3478",
    "stun.qq.com:3478",
    "stun.chat.bilibili.com:3478",
    "stun.cloudflare.com:3478",
    "stun.l.google.com:19302",
];

fn stun_parse_response(buf: &[u8]) -> Option<(String, u16)> {
    if buf.len() < 20 {
        return None;
    }
    let typ = u16::from_be_bytes([buf[0], buf[1]]);
    if typ != 0x0101 {
        return None;
    }
    if u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]) != 0x2112A442 {
        return None;
    }
    let len = u16::from_be_bytes([buf[2], buf[3]]) as usize;
    let end = (20 + len).min(buf.len());
    let mut i = 20usize;
    while i + 4 <= end {
        let attr = u16::from_be_bytes([buf[i], buf[i + 1]]);
        let alen = u16::from_be_bytes([buf[i + 2], buf[i + 3]]) as usize;
        let vstart = i + 4;
        if vstart + alen > end {
            break;
        }
        let val = &buf[vstart..vstart + alen];
        if attr == 0x0020 && alen >= 8 {
            // XOR-MAPPED-ADDRESS
            let family = val[1];
            let port = u16::from_be_bytes([val[2], val[3]]) ^ 0x2112;
            if family == 0x01 {
                let x = u32::from_be_bytes([val[4], val[5], val[6], val[7]]) ^ 0x2112A442;
                return Some((Ipv4Addr::from(x).to_string(), port));
            }
        } else if attr == 0x0001 && alen >= 8 {
            // MAPPED-ADDRESS (老STUN兼容)
            let family = val[1];
            let port = u16::from_be_bytes([val[2], val[3]]);
            if family == 0x01 {
                let ip = Ipv4Addr::new(val[4], val[5], val[6], val[7]);
                return Some((ip.to_string(), port));
            }
        }
        i = vstart + ((alen + 3) & !3);
    }
    None
}

// 标准STUN Binding Request (RFC5389) qwq
fn stun_std_query(sock: &UdpSocket, server: &str, attempts: usize) -> Option<(String, u16, SocketAddr)> {
    let dst = resolve_v4(server)?;
    let mut req = [0u8; 20];
    req[0] = 0x00;
    req[1] = 0x01;
    req[4..8].copy_from_slice(&0x2112A442u32.to_be_bytes());
    let mut seed: u128 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
        ^ ((std::process::id() as u128) << 40)
        ^ ((sock.local_addr().map(|a| a.port() as u128).unwrap_or(0)) << 80);
    for b in req[8..20].iter_mut() {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        *b = (seed >> 33) as u8;
    }
    let _ = sock.set_read_timeout(Some(Duration::from_millis(300)));
    let mut buf = [0u8; 256];
    let mut result = None;
    for _ in 0..attempts.max(1) {
        if sock.send_to(&req, dst).is_err() {
            break;
        }
        if let Ok((n, _)) = sock.recv_from(&mut buf) {
            if n >= 20 && buf[8..20] == req[8..20] {
                if let Some((ip, port)) = stun_parse_response(&buf[..n]) {
                    result = Some((ip, port, dst));
                    break;
                }
            }
        }
    }
    let _ = sock.set_read_timeout(Some(Duration::from_millis(100)));
    result
}

fn query_public_mapping(sock: &UdpSocket, preferred: Option<&str>) -> Option<(String, u16, SocketAddr)> {
    if let Some(srv) = preferred {
        if let Some(m) = stun_std_query(sock, srv, 1) {
            return Some(m);
        }
    }
    for srv in PUBLIC_STUN_SERVERS {
        if let Some(m) = stun_std_query(sock, srv, 2) {
            return Some(m);
        }
    }
    None
}

pub fn net_probe(server: &str) -> NetProbe {
    let ipv6 = detect_ipv6();
    let mut public_ip = String::new();
    let mut public_port = 0u16;
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if let Some((ip, port, _)) = query_public_mapping(&sock, Some(server)) {
            public_ip = ip;
            public_port = port;
        }
    }
    NetProbe {
        has_ipv6: ipv6.is_some(),
        ipv6: ipv6.unwrap_or_default(),
        public_ip,
        public_port,
    }
}

fn target_addr(ip: &str, port: u16) -> Option<SocketAddr> {
    let ip = ip.trim();
    if ip.is_empty() || port == 0 {
        return None;
    }
    let ip: IpAddr = ip.trim_matches(|c| c == '[' || c == ']').parse().ok()?;
    Some(SocketAddr::new(ip, port))
}

#[cfg(windows)]
impl TunState {
    pub fn start(&self, cfg: TunConfig) -> Result<u16, String> {
        use std::process::Command;
        use std::thread;

        if self.is_running() {
            self.stop();
            thread::sleep(Duration::from_millis(200));
        }
        self.stop_flag.store(false, Ordering::SeqCst);
        self.links.lock().unwrap().peers.clear();
        *self.probe.lock().unwrap() = ProbeNet::default();

        let my_ip: Ipv4Addr = cfg
            .my_virtual_ip
            .trim()
            .parse()
            .map_err(|e| format!("虚拟IP解析失败 '{}': {}", cfg.my_virtual_ip, e))?;
        let my_ip_str = my_ip.to_string();
        // 虚拟网关: 每个房间网段的 .1, 只做本机虚拟网关标识和分流锚点
        let base_norm = {
            let b = cfg.subnet_base.trim();
            if b.ends_with('.') { b.to_string() } else { format!("{}.", b) }
        };
        let gateway_ip: Ipv4Addr = format!("{}1", base_norm)
            .parse()
            .map_err(|e| format!("虚拟网关解析失败 '{}1': {}", base_norm, e))?;
        let gateway_str = gateway_ip.to_string();
        let subnet_net = format!("{}.0", base_norm.trim_end_matches('.'));
        let subnet_cidr = format!("{}/24", subnet_net);
        // /32 网卡: 不自动生成整段路由, 避免把同网段非组网IP也截进TUN qwq
        let mask = Ipv4Addr::new(255, 255, 255, 255);

        let wintun = unsafe { wintun::load() }
            .map_err(|e| format!("加载 wintun.dll 失败: {}", e))?;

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

        // 虚拟网关地址挂到 TUN 上 (skipassource 保证源IP永远是自己的虚拟IP)
        let gw_arg = format!("address={}/32", gateway_str);
        let _ = Command::new("netsh")
            .args([
                "interface", "ipv4", "add", "address", &format!("name={}", tun_name),
                &gw_arg, "skipassource=true", "store=active",
            ])
            .output();
        for _ in 0..5 {
            if let Ok(o) = Command::new("netsh")
                .args(["interface", "ipv4", "show", "addresses", &tun_name])
                .output()
            {
                if String::from_utf8_lossy(&o.stdout).contains(&gateway_str) {
                    break;
                }
            }
            thread::sleep(Duration::from_millis(100));
        }

        // 智能分流: 只给当前组网成员的虚拟IP加 /32 路由走TUN, 其它流量走系统默认路由直接放行
        {
            let peer_vips: Vec<String> = self
                .mapping
                .lock()
                .unwrap()
                .keys()
                .filter(|v| *v != &my_ip_str)
                .cloned()
                .collect();
            let mut rt = self.routed.lock().unwrap();
            rt.clear();
            for vip in peer_vips {
                if add_host_route(&tun_name, &vip) {
                    rt.insert(vip);
                }
            }
        }

        // 放行来自虚拟网段的 ICMP Echo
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
        // 放行组网虚拟IP的入站连接 (联机服务需要)
        let _ = Command::new("netsh")
            .args(["advfirewall", "firewall", "delete", "rule", "name=SCVLAN Mesh-In"])
            .output();
        let _ = Command::new("netsh")
            .args([
                "advfirewall", "firewall", "add", "rule", "name=SCVLAN Mesh-In",
                "dir=in", "action=allow", "protocol=any",
                "localip=10.0.0.0/8", "remoteip=10.0.0.0/8", "profile=any",
            ])
            .output();

        // 数据面 socket: v4 + 同端口 v6(仅v6), 方便 IPv6 直连
        let v4 = Arc::new(
            UdpSocket::bind(format!("0.0.0.0:{}", cfg.udp_listen_port))
                .map_err(|e| format!("UDP 监听失败: {}", e))?,
        );
        let actual_port = v4
            .local_addr()
            .map_err(|e| format!("获取UDP端口失败: {}", e))?
            .port();
        // 放行入站UDP, 不然远程对端的 HELLO/打洞包会被Windows防火墙吃掉 qwq
        allow_udp_in(actual_port);
        let _ = v4.set_read_timeout(Some(Duration::from_millis(100)));
        let v6 = bind_v6_socket(actual_port).map(Arc::new);
        if let Some(s) = &v6 {
            let _ = s.set_read_timeout(Some(Duration::from_millis(100)));
        }

        let ipv6 = detect_ipv6();
        let my_has_v6 = ipv6.is_some() && v6.is_some();
        let mut public_ip = String::new();
        let mut public_port = 0u16;
        let mut nat_keep_target: Option<SocketAddr> = None;
        if let Some((ip, port, dst)) = query_public_mapping(&v4, cfg.stun_server.as_deref()) {
            public_ip = ip;
            public_port = port;
            nat_keep_target = Some(dst);
        }
        {
            let mut p = self.probe.lock().unwrap();
            p.has_ipv6 = my_has_v6;
            p.ipv6 = if my_has_v6 { ipv6.unwrap_or_default() } else { String::new() };
            p.public_ip = public_ip;
            p.public_port = public_port;
        }

        *self.udp_port.lock().unwrap() = actual_port;
        *self.running.lock().unwrap() = true;

        let my_vip = my_ip_str.clone();
        let room_code = cfg.room_code.trim().to_uppercase();
        let relay_mode = cfg
            .relay
            .as_ref()
            .map(|r| r.mode.trim().to_lowercase())
            .unwrap_or_default();
        let mut relay_ready = relay_mode == "http" && !room_code.is_empty();
        let mut relay_udp: Option<(Arc<UdpSocket>, SocketAddr)> = None;
        if relay_mode == "udp" && !room_code.is_empty() {
            if let Some(rc) = &cfg.relay {
                if rc.udp_port > 0 {
                    let hostport = if rc.server_addr.contains(':') {
                        rc.server_addr.trim().to_string()
                    } else {
                        format!("{}:{}", rc.server_addr.trim(), rc.udp_port)
                    };
                    if let Some(target) = resolve_relay_addr(&hostport) {
                        let bind_addr = if target.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" };
                        if let Ok(sock) = UdpSocket::bind(bind_addr) {
                            let _ = sock.set_read_timeout(Some(Duration::from_millis(30)));
                            relay_udp = Some((Arc::new(sock), target));
                            relay_ready = true;
                        }
                    }
                }
            }
        }
        let relay_out_tx = self.relay_out.clone();

        let table = self.links.clone();
        let mapping = self.mapping.clone();
        let routed = self.routed.clone();
        let tun_name_c = tun_name.clone();
        let stop = self.stop_flag.clone();

        // TUN -> UDP / 中继发送队列
        {
            let sess_r = session.clone();
            let v4_tx = v4.clone();
            let v6_tx = v6.clone();
            let table = table.clone();
            let relay_out = relay_out_tx.clone();
            let stop = stop.clone();
            let my_ip_str = my_ip_str.clone();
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
                    let target = {
                        let t = table.lock().unwrap();
                        t.peers.get(&dst).and_then(|l| {
                            if l.state == LinkState::Established {
                                if l.mode == "relay" {
                                    Some((true, None))
                                } else {
                                    Some((false, l.remote))
                                }
                            } else {
                                None
                            }
                        })
                    };
                    if let Some((relayed, addr)) = target {
                        if relayed {
                            let mut q = relay_out.lock().unwrap();
                            if q.len() >= 2048 {
                                q.pop_front();
                            }
                            q.push_back(data.to_vec());
                        } else if let Some(addr) = addr {
                            match addr {
                                SocketAddr::V4(_) => {
                                    let _ = v4_tx.send_to(data, addr);
                                }
                                SocketAddr::V6(_) => {
                                    if let Some(s6) = &v6_tx {
                                        let _ = s6.send_to(data, addr);
                                    }
                                }
                            }
                        }
                    }
                }
            });
        }

        // UDP socket -> 分发 (控制/数据/注入TUN)
        spawn_udp_reader(
            v4.clone(),
            session.clone(),
            table.clone(),
            my_vip.clone(),
            my_has_v6,
            v4.clone(),
            v6.clone(),
            stop.clone(),
        );
        if let Some(s6) = v6.clone() {
            spawn_udp_reader(
                s6,
                session.clone(),
                table.clone(),
                my_vip.clone(),
                my_has_v6,
                v4.clone(),
                v6.clone(),
                stop.clone(),
            );
        }

        // UDP 中转收发线程 (relay_mode=udp 时启用)
        if let Some((rsock, target)) = relay_udp {
            let sess = session.clone();
            let table = table.clone();
            let outq = relay_out_tx.clone();
            let stop = stop.clone();
            let my_vip = my_vip.clone();
            let room = room_code.clone();
            thread::spawn(move || {
                let header = format!("SCVPR1 {} {}\n", room, my_vip);
                let mut last_reg = Instant::now() - Duration::from_secs(10);
                let mut buf = vec![0u8; 65535];
                while !stop.load(Ordering::SeqCst) {
                    let now = Instant::now();
                    if now.duration_since(last_reg) >= Duration::from_secs(5) {
                        let _ = rsock.send_to(header.as_bytes(), target);
                        last_reg = now;
                    }
                    let mut batch: Vec<Vec<u8>> = Vec::new();
                    {
                        let mut q = outq.lock().unwrap();
                        for _ in 0..64 {
                            match q.pop_front() {
                                Some(p) => batch.push(p),
                                None => break,
                            }
                        }
                    }
                    for p in batch {
                        let mut frame = Vec::with_capacity(header.len() + p.len());
                        frame.extend_from_slice(header.as_bytes());
                        frame.extend_from_slice(&p);
                        let _ = rsock.send_to(&frame, target);
                    }
                    match rsock.recv_from(&mut buf) {
                        Ok((n, _)) => {
                            let data = &buf[..n];
                            if !data.starts_with(b"SCVPR1 ") {
                                continue;
                            }
                            let nl = match data.iter().position(|&b| b == b'\n') {
                                Some(i) => i,
                                None => continue,
                            };
                            let hdr = String::from_utf8_lossy(&data[8..nl]);
                            let parts: Vec<&str> = hdr.split_whitespace().collect();
                            if parts.len() < 2 {
                                continue;
                            }
                            let src_vip = parts[1];
                            let payload = &data[nl + 1..];
                            if payload.len() < 20 || payload.len() > 4096 || (payload[0] >> 4) != 4 {
                                continue;
                            }
                            let pkt_src = format!("{}.{}.{}.{}", payload[12], payload[13], payload[14], payload[15]);
                            if pkt_src != src_vip {
                                continue;
                            }
                            let ok = {
                                let mut t = table.lock().unwrap();
                                if let Some(l) = t.peers.get_mut(src_vip) {
                                    if l.state == LinkState::Established && l.mode == "relay" {
                                        l.last_rx = Instant::now();
                                        true
                                    } else {
                                        false
                                    }
                                } else {
                                    false
                                }
                            };
                            if ok {
                                if let Ok(mut pkt) = sess.allocate_send_packet(payload.len() as u16) {
                                    pkt.bytes_mut().copy_from_slice(payload);
                                    sess.send_packet(pkt);
                                }
                            }
                        }
                        Err(ref e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                || e.kind() == std::io::ErrorKind::TimedOut => {}
                        Err(_) => break,
                    }
                }
            });
        }

        // 链路管理: 映射同步/路由分流/握手/打洞/保活/超时/中继兜底
        let link_timeout = Duration::from_millis(cfg.link_timeout_ms.unwrap_or(DEFAULT_LINK_TIMEOUT_MS));
        let v4c = v4.clone();
        let v6c = v6.clone();
        let nat_v4 = v4.clone();
        thread::spawn(move || {
            let hello_msg = format!("{} HELLO {}", CTRL_PREFIX, my_vip);
            let keep_msg = format!("{} KEEP {}", CTRL_PREFIX, my_vip);
            let mut last_nat_keep = Instant::now();
            while !stop.load(Ordering::SeqCst) {
                let now = Instant::now();

                // 定时给STUN服务器发个包, 保活NAT映射端口不被回收
                if let Some(dst) = nat_keep_target {
                    if now.duration_since(last_nat_keep) >= Duration::from_secs(15) {
                        let mut req = [0u8; 20];
                        req[0] = 0x00;
                        req[1] = 0x01;
                        req[4..8].copy_from_slice(&0x2112A442u32.to_be_bytes());
                        let _ = nat_v4.send_to(&req, dst);
                        last_nat_keep = now;
                    }
                }

                // 同步服务端成员映射
                {
                    let latest = mapping.lock().unwrap().clone();
                    let mut t = table.lock().unwrap();
                    t.peers.retain(|vip, _| vip != &my_vip && latest.contains_key(vip));
                    for (vip, info) in latest.into_iter() {
                        if vip == my_vip {
                            continue;
                        }
                        match t.peers.get_mut(&vip) {
                            Some(l) => {
                                if l.info != info {
                                    l.info = info;
                                    // 对端刚登记端口/换地址, 重新给完整握手时间
                                    if l.state == LinkState::Connecting {
                                        l.started = now;
                                        l.last_rx = now;
                                    }
                                }
                            }
                            None => {
                                t.peers.insert(vip, PeerLink::new(info, now));
                            }
                        }
                    }
                }

                // 成员变化时同步 /32 分流路由
                {
                    let desired: HashSet<String> = table.lock().unwrap().peers.keys().cloned().collect();
                    sync_peer_routes(&tun_name_c, &desired, &routed);
                }

                // 发握手/保活 + 超时判定
                {
                    let mut t = table.lock().unwrap();
                    for l in t.peers.values_mut() {
                        if l.state == LinkState::Failed {
                            continue;
                        }
                        if l.state == LinkState::Connecting {
                            if !has_primary_target(&l.info, my_has_v6) {
                                // 对端TUN还没起来/端口还没登记, 此时不计入握手超时
                                l.started = now;
                                continue;
                            }
                            if now.duration_since(l.started) >= link_timeout {
                                // 打洞/直连失败: 有服务端转发兜底就切中继, 否则判失败 qwq
                                if relay_ready {
                                    l.state = LinkState::Established;
                                    l.mode = "relay";
                                    l.remote = None;
                                    l.last_rx = now;
                                    l.last_tx = now;
                                } else {
                                    l.state = LinkState::Failed;
                                    l.mode = "";
                                    l.remote = None;
                                }
                                continue;
                            }
                            let peer_v6 = l.info.has_ipv6
                                && l.info.ipv6.as_deref().map(|s| !s.is_empty()).unwrap_or(false);
                            let both_v6 = my_has_v6 && peer_v6;
                            let mut targets: Vec<SocketAddr> = Vec::new();
                            if both_v6 {
                                if let Some(a) = target_addr(l.info.ipv6.as_deref().unwrap_or(""), l.info.udp_port) {
                                    targets.push(a);
                                }
                            }
                            // 没v6直接打洞; 双方有v6但直连4秒没通也兜底打洞
                            let try_punch = !both_v6 || now.duration_since(l.started) >= V6_PUNCH_FALLBACK_AFTER;
                            if try_punch {
                                if let Some(pip) = l.info.public_ip.as_deref() {
                                    if let Some(a) = target_addr(pip, l.info.public_port) {
                                        if !targets.contains(&a) {
                                            targets.push(a);
                                        }
                                    }
                                }
                                if let Some(a) = target_addr(&l.info.real_ip, l.info.udp_port) {
                                    if !targets.contains(&a) {
                                        targets.push(a);
                                    }
                                }
                            }
                            for a in targets {
                                send_control(&hello_msg, a, &v4c, &v6c);
                            }
                            l.last_tx = now;
                        } else {
                            if l.mode == "relay" {
                                // 中继链路靠服务端转发, 不走UDP保活
                                continue;
                            }
                            if now.duration_since(l.last_rx) >= RX_TIMEOUT {
                                // 保活断了, 回到连接中重新握手
                                l.state = LinkState::Connecting;
                                l.mode = "";
                                l.remote = None;
                                l.started = now;
                                l.last_rx = now;
                                continue;
                            }
                            if now.duration_since(l.last_tx) >= KEEP_INTERVAL {
                                if let Some(remote) = l.remote {
                                    send_control(&keep_msg, remote, &v4c, &v6c);
                                    l.last_tx = now;
                                }
                            }
                        }
                    }
                }

                thread::sleep(Duration::from_millis(300));
            }
        });

        Ok(actual_port)
    }
}

#[cfg(windows)]
fn bind_v6_socket(port: u16) -> Option<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let sock = Socket::new(Domain::IPV6, Type::DGRAM, Some(Protocol::UDP)).ok()?;
    sock.set_only_v6(true).ok()?;
    let addr: SocketAddr = SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), port);
    sock.bind(&addr.into()).ok()?;
    Some(sock.into())
}

#[cfg(windows)]
fn send_control(msg: &str, to: SocketAddr, v4: &Arc<UdpSocket>, v6: &Option<Arc<UdpSocket>>) {
    match to {
        SocketAddr::V4(_) => {
            let _ = v4.send_to(msg.as_bytes(), to);
        }
        SocketAddr::V6(_) => {
            if let Some(s6) = v6 {
                let _ = s6.send_to(msg.as_bytes(), to);
            }
        }
    }
}

#[cfg(windows)]
fn has_primary_target(info: &PeerInfo, my_has_v6: bool) -> bool {
    if info.udp_port == 0 {
        return false;
    }
    let peer_v6 = info.has_ipv6
        && info.ipv6.as_deref().map(|s| !s.is_empty()).unwrap_or(false);
    if my_has_v6 && peer_v6 {
        return target_addr(info.ipv6.as_deref().unwrap_or(""), info.udp_port).is_some();
    }
    if let Some(pip) = info.public_ip.as_deref() {
        if target_addr(pip, info.public_port).is_some() {
            return true;
        }
    }
    target_addr(&info.real_ip, info.udp_port).is_some()
}

fn resolve_relay_addr(hostport: &str) -> Option<SocketAddr> {
    use std::net::ToSocketAddrs;
    let addrs: Vec<SocketAddr> = hostport.to_socket_addrs().ok()?.collect();
    addrs.iter().find(|a| a.is_ipv4()).copied().or_else(|| addrs.first().copied())
}

#[cfg(windows)]
fn allow_udp_in(port: u16) {
    use std::process::Command;
    let _ = Command::new("netsh")
        .args(["advfirewall", "firewall", "delete", "rule", "name=SCVLAN UDP-In"])
        .output();
    let port_arg = format!("localport={}", port);
    let _ = Command::new("netsh")
        .args([
            "advfirewall", "firewall", "add", "rule", "name=SCVLAN UDP-In",
            "dir=in", "action=allow", "protocol=UDP", &port_arg,
            "profile=any",
        ])
        .output();
}

#[cfg(windows)]
fn remove_udp_rule() {
    let _ = std::process::Command::new("netsh")
        .args(["advfirewall", "firewall", "delete", "rule", "name=SCVLAN UDP-In"])
        .output();
}

#[cfg(windows)]
fn establish(link: &mut PeerLink, from: SocketAddr, my_has_v6: bool, now: Instant) {
    let peer_v6 = link.info.has_ipv6
        && link.info.ipv6.as_deref().map(|s| !s.is_empty()).unwrap_or(false);
    let mode = if my_has_v6 && peer_v6 && from.is_ipv6() { "ipv6" } else { "punch" };
    link.state = LinkState::Established;
    link.mode = mode;
    link.remote = Some(from);
    link.last_rx = now;
    link.last_tx = now;
}

#[cfg(windows)]
fn spawn_udp_reader(
    sock: Arc<UdpSocket>,
    session: Arc<wintun::Session>,
    table: Arc<Mutex<LinkTable>>,
    my_vip: String,
    my_has_v6: bool,
    v4: Arc<UdpSocket>,
    v6: Option<Arc<UdpSocket>>,
    stop: Arc<AtomicBool>,
) {
    use std::thread;
    thread::spawn(move || {
        let mut buf = vec![0u8; 65535];
        while !stop.load(Ordering::SeqCst) {
            match sock.recv_from(&mut buf) {
                Ok((n, from)) => {
                    handle_udp_datagram(&buf[..n], from, &table, &my_vip, my_has_v6, &v4, &v6, &session);
                }
                Err(_) => continue,
            }
        }
    });
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn handle_udp_datagram(
    data: &[u8],
    from: SocketAddr,
    table: &Arc<Mutex<LinkTable>>,
    my_vip: &str,
    my_has_v6: bool,
    v4: &Arc<UdpSocket>,
    v6: &Option<Arc<UdpSocket>>,
    session: &Arc<wintun::Session>,
) {
    // IPv4业务包: 只收已建立对端的, 注入TUN
    if data.len() >= 20 && (data[0] >> 4) == 4 {
        let accepted = {
            let mut t = table.lock().unwrap();
            let now = Instant::now();
            let mut matched: Option<String> = None;
            for (vip, l) in t.peers.iter() {
                if l.state == LinkState::Established && l.remote == Some(from) {
                    matched = Some(vip.clone());
                    break;
                }
            }
            if let Some(vip) = matched {
                if let Some(l) = t.peers.get_mut(&vip) {
                    l.last_rx = now;
                }
                true
            } else {
                false
            }
        };
        if accepted {
            if let Ok(mut packet) = session.allocate_send_packet(data.len() as u16) {
                packet.bytes_mut().copy_from_slice(data);
                session.send_packet(packet);
            }
        }
        return;
    }

    if !data.starts_with(CTRL_PREFIX.as_bytes()) {
        return;
    }
    let text = String::from_utf8_lossy(data);
    let parts: Vec<&str> = text.split_whitespace().collect();
    if parts.len() < 3 {
        return;
    }
    let kind = parts[1];
    let vip = parts[2];
    if vip == my_vip {
        return;
    }

    let now = Instant::now();
    let mut reply_ack = false;
    {
        let mut t = table.lock().unwrap();
        if let Some(link) = t.peers.get_mut(vip) {
            if link.state == LinkState::Established && link.mode == "relay" {
                // 中继链路保持稳定, 不被P2P控制包改写 qwq
            } else {
                match kind {
                    "HELLO" => {
                        reply_ack = true;
                        link.last_rx = now;
                        if link.state != LinkState::Established {
                            establish(link, from, my_has_v6, now);
                        } else if link.remote != Some(from) {
                            link.remote = Some(from);
                        }
                    }
                    "ACK" => {
                        link.last_rx = now;
                        if link.state != LinkState::Established {
                            establish(link, from, my_has_v6, now);
                        } else if link.remote != Some(from) {
                            link.remote = Some(from);
                        }
                    }
                    "KEEP" => {
                        link.last_rx = now;
                        if link.state == LinkState::Connecting {
                            reply_ack = true;
                            establish(link, from, my_has_v6, now);
                        } else if link.remote != Some(from) {
                            link.remote = Some(from);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    if reply_ack {
        let ack = format!("{} ACK {}", CTRL_PREFIX, my_vip);
        send_control(&ack, from, v4, v6);
    }
}

#[cfg(windows)]
fn add_host_route(tun_name: &str, vip: &str) -> bool {
    use std::process::Command;
    let dest = format!("{}/32", vip);
    Command::new("netsh")
        .args(["interface", "ipv4", "add", "route", &dest, tun_name, "0.0.0.0", "metric=1", "store=active"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(windows)]
fn del_host_route(tun_name: &str, vip: &str) {
    use std::process::Command;
    let dest = format!("{}/32", vip);
    let _ = Command::new("netsh")
        .args(["interface", "ipv4", "delete", "route", &dest, tun_name])
        .output();
}

#[cfg(windows)]
fn sync_peer_routes(tun_name: &str, desired: &HashSet<String>, routed: &Arc<Mutex<HashSet<String>>>) {
    let mut cur = routed.lock().unwrap();
    let to_add: Vec<String> = desired.iter().filter(|v| !cur.contains(*v)).cloned().collect();
    for v in to_add {
        if add_host_route(tun_name, &v) {
            cur.insert(v);
        }
    }
    let to_del: Vec<String> = cur.iter().filter(|v| !desired.contains(*v)).cloned().collect();
    for v in to_del {
        del_host_route(tun_name, &v);
        cur.remove(&v);
    }
}

impl Default for TunState {
    fn default() -> Self {
        Self::new()
    }
}

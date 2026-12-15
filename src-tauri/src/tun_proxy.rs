use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub struct TunConfig {
    pub my_virtual_ip: String,
    pub subnet_base: String,
    pub udp_listen_port: u16,
}

pub struct TunState {
    running: Mutex<bool>,
    mapping: Mutex<HashMap<String, String>>,
    udp_port: Mutex<u16>,
    cancel: Mutex<Option<std::sync::mpsc::Sender<()>>>,
}

impl TunState {
    pub fn new() -> Self {
        TunState {
            running: Mutex::new(false),
            mapping: Mutex::new(HashMap::new()),
            udp_port: Mutex::new(0),
            cancel: Mutex::new(None),
        }
    }

    pub fn update_mapping(&self, m: HashMap<String, String>) {
        *self.mapping.lock().unwrap() = m;
    }

    pub fn set_udp_port(&self, port: u16) {
        *self.udp_port.lock().unwrap() = port;
    }

    pub fn udp_port(&self) -> u16 {
        *self.udp_port.lock().unwrap()
    }

    pub fn is_running(&self) -> bool {
        *self.running.lock().unwrap()
    }

    pub fn stop(&self) {
        *self.running.lock().unwrap() = false;
        if let Some(tx) = self.cancel.lock().unwrap().take() {
            let _ = tx.send(());
        }
    }

    pub fn start(&self, cfg: TunConfig) -> Result<u16, String> {
        if self.is_running() {
            self.stop();
            thread::sleep(Duration::from_millis(150));
        }

        let my_ip = Ipv4Addr::from_str(&cfg.my_virtual_ip)
            .map_err(|e| format!("虚拟 IP 解析失败: {}", e))?;

        // 前缀 24 / 16
        let prefix = if cfg.subnet_base.starts_with("10.") { 16 } else { 24 };
        let mask = prefix_to_mask(prefix);

        // 网关 (subnet_base + 1)
        let gateway = compute_gateway(&cfg.subnet_base);
        let gw_ip = Ipv4Addr::from_str(&gateway)
            .map_err(|e| format!("网关解析失败: {}", e))?;

        let address = IpAddr::V4(my_ip);

        let mut tun = tun::Configuration::default()
            .address(address)
            .netmask(mask)
            .build()
            .map_err(|e| format!("创建 TUN 失败 (可能需要管理员权限): {}", e))?;

        tun.set_up().map_err(|e| format!("set_up 失败: {}", e))?;

        let tun_name = tun.name().to_string();
        println!("[SCVLAN-TUN] 创建成功 name={} ip={} gateway={}", tun_name, my_ip, gateway);

        // 尝试加路由
        if let Err(e) = tun.add_route(gateway, mask, IpAddr::V4(my_ip)) {
            println!("[SCVLAN-TUN] add_route 警告 (可忽略): {}", e);
        }

        let bind_addr = format!("[::]:{}", cfg.udp_listen_port);
        let udp_socket = Arc::new(
            UdpSocket::bind(&bind_addr)
                .map_err(|e| format!("UDP 监听失败 {}: {}", bind_addr, e))?,
        );
        let actual_port = udp_socket.local_addr().unwrap().port();
        *self.udp_port.lock().unwrap() = actual_port;
        println!("[SCVLAN-TUN] UDP 封装端口={}", actual_port);

        *self.running.lock().unwrap() = true;

        let (cancel_tx, cancel_rx) = std::sync::mpsc::channel::<()>();
        *self.cancel.lock().unwrap() = Some(cancel_tx);

        let tun_clone = tun.try_clone().map_err(|e| format!("clone tun: {}", e))?;
        let udp_s = udp_socket.clone();
        let mapping_state = self.mapping.clone();

        // TUN → UDP
        thread::spawn(move || {
            let mut buf = vec![0u8; 65536];
            loop {
                if cancel_rx.try_recv().is_ok() { break; }
                let n = match tun_clone.read(&mut buf) {
                    Ok(n) if n > 0 => n,
                    _ => continue,
                };
                if n >= 20 {
                    let ver = buf[0] >> 4;
                    if ver == 4 {
                        let dst = format!("{}.{}.{}.{}", buf[16], buf[17], buf[18], buf[19]);
                        let mapping = mapping_state.lock().unwrap().clone();
                        if let Some(real_ip) = mapping.get(&dst) {
                            let target = if real_ip.contains(':') {
                                format!("[{}]:{}", real_ip, actual_port)
                            } else {
                                format!("{}:{}", real_ip, actual_port)
                            };
                            let _ = udp_s.send_to(&buf[..n], &target);
                            println!("[SCVLAN-TUN] {} -> {} via {}", dst, real_ip, target);
                        }
                    }
                }
            }
            println!("[SCVLAN-TUN] TUN reader exit");
        });

        // UDP → TUN
        let udp_r = udp_socket;
        let mut tun_w = tun;
        udp_r.set_read_timeout(Some(Duration::from_millis(500))).ok();
        thread::spawn(move || {
            loop {
                if cancel_rx.try_recv().is_ok() { break; }
                let mut buf = vec![0u8; 65536];
                let n = match udp_r.recv_from(&mut buf) {
                    Ok((n, _)) if n > 0 => n,
                    _ => continue,
                };
                let _ = tun_w.write_all(&buf[..n]);
            }
            println!("[SCVLAN-TUN] UDP reader exit");
        });

        Ok(actual_port)
    }
}

impl Default for TunState {
    fn default() -> Self { Self::new() }
}

fn prefix_to_mask(prefix: u8) -> Ipv4Addr {
    let v = if prefix == 0 { 0u32 } else { (!0u32) << (32 - prefix) };
    Ipv4Addr::from(v)
}

fn compute_gateway(subnet_base: &str) -> String {
    let trimmed = subnet_base.trim_end_matches('.');
    let parts: Vec<&str> = trimmed.split('.').collect();
    if parts.len() == 4 {
        let last: u8 = parts[3].parse::<u32>().unwrap_or(0).saturating_add(1) as u8;
        return format!("{}.{}.{}.{}", parts[0], parts[1], parts[2], last);
    }
    trimmed.to_string()
}

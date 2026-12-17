use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, UdpSocket};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tun::Device;

#[derive(Debug, Clone, serde::Deserialize)]
pub struct TunConfig {
    pub my_virtual_ip: String,
    pub subnet_base: String,
    pub udp_listen_port: u16,
}

pub struct TunState {
    running: Mutex<bool>,
    mapping: Arc<Mutex<HashMap<String, String>>>,
    udp_port: Mutex<u16>,
    stop_flag: Arc<AtomicBool>,
}

impl TunState {
    pub fn new() -> Self {
        TunState {
            running: Mutex::new(false),
            mapping: Arc::new(Mutex::new(HashMap::new())),
            udp_port: Mutex::new(0),
            stop_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn update_mapping(&self, m: HashMap<String, String>) {
        *self.mapping.lock().unwrap() = m;
    }

    pub fn list_mappings(&self) -> HashMap<String, String> {
        self.mapping.lock().unwrap().clone()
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
        self.stop_flag.store(true, Ordering::SeqCst);
        *self.running.lock().unwrap() = false;
    }

    pub fn start(&self, cfg: TunConfig) -> Result<u16, String> {
        if self.is_running() {
            self.stop();
            thread::sleep(Duration::from_millis(200));
        }

        self.stop_flag.store(false, Ordering::SeqCst);

        let my_ip = Ipv4Addr::from_str(&cfg.my_virtual_ip)
            .map_err(|e| format!("虚拟 IP 解析失败 '{}': {}", cfg.my_virtual_ip, e))?;

        let prefix = if cfg.subnet_base.starts_with("10.") { 16 } else { 24 };
        let mask = prefix_to_mask(prefix);

        eprintln!("[SCVLAN-TUN] 尝试创建 Wintun: ip={} mask={}/{} (需要管理员权限 + wintun.dll)", my_ip, cfg.subnet_base, prefix);

        let tun = tun::create(
            tun::Configuration::default()
                .address(my_ip)
                .netmask(mask)
                .up(),
        ).map_err(|e| {
            let msg = e.to_string();
            eprintln!("[SCVLAN-TUN] 创建失败: {}", msg);
            if msg.to_lowercase().contains("wintun") || msg.to_lowercase().contains("dll") {
                return format!("创建 TUN 失败: {} (请把 wintun.dll 放到 scvlan.exe 同目录)", msg);
            }
            if msg.to_lowercase().contains("access") || msg.to_lowercase().contains("denied") {
                return format!("创建 TUN 失败: {} (请用管理员身份运行 scvlan.exe)", msg);
            }
            format!("创建 TUN 失败: {}", msg)
        })?;

        let tun_name = tun.name().map_err(|e| format!("get name: {}", e))?;
        eprintln!("[SCVLAN-TUN] ✅ 创建成功 name={} ip={} mask=/{}", tun_name, my_ip, prefix);

        let bind_addr = format!("[::]:{}", cfg.udp_listen_port);
        let udp_socket = Arc::new(
            UdpSocket::bind(&bind_addr)
                .map_err(|e| format!("UDP 监听失败 {}: {}", bind_addr, e))?,
        );
        let actual_port = udp_socket.local_addr().unwrap().port();
        *self.udp_port.lock().unwrap() = actual_port;
        println!("[SCVLAN-TUN] UDP 封装端口={}", actual_port);

        *self.running.lock().unwrap() = true;

        let tun_shared = Arc::new(Mutex::new(tun));
        let udp_s = udp_socket.clone();
        let mapping_state = self.mapping.clone();
        let stop = self.stop_flag.clone();

        // TUN → UDP
        let tun_r = tun_shared.clone();
        thread::spawn(move || {
            let mut buf = vec![0u8; 65536];
            while !stop.load(Ordering::SeqCst) {
                let mut tun_guard = tun_r.lock().unwrap();
                let n = match tun_guard.read(&mut buf) {
                    Ok(n) if n > 0 => n,
                    _ => continue,
                };
                drop(tun_guard);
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
        let stop2 = self.stop_flag.clone();
        let udp_r = udp_socket;
        let tun_w = tun_shared;
        udp_r.set_read_timeout(Some(Duration::from_millis(500))).ok();
        thread::spawn(move || {
            while !stop2.load(Ordering::SeqCst) {
                let mut buf = vec![0u8; 65536];
                let n = match udp_r.recv_from(&mut buf) {
                    Ok((n, _)) if n > 0 => n,
                    _ => continue,
                };
                let mut t = tun_w.lock().unwrap();
                let _ = t.write_all(&buf[..n]);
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

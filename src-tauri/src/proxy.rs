use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct ListenerConfig {
    pub local_port: u16,
    pub remote_port: u16,
    pub virtual_ip: String,
}

#[derive(Debug, Clone)]
pub struct ListenerInfo {
    pub local_port: u16,
    pub remote_port: u16,
    pub virtual_ip: String,
    pub running: bool,
}

struct ActiveListener {
    config: ListenerConfig,
    cancel: std::sync::mpsc::Sender<()>,
}

pub struct ProxyState {
    listeners: Mutex<HashMap<u16, ActiveListener>>,
    mapping: Mutex<HashMap<String, String>>,
}

impl ProxyState {
    pub fn new() -> Self {
        ProxyState {
            listeners: Mutex::new(HashMap::new()),
            mapping: Mutex::new(HashMap::new()),
        }
    }

    pub fn update_mapping(&self, mapping_json: &str) -> Result<(), String> {
        // {"10.1.1.3": "2408:xxxx::1234", ...}
        let parsed: HashMap<String, String> = serde_json::from_str(mapping_json)
            .map_err(|e| format!("解析映射失败: {}", e))?;
        let mut m = self.mapping.lock().unwrap();
        *m = parsed;
        Ok(())
    }

    pub fn list_mappings(&self) -> HashMap<String, String> {
        self.mapping.lock().unwrap().clone()
    }

    pub fn lookup(&self, virtual_ip: &str) -> Option<String> {
        self.mapping.lock().unwrap().get(virtual_ip).cloned()
    }

    pub fn start_listener(&self, cfg: ListenerConfig) -> Result<(), String> {
        let mut listeners = self.listeners.lock().unwrap();
        if listeners.contains_key(&cfg.local_port) {
            return Err(format!("端口 {} 已经在监听", cfg.local_port));
        }

        let listener = TcpListener::bind(("127.0.0.1", cfg.local_port))
            .map_err(|e| format!("监听 {} 失败: {}", cfg.local_port, e))?;

        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let state = Arc::new(self);
        let lcfg = cfg.clone();

        thread::spawn(move || {
            loop {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let st = state.clone();
                        let lc = lcfg.clone();
                        thread::spawn(move || {
                            if let Err(e) = st.handle_conn(stream, lc) {
                                eprintln!("[SCVLAN-PROXY] 连接错误: {}", e);
                            }
                        });
                    }
                    Err(_) => {
                        // accept 失败可能是端口刚被关, 试一下是否要退出
                        if rx.try_recv().is_ok() {
                            return;
                        }
                        thread::sleep(Duration::from_millis(100));
                    }
                }
                if rx.try_recv().is_ok() {
                    return;
                }
            }
        });

        listeners.insert(cfg.local_port, ActiveListener { config: cfg, cancel: tx });
        Ok(())
    }

    pub fn stop_listener(&self, port: u16) -> bool {
        let mut listeners = self.listeners.lock().unwrap();
        if let Some(l) = listeners.remove(&port) {
            let _ = l.cancel.send(());
            return true;
        }
        false
    }

    pub fn list_listeners(&self) -> Vec<ListenerInfo> {
        let listeners = self.listeners.lock().unwrap();
        listeners
            .values()
            .map(|l| ListenerInfo {
                local_port: l.config.local_port,
                remote_port: l.config.remote_port,
                virtual_ip: l.config.virtual_ip.clone(),
                running: true,
            })
            .collect()
    }

    pub fn stop_all(&self) {
        let ports: Vec<u16> = self.listeners.lock().unwrap().keys().copied().collect();
        for p in ports {
            self.stop_listener(p);
        }
    }

    fn handle_conn(&self, mut local: TcpStream, lc: ListenerConfig) -> Result<(), String> {
        local.set_read_timeout(Some(Duration::from_secs(30))).ok();

        let real_ip = self.lookup(&lc.virtual_ip)
            .ok_or_else(|| format!("找不到 {} 的真实IP", lc.virtual_ip))?;

        let addr = if real_ip.contains(':') {
            format!("[{}]:{}", real_ip, lc.remote_port)
        } else {
            format!("{}:{}", real_ip, lc.remote_port)
        };

        let mut remote = TcpStream::connect_timeout(
            &addr.parse().map_err(|e| format!("解析地址失败: {}", e))?,
            Duration::from_secs(5),
        ).map_err(|e| format!("拨号 {} 失败: {}", addr, e))?;

        remote.set_read_timeout(Some(Duration::from_secs(30))).ok();

        println!("[SCVLAN-PROXY] 隧道建立 {} <-> {}",
            local.peer_addr().unwrap_or_default(),
            remote.peer_addr().unwrap_or_default());

        let (mut r1, mut w1) = (remote.try_clone()?, local.try_clone()?);
        let (mut r2, mut w2) = (local, remote);

        let h1 = thread::spawn(move || {
            let mut buf = vec![0u8; 8192];
            loop {
                match r1.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if w1.write_all(&buf[..n]).is_err() { break; }
                    }
                    Err(_) => break,
                }
            }
            let _ = w1.flush();
        });

        let h2 = thread::spawn(move || {
            let mut buf = vec![0u8; 8192];
            loop {
                match r2.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if w2.write_all(&buf[..n]).is_err() { break; }
                    }
                    Err(_) => break,
                }
            }
            let _ = w2.flush();
        });

        let _ = h1.join();
        let _ = h2.join();
        println!("[SCVLAN-PROXY] 隧道关闭 {}", addr);
        Ok(())
    }
}

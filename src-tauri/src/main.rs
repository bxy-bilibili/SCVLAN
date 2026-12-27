#![windows_subsystem = "windows"]

mod proxy;
mod tun_proxy;

use proxy::{ListenerConfig, ListenerInfo, ProxyState};
use tun_proxy::{LinkStatus, NetProbe, PeerInfo, TunConfig, TunState};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    PortForward,
    Tun,
}

#[derive(Debug, serde::Serialize)]
pub struct ModeStatus {
    pub mode: Mode,
    pub running: bool,
    pub udp_port: u16,
    pub tun_name: Option<String>,
    pub has_ipv6: bool,
    pub ipv6: String,
    pub public_ip: String,
    pub public_port: u16,
}

struct AppState {
    port_proxy: Arc<ProxyState>,
    tun_proxy: Arc<TunState>,
    mode: std::sync::Mutex<Mode>,
}

#[tauri::command]
fn mode_get(state: tauri::State<'_, AppState>) -> ModeStatus {
    let mode = *state.mode.lock().unwrap();
    let (running, udp_port) = match mode {
        Mode::PortForward => (true, 0u16),
        Mode::Tun => (state.tun_proxy.is_running(), state.tun_proxy.udp_port()),
    };
    let (has_ipv6, ipv6, public_ip, public_port) = state.tun_proxy.net_info();
    ModeStatus {
        mode,
        running,
        udp_port,
        tun_name: state.tun_proxy.tun_name(),
        has_ipv6,
        ipv6,
        public_ip,
        public_port,
    }
}

#[tauri::command(rename_all = "snake_case")]
fn net_probe(server_addr: String) -> NetProbe {
    tun_proxy::net_probe(&server_addr)
}

#[tauri::command]
fn tun_links(state: tauri::State<'_, AppState>) -> Vec<LinkStatus> {
    state.tun_proxy.links_status()
}

#[tauri::command]
fn tun_relay_drain(state: tauri::State<'_, AppState>) -> Vec<String> {
    state
        .tun_proxy
        .relay_drain(64)
        .iter()
        .map(|p| tun_proxy::b64_encode(p))
        .collect()
}

#[tauri::command(rename_all = "snake_case")]
fn tun_relay_inject(
    state: tauri::State<'_, AppState>,
    packets: Vec<String>,
) -> Result<usize, String> {
    let mut raw = Vec::with_capacity(packets.len());
    for s in packets {
        if let Some(b) = tun_proxy::b64_decode(&s) {
            raw.push(b);
        }
    }
    state.tun_proxy.relay_inject(&raw)
}

#[tauri::command(rename_all = "snake_case")]
fn mode_set(
    state: tauri::State<'_, AppState>,
    mode: String,
    tun_cfg: Option<serde_json::Value>,
) -> Result<(), String> {
    let new_mode = match mode.as_str() {
        "port_forward" => Mode::PortForward,
        "tun" => Mode::Tun,
        _ => return Err("未知模式".into()),
    };

    state.port_proxy.stop_all();
    state.tun_proxy.stop();
    *state.mode.lock().unwrap() = new_mode;

    if new_mode == Mode::Tun {
        if let Some(cfg_val) = tun_cfg {
            let cfg: TunConfig = serde_json::from_value(cfg_val)
                .map_err(|e| format!("TUN 配置解析失败: {}", e))?;
            if !cfg.my_virtual_ip.is_empty() && cfg.my_virtual_ip != "0.0.0.0" {
                let port = state.tun_proxy.start(cfg)?;
                state.tun_proxy.set_udp_port(port);
            }
        }
    }
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
fn proxy_start(
    state: tauri::State<'_, AppState>,
    local_port: u16,
    remote_port: u16,
    virtual_ip: String,
) -> Result<(), String> {
    state.port_proxy.clone().start_listener(ListenerConfig {
        local_port, remote_port, virtual_ip,
    })
}
#[tauri::command(rename_all = "snake_case")]
fn proxy_stop(state: tauri::State<'_, AppState>, local_port: u16) -> bool {
    state.port_proxy.stop_listener(local_port)
}
#[tauri::command]
fn proxy_stop_all(state: tauri::State<'_, AppState>) {
    state.port_proxy.stop_all();
}
#[tauri::command]
fn proxy_list(state: tauri::State<'_, AppState>) -> Vec<ListenerInfo> {
    state.port_proxy.list_listeners()
}

#[tauri::command(rename_all = "snake_case")]
fn proxy_sync(state: tauri::State<'_, AppState>, mapping_json: String) -> Result<(), String> {
    state
        .port_proxy
        .update_mapping(&mapping_json)
        .map_err(|e| format!("解析映射失败: {}", e))
}

#[tauri::command(rename_all = "snake_case")]
fn tun_sync(state: tauri::State<'_, AppState>, mapping_json: String) -> Result<(), String> {
    let m: std::collections::HashMap<String, PeerInfo> =
        serde_json::from_str(&mapping_json).map_err(|e| format!("解析映射失败: {}", e))?;
    state.tun_proxy.update_mapping(m);
    Ok(())
}

#[tauri::command]
fn proxy_mappings(state: tauri::State<'_, AppState>) -> std::collections::HashMap<String, PeerInfo> {
    state.tun_proxy.list_mappings()
}

//Tauri入口qwq
fn main() {
    let port = Arc::new(ProxyState::new());
    let tun = Arc::new(TunState::new());
    let app_state = AppState {
        port_proxy: port,
        tun_proxy: tun,
        mode: std::sync::Mutex::new(Mode::PortForward),
    };

    tauri::Builder::default()
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            mode_get,
            mode_set,
            proxy_start,
            proxy_stop,
            proxy_stop_all,
            proxy_list,
            proxy_sync,
            tun_sync,
            proxy_mappings,
            net_probe,
            tun_links,
            tun_relay_drain,
            tun_relay_inject,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                use tauri::Manager;
                if let Some(s) = window.app_handle().try_state::<AppState>() {
                    s.port_proxy.stop_all();
                    s.tun_proxy.stop();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("tauri run fail");
}

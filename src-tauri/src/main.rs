#![cfg_attr(windows, windows_subsystem = "windows")]

mod tun_proxy;

use std::sync::Arc;
use tun_proxy::{LinkStatus, NetProbe, PeerInfo, PlatformInfo, TunConfig, TunState};

#[derive(Debug, serde::Serialize)]
pub struct TunStatus {
    pub running: bool,
    pub udp_port: u16,
    pub tun_name: Option<String>,
    pub has_ipv6: bool,
    pub ipv6: String,
    pub public_ip: String,
    pub public_port: u16,
}

struct AppState {
    tun_proxy: Arc<TunState>,
}

#[tauri::command]
fn tun_status(state: tauri::State<'_, AppState>) -> TunStatus {
    let (has_ipv6, ipv6, public_ip, public_port) = state.tun_proxy.net_info();
    TunStatus {
        running: state.tun_proxy.is_running(),
        udp_port: state.tun_proxy.udp_port(),
        tun_name: state.tun_proxy.tun_name(),
        has_ipv6,
        ipv6,
        public_ip,
        public_port,
    }
}

#[tauri::command]
fn platform_info() -> PlatformInfo {
    tun_proxy::platform_info()
}

#[tauri::command]
fn ensure_tun_component() -> Result<String, String> {
    tun_proxy::ensure_tun_component()
}

#[tauri::command(rename_all = "snake_case")]
fn open_external(url: String) -> Result<(), String> {
    if !(url == "https://bxystudio.cn" || url.starts_with("https://bxystudio.cn/")) {
        return Err("不允许的链接".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &url])
            .creation_flags(0x08000000)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(&url)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&url)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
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
fn tun_start(
    state: tauri::State<'_, AppState>,
    tun_cfg: serde_json::Value,
) -> Result<(), String> {
    let cfg: TunConfig = serde_json::from_value(tun_cfg)
        .map_err(|e| format!("TUN 配置解析失败: {}", e))?;
    if !cfg.my_virtual_ip.is_empty() && cfg.my_virtual_ip != "0.0.0.0" {
        let port = state.tun_proxy.start(cfg)?;
        state.tun_proxy.set_udp_port(port);
    }
    Ok(())
}

#[tauri::command]
fn tun_stop(state: tauri::State<'_, AppState>) {
    state.tun_proxy.stop();
}

#[tauri::command(rename_all = "snake_case")]
fn tun_sync(state: tauri::State<'_, AppState>, mapping_json: String) -> Result<(), String> {
    let m: std::collections::HashMap<String, PeerInfo> =
        serde_json::from_str(&mapping_json).map_err(|e| format!("解析映射失败: {}", e))?;
    state.tun_proxy.update_mapping(m);
    Ok(())
}

//Tauri入口qwq
fn main() {
    let app_state = AppState {
        tun_proxy: Arc::new(TunState::new()),
    };

    tauri::Builder::default()
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            tun_status,
            tun_start,
            tun_stop,
            platform_info,
            ensure_tun_component,
            open_external,
            tun_sync,
            net_probe,
            tun_links,
            tun_relay_drain,
            tun_relay_inject,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                use tauri::Manager;
                if let Some(s) = window.app_handle().try_state::<AppState>() {
                    s.tun_proxy.stop();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("tauri run fail");
}

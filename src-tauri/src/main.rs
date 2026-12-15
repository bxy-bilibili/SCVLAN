mod proxy;
mod tun_proxy;

use proxy::{ListenerConfig, ListenerInfo, ProxyState};
use tun_proxy::{TunConfig, TunState};
use std::sync::Arc;
use tauri::Manager;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    PortForward,
    Tun,
}

#[derive(Debug, serde::Serialize)]
pub struct ModeStatus {
    mode: Mode,
    running: bool,
    udp_port: u16,
    tun_name: Option<String>,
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
    ModeStatus { mode, running, udp_port, tun_name: None }
}

#[tauri::command]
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

    // 先停当前
    state.port_proxy.stop_all();
    state.tun_proxy.stop();

    *state.mode.lock().unwrap() = new_mode;

    match new_mode {
        Mode::Tun => {
            // 前端需传 tun_cfg: { my_virtual_ip, subnet_base, udp_listen_port }
            let cfg: TunConfig = serde_json::from_value(
                tun_cfg.ok_or_else(|| "tun 模式需要配置 (my_virtual_ip / subnet_base / udp_listen_port)".to_string())?,
            ).map_err(|e| format!("TUN 配置解析失败: {}", e))?;
            let port = state.tun_proxy.start(cfg)?;
            state.tun_proxy.set_udp_port(port);
        }
        Mode::PortForward => {} // 端口监听 start 由前端后续调 proxy_start
    }
    Ok(())
}

// ---- 端口代理 commands ----
#[tauri::command]
fn proxy_start(
    state: tauri::State<'_, AppState>,
    local_port: u16,
    remote_port: u16,
    virtual_ip: String,
) -> Result<(), String> {
    state.port_proxy.start_listener(ListenerConfig {
        local_port, remote_port, virtual_ip,
    })
}
#[tauri::command]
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

// ---- 共享 commands ----
#[tauri::command]
fn proxy_sync(state: tauri::State<'_, AppState>, mapping_json: String) -> Result<(), String> {
    let m: std::collections::HashMap<String, String> =
        serde_json::from_str(&mapping_json).map_err(|e| format!("解析失败: {}", e))?;
    state.port_proxy.update_mapping(&mapping_json).ok();
    state.tun_proxy.update_mapping(m);
    Ok(())
}
#[tauri::command]
fn proxy_mappings(state: tauri::State<'_, AppState>) -> std::collections::HashMap<String, String> {
    state.tun_proxy.list_mappings()
}

// ---- 转发给 JS ----
impl Mode {
    pub fn as_str(&self) -> &'static str {
        match self { Mode::PortForward => "port_forward", Mode::Tun => "tun" }
    }
}

//Tauri入口qwq
fn main() {
    let port = Arc::new(ProxyState::new());
    let tun  = Arc::new(TunState::new());

    tauri::Builder::default()
        .manage(AppState {
            port_proxy: port,
            tun_proxy:  tun,
            mode:       std::sync::Mutex::new(Mode::PortForward),
        })
        .invoke_handler(tauri::generate_handler![
            mode_get,
            mode_set,
            proxy_start,
            proxy_stop,
            proxy_stop_all,
            proxy_list,
            proxy_sync,
            proxy_mappings,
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

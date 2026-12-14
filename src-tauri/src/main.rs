// Tauri 2 入口：纯桌面壳
// 前端 JS 直接 fetch http://localhost:2026 调用 Go 信令服务
//
// 生产构建（release 在 Windows）：使用 windows_subsystem = "windows" 隐藏控制台窗口
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

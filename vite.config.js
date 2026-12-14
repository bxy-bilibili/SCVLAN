// Vite 配置：开发时由 Tauri CLI 启动 vite dev server 并注入 window.__TAURI__
// 构建时输出到 dist/，供 src-tauri/tauri.conf.json 的 frontendDist 引用
import { defineConfig } from 'vite';

export default defineConfig({
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: 'localhost',
  },
  build: {
    target: ['es2021', 'chrome120', 'safari14', 'firefox140'],
    outDir: 'dist',
    emptyOutDir: true,
  },
});

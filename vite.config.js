//vite配置qwq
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

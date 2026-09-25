import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    // dev proxy 两条（plan 契约矩阵）：浏览器同源零 CORS；/api 覆盖 WS 升级（/api/v1/ws）
    proxy: {
      "/api": { target: "http://127.0.0.1:8091", changeOrigin: true, ws: true },
      "/__mock": { target: "http://127.0.0.1:8091", changeOrigin: true },
    },
  },
});

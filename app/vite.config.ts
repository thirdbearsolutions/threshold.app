import { defineConfig } from "vite";

const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  clearScreen: false,
  server: {
    port: 1500,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1501 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
    // The changelog, shown in What's new, is at the top of the repo.
    fs: { allow: [".."] },
  },
  envPrefix: ["VITE_", "TAURI_ENV_*"],
  build: {
    target: process.env.TAURI_ENV_PLATFORM === "windows" ? "chrome105" : "safari13",
    minify: !process.env.TAURI_ENV_DEBUG ? "esbuild" : false,
    sourcemap: !!process.env.TAURI_ENV_DEBUG,
  },
});

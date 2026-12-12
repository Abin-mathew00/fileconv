import { defineConfig } from "vite";

export default defineConfig({
  // Keep Rust compiler errors visible when running `tauri dev`.
  clearScreen: false,
  // Must match devUrl in src-tauri/tauri.conf.json.
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
});

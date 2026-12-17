import { defineConfig } from "vite";

// Harmonia desktop UI. The Tauri host loads the dev server at 127.0.0.1:1420
// and embeds the production bundle from ../dist.
export default defineConfig({
  clearScreen: false,
  server: {
    host: "127.0.0.1",
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
  build: {
    target: "chrome105",
    sourcemap: false,
    cssCodeSplit: false,
    chunkSizeWarningLimit: 900,
  },
});

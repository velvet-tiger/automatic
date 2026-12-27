/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { thirdPartyLicences } from "./scripts/frontend-licenses.ts";

const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig(async () => ({
  plugins: [react(), tailwindcss(), thirdPartyLicences()],

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1421,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1422,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri` and the per-agent sync
      //    output directories that Automatic writes to when syncing projects.
      //    Without this, editing a rule (or any library asset) while running
      //    `make dev` against the automatic-app project would trigger Vite
      //    HMR and reload the frontend, losing all in-memory state.
      ignored: [
        "**/src-tauri/**",
        "**/.automatic/**",
        "**/.agents/**",
        "**/.claude/**",
        "**/.cline/**",
        "**/.clinerules/**",
        "**/.codex/**",
        "**/.cursor/**",
        "**/.cursorrules/**",
        "**/.factory/**",
        "**/.gemini/**",
        "**/.goosehints/**",
        "**/.junie/**",
        "**/.kilocode/**",
        "**/.kiro/**",
        "**/.antigravity/**",
        "**/.opencode/**",
        "**/.pi/**",
        "**/.warp/**",
        "**/.zcode/**",
        "**/.zed/**",
        "**/AGENTS.md",
        "**/CLAUDE.md",
        "**/CODEX.md",
      ],
    },
  },
  build: {
    // Automatic is one bundle that the Tauri shell loads from disk, so its
    // size costs no network round trip. Splitting it would change how screens
    // load. The limit sits above the current main chunk (about 3.6 MB), so the
    // warning returns only if the bundle grows well past that.
    chunkSizeWarningLimit: 4000,
  },
  test: {
    environment: "happy-dom",
    globals: true,
    setupFiles: ["./src/test/setup.ts"],
    css: false,
    include: ["src/**/*.{test,spec}.{ts,tsx}", "scripts/**/*.test.ts"],
    // Node 25 defines a global localStorage with no methods unless given
    // --localstorage-file. Vitest keeps Node's global, which hides happy-dom's.
    execArgv: ["--no-webstorage"],
  },
}));

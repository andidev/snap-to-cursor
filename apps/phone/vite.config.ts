/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: { port: 1421, strictPort: true, proxy: { "/api": "http://127.0.0.1:47800" } },
  test: {
    environment: "jsdom",
    // Node 25+ has its own global localStorage, which hides jsdom's in the tests.
    execArgv: ["--no-experimental-webstorage"],
  },
});

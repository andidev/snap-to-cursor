/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: { port: 1420, strictPort: true },
  test: {
    environment: "jsdom",
    // Node 25+ has its own global localStorage, which hides jsdom's in the tests.
    execArgv: ["--no-experimental-webstorage"],
  },
});

import tailwindcss from "@tailwindcss/vite";
import { tanstackStart } from "@tanstack/react-start/plugin/vite";
import react from "@vitejs/plugin-react";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";

// In dev, the WebSocket goes to whatever serves zerod's side: the mock (bun mock) or a zero-beta (ZERO_URL).
const target = process.env.ZERO_URL ?? "http://127.0.0.1:5198";

export default defineConfig({
  server: { port: 5199, strictPort: true, proxy: { "/ws": { target, ws: true }, "/pair": { target } } },
  resolve: { alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) } },
  plugins: [tailwindcss(), tanstackStart({ spa: { enabled: true, prerender: { outputPath: "/index.html" } } }), react()],
});

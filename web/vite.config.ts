import tailwindcss from "@tailwindcss/vite";
import { tanstackStart } from "@tanstack/react-start/plugin/vite";
import react from "@vitejs/plugin-react";
import { existsSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { defineConfig, type Plugin } from "vite";

// In dev, the WebSocket goes to whatever serves zerod's side: the mock (bun mock) or a zero-beta (ZERO_URL).
// MOCK_PORT and WEB_PORT move both, so two tasks' checks can run side by side.
const target = process.env.ZERO_URL ?? `http://127.0.0.1:${process.env.MOCK_PORT ?? 5198}`;

// `virtual:nucleo/<name>-<fill>`: one of Nucleo's icons as SVG, from the private zero-private repo beside this one, as
// the apps take theirs (null in a build without it, which draws Lucide's). Its stroke width set, as an attribute can't
// read the var() it carries.
const icons = process.env.ZERO_PRIVATE ?? fileURLToPath(new URL("../../zero-private/icons/macos", import.meta.url));
const nucleo: Plugin = {
  name: "nucleo",
  resolveId: (id) => (id.startsWith("virtual:nucleo/") ? `\0${id}` : undefined),
  load(id) {
    if (!id.startsWith("\0virtual:nucleo/")) return;
    const file = `${icons}/${id.slice("\0virtual:nucleo/".length)}.svg`;
    const svg = existsSync(file) ? readFileSync(file, "utf8").replaceAll("var(--nucleo-stroke-width, 1.5)", "1.5") : null;
    return `export default ${JSON.stringify(svg)};`;
  },
};

export default defineConfig({
  server: {
    port: Number(process.env.WEB_PORT ?? 5199),
    strictPort: true,
    // /op for the checks only: the mock's own ops (a join, under zero.checks.join), never in a build.
    proxy: { "/ws": { target, ws: true }, "/pair": { target }, ...(process.env.ZERO_CHECKS && { "/op": { target } }) },
    // For the checks (playwright.config.ts): the code as it was when they started. Other tasks edit this tree too, and
    // a reload mid-check from their saves reads as the check failing.
    ...(process.env.ZERO_CHECKS && { watch: null, hmr: false }),
  },
  // Found late (it's lazy), it would be bundled with a React of its own in dev: two Reacts break hooks.
  optimizeDeps: { include: ["@pierre/diffs/react"] },
  resolve: {
    alias: {
      "@": fileURLToPath(new URL("./src", import.meta.url)),
      // The diffs' languages: a subset of Shiki's 240 (src/files/shiki-langs.ts), else the build carries them all.
      "shiki/langs": fileURLToPath(new URL("./src/files/shiki-langs.ts", import.meta.url)),
    },
  },
  plugins: [nucleo, tailwindcss(), tanstackStart({ spa: { enabled: true, prerender: { outputPath: "/index.html" } } }), react()],
});

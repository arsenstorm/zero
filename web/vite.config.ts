import { existsSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import tailwindcss from "@tailwindcss/vite";
import { tanstackStart } from "@tanstack/react-start/plugin/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";
import { devHost, fromPage } from "./src/lib/door";

// In dev, the WebSocket goes to whatever serves zerod's side: the mock (bun mock) or a zerod (ZERO_URL).
// MOCK_PORT and WEB_PORT move both, so two tasks' checks can run side by side.
const target =
  process.env.ZERO_URL ?? `http://127.0.0.1:${process.env.MOCK_PORT ?? 5198}`;
const port = Number(process.env.WEB_PORT ?? 5199);
// A zerod (`make web-live`) takes only its own name and origin: the proxy presents them, behind `door`, and the dev
// page signs that origin (lib/zero.ts sign).
const daemon = process.env.ZERO_URL
  ? `http://${devHost(Number(new URL(process.env.ZERO_URL).port))}`
  : null;
const asDaemon = daemon
  ? { changeOrigin: true, headers: { origin: daemon } }
  : {};

// Before the proxy: a socket or a pairing from any page but the dev page's own is refused here, so no other page gets
// zerod's origin. The socket's path is changed as well, so neither the proxy nor Vite's own socket takes it.
const door: Plugin = {
  name: "zero-door",
  configureServer(server) {
    server.httpServer?.prependListener("upgrade", (req, socket) => {
      if (!req.url?.startsWith("/ws") || fromPage(req.headers, port)) {
        return;
      }
      req.url = "/refused";
      socket.end("HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n");
    });
    server.middlewares.use((req, res, next) => {
      if (
        req.method !== "POST" ||
        !req.url?.startsWith("/pair") ||
        fromPage(req.headers, port)
      ) {
        return next();
      }
      res.statusCode = 403;
      res.end("Not this page's origin");
    });
  },
};

// `virtual:nucleo/<name>-<fill>`: one of Nucleo's icons, from the private zero-private repo beside this one, as the apps
// take theirs (null in a build without it, which draws Lucide's). Its stroke width set, as an attribute can't read the
// var() it carries. As the elements React draws (ui/icon.tsx): [tag, its attributes by React's names, ...children].
const icons =
  process.env.ZERO_PRIVATE ??
  fileURLToPath(new URL("../../zero-private/icons/macos", import.meta.url));
// /version.json beside the build: the entry script's file name, which changes with any of the page's code. The page
// compares it with the entry script it loaded, and offers the update when they differ (src/lib/version.ts).
const version: Plugin = {
  name: "zero-version",
  generateBundle(_options, bundle) {
    if (this.environment?.name !== "client") {
      return;
    }
    const entry = Object.values(bundle).find(
      (file) => file.type === "chunk" && file.isEntry
    );
    if (entry) {
      this.emitFile({
        type: "asset",
        fileName: "version.json",
        source: JSON.stringify({ build: entry.fileName.split("/").pop() }),
      });
    }
  },
};

// The page has no server functions (it's a static page; zerod's socket carries everything), but Start's client takes
// their fetcher in whatever the page does: 6 KB gzip of the first load. Stood in for by one that refuses.
const noServerFns: Plugin = {
  name: "zero-no-server-fns",
  load(id) {
    if (
      this.environment?.name === "client" &&
      id.endsWith("/start-client-core/dist/esm/client-rpc/serverFnFetcher.js")
    ) {
      return `export function serverFnFetcher() { throw new Error("This page has no server functions"); }
export function trackPostProcessPromise() {}`;
    }
  },
};

type Shape = [string, Record<string, string>, ...Shape[]];
const TAG = /<(?<close>\/?)(?<tag>[a-zA-Z]+)(?<attrs>[^>]*?)(?<alone>\/?)>/gu;
const ATTR = /(?<name>[\w:-]+)="(?<value>[^"]*)"/gu;
const CASED = /[-:](?<letter>\w)/gu;
const reactName = (name: string) => {
  if (name === "class") {
    return "className";
  }
  return name.startsWith("data-") || name.startsWith("aria-")
    ? name
    : name.replace(CASED, (_, letter: string) => letter.toUpperCase());
};
export function shapeOf(svg: string): Shape | null {
  const top: Shape[] = [];
  const open: Shape[] = [];
  for (const { groups } of svg.matchAll(TAG)) {
    if (!groups) {
      continue;
    }
    if (groups.close) {
      open.pop();
      continue;
    }
    const attrs = [...groups.attrs.matchAll(ATTR)].map(
      ([, name, value]) => [reactName(name), value] as const
    );
    const shape: Shape = [groups.tag, Object.fromEntries(attrs)];
    (open.at(-1) ?? top).push(shape);
    if (!groups.alone) {
      open.push(shape);
    }
  }
  return top[0] ?? null;
}

const nucleo: Plugin = {
  name: "nucleo",
  resolveId: (id) => (id.startsWith("virtual:nucleo/") ? `\0${id}` : undefined),
  load(id) {
    if (!id.startsWith("\0virtual:nucleo/")) {
      return;
    }
    const file = `${icons}/${id.slice("\0virtual:nucleo/".length)}.svg`;
    const svg = existsSync(file)
      ? shapeOf(
          readFileSync(file, "utf8").replaceAll(
            "var(--nucleo-stroke-width, 1.5)",
            "1.5"
          )
        )
      : null;
    return `export default ${JSON.stringify(svg)};`;
  },
};

// `virtual:lucide`: Lucide's icons for ui/icon.tsx, which names one beside every Nucleo icon. Only those drawn are in
// the build: an icon with no Nucleo file here. The others are one empty component (29 KB less, with zero-private).
const lucide: Plugin = {
  name: "lucide",
  resolveId: (id) => (id === "virtual:lucide" ? "\0virtual:lucide" : undefined),
  load(id) {
    if (id !== "\0virtual:lucide") {
      return;
    }
    // Both tables: the first screen's (icon.tsx) and the rest (icons-later.ts).
    const table = ["icon.tsx", "icons-later.ts"]
      .map((file) =>
        readFileSync(
          fileURLToPath(
            new URL(`./src/components/ui/${file}`, import.meta.url)
          ),
          "utf8"
        )
      )
      .join("\n");
    const has = new Map(
      [
        ...table.matchAll(
          /^import (?<name>\w+) from "virtual:nucleo\/(?<file>[\w-]+)";$/gmu
        ),
      ].map(([, name, file]) => [name, existsSync(`${icons}/${file}.svg`)])
    );
    const names = [
      ...new Set(
        [
          ...table.matchAll(
            /^import \{(?<names>[^}]+)\} from "virtual:lucide";$/gmu
          ),
        ].flatMap((m) =>
          m[1]
            .split(",")
            .map((name) => name.trim())
            .filter(Boolean)
        )
      ),
    ];
    const rows = [
      ...table.matchAll(
        /\[\s*(?<name>\w+),\s*(?<outline>\w+|null),\s*(?<glyph>\w+|null),?\s*\]/gu
      ),
    ];
    const drawn = new Set(
      rows
        .filter(([, , outline, glyph]) => !(has.get(outline) || has.get(glyph)))
        .map(([, name]) => name)
    );
    // A name the table's rows don't account for stays real: an icon missing is worse than 300 bytes.
    const real = names.filter(
      (name) => drawn.has(name) || !rows.some(([, row]) => row === name)
    );
    const none = names.filter((name) => !real.includes(name));
    return `export { ${real.join(", ")} } from "lucide-react";\nconst none = () => null;\nexport { ${none.map((name) => `none as ${name}`).join(", ")} };`;
  },
};

export default defineConfig(({ command }) => ({
  // The dev page's origin, for the dev server alone: a build never holds it (package.json's build checks).
  define:
    command === "serve" && daemon
      ? { "import.meta.env.VITE_ZERO_ORIGIN": JSON.stringify(daemon) }
      : {},
  server: {
    port,
    strictPort: true,
    // This machine only: under web-live the port is a door to zerod.
    host: "127.0.0.1",
    // /op for the checks only: the mock's own ops (a join, under zero.checks.join), never in a build. /api/auth: the
    // mock's account server (its `mockAccount` op turns it on), never zerod's. /version.json: the mock's (`mockVersion`).
    proxy: {
      "/ws": { target, ws: true, ...asDaemon },
      "/pair": { target, ...asDaemon },
      ...(process.env.ZERO_CHECKS && { "/op": { target } }),
      ...(!daemon && { "/api/auth": { target }, "/version.json": { target } }),
    },
    // For the checks (playwright.config.ts): the code as it was when they started. Other tasks edit this tree too, and
    // a reload mid-check from their saves reads as the check failing.
    ...(process.env.ZERO_CHECKS && { watch: null, hmr: false }),
  },
  // Each checkout's own: a worktree's node_modules is the main checkout's (dev.sh), and one cache shared would make
  // one dev server re-optimize under another.
  cacheDir: ".vite",
  // Found late (it's lazy), it would be bundled with a React of its own in dev: two Reacts break hooks.
  optimizeDeps: { include: ["@pierre/diffs/react"] },
  resolve: {
    alias: {
      "@": fileURLToPath(new URL("./src", import.meta.url)),
      // The diffs' languages: a subset of Shiki's 240 (src/files/shiki-langs.ts), else the build carries them all.
      "shiki/langs": fileURLToPath(
        new URL("./src/files/shiki-langs.ts", import.meta.url)
      ),
    },
  },
  plugins: [
    ...(daemon ? [door] : []),
    version,
    noServerFns,
    nucleo,
    lucide,
    tailwindcss(),
    tanstackStart({
      spa: { enabled: true, prerender: { outputPath: "/index.html" } },
    }),
    react(),
  ],
}));

// The UI's build made servable under the console's CSP (no inline script): each inline <script> in an HTML file of the
// build becomes a file of its own, loaded from where it stood (classic and in order, so `document.currentScript`
// still works), and _headers is copied in. Fails if another origin is named.
//   node apps/console/static.mjs [dist]   (default web/dist)
import { createHash } from "node:crypto";
import { copyFileSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const dist = process.argv[2] ?? join(here, "../../web/dist");
const inline = /<script((?:(?!\bsrc=)[^>])*)>([\s\S]*?)<\/script>/g;

for (const name of readdirSync(dist).filter((n) => n.endsWith(".html"))) {
  const file = join(dist, name);
  const html = readFileSync(file, "utf8").replace(inline, (_, attributes, code) => {
    if (!code.trim()) return "";
    const script = `assets/inline-${createHash("sha256").update(code).digest("hex").slice(0, 12)}.js`;
    writeFileSync(join(dist, script), code);
    return `<script${attributes} src="/${script}"></script>`;
  });
  const origins = html.match(/\bhttps?:\/\/[^"' )>]+/g)?.filter((url) => !url.startsWith("http://www.w3.org/"));
  if (origins?.length) throw new Error(`${name}: another origin: ${origins.join(", ")}`);
  writeFileSync(file, html);
}
copyFileSync(join(here, "_headers"), join(dist, "_headers"));

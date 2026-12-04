// The UI's build made servable under the console's CSP (no inline script): each inline <script> in an HTML file of the
// build becomes a file of its own, loaded from where it stood (classic and in order, so `document.currentScript`
// still works), and _headers is copied in. Fails if another origin is named. Says how many of Nucleo's
// icons the build holds (their path data, compared with zero-private's icons when that repo is beside this one).
//   node apps/console/static.mjs [dist]   (default apps/console/dist)
import { createHash } from "node:crypto";
import {
  copyFileSync,
  existsSync,
  readdirSync,
  readFileSync,
  writeFileSync,
} from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const dist = process.argv[2] ?? join(here, "dist");
const inline = /<script((?:(?!\bsrc=)[^>])*)>([\s\S]*?)<\/script>/g;

for (const name of readdirSync(dist).filter((n) => n.endsWith(".html"))) {
  const file = join(dist, name);
  const html = readFileSync(file, "utf8").replace(
    inline,
    (_, attributes, code) => {
      if (!code.trim()) return "";
      const script = `assets/inline-${createHash("sha256").update(code).digest("hex").slice(0, 12)}.js`;
      writeFileSync(join(dist, script), code);
      return `<script${attributes} src="/${script}"></script>`;
    }
  );
  const origins = html
    .match(/\bhttps?:\/\/[^"' )>]+/g)
    ?.filter((url) => !url.startsWith("http://www.w3.org/"));
  if (origins?.length)
    throw new Error(`${name}: another origin: ${origins.join(", ")}`);
  writeFileSync(file, html);
}
copyFileSync(join(here, "_headers"), join(dist, "_headers"));

// The hosted console draws Nucleo's icons (the user, 2026-12-01: the licence covers it); a build without zero-private
// draws Lucide's. They come from zero-private at build time and are never committed here.
const icons = join(here, "../../../zero-private/icons");
const paths = new Set();
for (const set of existsSync(icons) ? readdirSync(icons) : []) {
  for (const name of readdirSync(join(icons, set)).filter((n) =>
    n.endsWith(".svg")
  )) {
    for (const [, d] of readFileSync(join(icons, set, name), "utf8").matchAll(
      /\bd="([^"]{24,})"/g
    ))
      paths.add(d);
  }
}
const bundle = readdirSync(join(dist, "assets"))
  .filter((n) => /\.(js|css|html)$/.test(n))
  .map((n) => readFileSync(join(dist, "assets", n), "utf8"))
  .join("\n");
const found = [...paths].filter((d) => bundle.includes(d));
console.log(
  paths.size
    ? `${found.length} of Nucleo's ${paths.size} icon paths are in the build.`
    : "No zero-private here: Lucide's icons are drawn."
);

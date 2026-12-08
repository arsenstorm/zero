import { expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

// A colour class whose token doesn't exist draws nothing (bg-card did: a see-through Reply chip over the words).
const CLASS =
  /(?<![\w-])(?:bg|text|border|ring|fill|stroke|from|to|via|outline|decoration|divide|accent|caret|placeholder)-(?<name>[a-z][a-z-]*[a-z])(?=[\s"'`/!:)\]]|$)/gu;
const DEFINED = /--color-(?<name>[a-z-]+):/gu;
const SHADE = /-\d+$/u;
const SOURCE = /\.tsx?$/u;
// Words after a colour prefix that aren't colours: utilities (bg-linear-to-b, text-xs, border-dashed), icon names
// (text-bold) and stroke settings (stroke-linecap).
const NOT_COLOURS =
  /^(?:transparent|current|inherit|white|black|none|linear-|radial-|conic-|clip-|origin-|blend-|repeat|no-repeat|cover|contain|center|fixed|local|scroll|auto|top|bottom|left|right)/u;
const NOT_NAMES =
  /^(?:xs|sm|base|lg|\d?xl|left|right|center|justify|start|end|wrap|nowrap|balance|pretty|ellipsis|clip|x|y|t|b|l|r|s|e|solid|dashed|dotted|double|hidden|inset|offset|bold|italic|strikethrough|indent|decoration-style|linecap|linejoin|only|outline|radius)(?:-outline)?$/u;

function files(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      return files(path);
    }
    return SOURCE.test(entry.name) && !entry.name.endsWith(".test.ts")
      ? [path]
      : [];
  });
}

test("every colour class names a colour the theme defines", () => {
  const src = join(import.meta.dir, "..");
  const css = readFileSync(join(src, "styles.css"), "utf8");
  const defined = new Set(
    [...css.matchAll(DEFINED)].map((m) => m.groups?.name ?? "")
  );
  const missing = new Set<string>();
  for (const file of files(src)) {
    for (const match of readFileSync(file, "utf8").matchAll(CLASS)) {
      const name = match.groups?.name ?? "";
      const known =
        defined.has(name) ||
        defined.has(name.replace(SHADE, "")) ||
        NOT_COLOURS.test(name) ||
        NOT_NAMES.test(name);
      if (!known) {
        missing.add(name);
      }
    }
  }
  expect([...missing].sort()).toEqual([]);
});

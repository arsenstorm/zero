import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import * as Bun from "bun";
import { SKULLET_CSS } from "skullet/internal";

// Skullet's React part adds its sheet inline (React 19's <style precedence>); the console's CSP allows that one sheet
// by its hash. A Skullet that changes its sheet needs the new hash in apps/console/_headers.
test("the console's CSP allows Skullet's sheet", () => {
  const hash = new Bun.CryptoHasher("sha256")
    .update(SKULLET_CSS)
    .digest("base64");
  expect(
    readFileSync(
      new URL("../../apps/console/_headers", import.meta.url),
      "utf8"
    )
  ).toContain(`'sha256-${hash}'`);
});

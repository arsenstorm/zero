import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";

// Lucide's is the fallback of a build without zero-private: every icon Zero draws has one of Nucleo's.
test("every icon has a Nucleo icon", () => {
  const table = readFileSync(new URL("./icon.tsx", import.meta.url), "utf8");
  expect(table.match(/^\s+"?[\w-]+"?: \[\w+, null, null\],$/gmu) ?? []).toEqual(
    []
  );
});

// The first load's size: the JS and CSS dist/index.html names, gzip -9, in KiB, built with zero-private's icons (as
// deployed; skipped without them, so set ZERO_PRIVATE outside the main checkout). Over BUDGET fails. Run: bun run checks
import { expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { gzipSync } from "node:zlib";
import { file as bunFile, spawnSync } from "bun";

const BUDGET = 345;
// bun test sets NODE_ENV=test, which would build React for development.
const web = `${import.meta.dir}/..`;
const icons =
  process.env.ZERO_PRIVATE ?? `${web}/../../zero-private/icons/macos`;

test.skipIf(!existsSync(icons))(
  `the first load is at most ${BUDGET} KiB gzip`,
  async () => {
    const built = spawnSync(["bun", "run", "build"], {
      cwd: web,
      env: { ...process.env, NODE_ENV: "production", ZERO_PRIVATE: icons },
      stderr: "pipe",
    });
    expect(built.exitCode, built.stderr.toString()).toBe(0);
    const html = await bunFile(`${web}/dist/index.html`).text();
    const files = [
      ...new Set(
        [
          ...html.matchAll(/(?:src|href)="(?<asset>\/[^"]+\.(?:js|css))"/gu),
        ].map((m) => m[1])
      ),
    ];
    const sizes = await Promise.all(
      files.map(
        async (file) =>
          gzipSync(await bunFile(`${web}/dist${file}`).bytes(), { level: 9 })
            .length
      )
    );
    const bytes = sizes.reduce((sum, n) => sum + n, 0);
    const kib = bytes / 1024;
    console.log(
      `first load: ${kib.toFixed(1)} KiB gzip, ${files.length} files`
    );
    expect(kib).toBeLessThanOrEqual(BUDGET);
  },
  120_000
);

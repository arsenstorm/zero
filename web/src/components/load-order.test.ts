import { expect, test } from "bun:test";
import { spawnSync } from "bun";

// The page's modules load in any order without reading an import before it is set: each order in a bun of its own
// (load-order.tsx), as a module registry is shared within one. The root route first is the page's own order;
// 4fcd107a's Join read Settings' `button` as it loaded and threw there ("Cannot access 'button' before initialization").
for (const first of ["root", "Settings", "ZeroAccount", "Join"]) {
  test(`the page's modules load with ${first} first, and Join and Settings render`, () => {
    const run = spawnSync(
      [process.execPath, `${import.meta.dir}/load-order.tsx`, first],
      { cwd: import.meta.dir }
    );
    expect(`${run.stdout}${run.stderr}`).toContain("rendered");
    expect(run.exitCode).toBe(0);
  });
}

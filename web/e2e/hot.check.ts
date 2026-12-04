// A hot update to zero.ts reloads the page, rather than making a second Zero that nothing connects (every page it
// re-imported then read it: skeletons for good, no line saying why). Asked of Vite's own module graph, in bun, editing
// no file: zero.ts must take its own updates, so no component re-imports it. Run: bun test ./e2e/hot.check.ts
import { afterAll, expect, test } from "bun:test";
import { createServer } from "vite";

const server = await createServer({
  configFile: `${import.meta.dir}/../vite.config.ts`,
  server: { middlewareMode: true, hmr: false },
  logLevel: "silent",
});
afterAll(() => server.close());

test("zero.ts takes its own hot updates in the page", async () => {
  await server.environments.client.transformRequest("/src/lib/zero.ts");
  const node =
    await server.environments.client.moduleGraph.getModuleByUrl(
      "/src/lib/zero.ts"
    );
  expect(node?.isSelfAccepting).toBe(true);
}, 30_000);

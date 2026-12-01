import { defineConfig, devices } from "@playwright/test";

// Against a running zero-beta (ZERO_URL and ZERO_CODE, as `zero-beta serve` printed them), else against the mock
// behind the dev server. Headless always: nothing on the user's screen.
const url = process.env.ZERO_URL ?? "http://localhost:5199";
const mock = !process.env.ZERO_URL;

export default defineConfig({
  testDir: "e2e",
  fullyParallel: false,
  workers: 1,
  timeout: 60_000,
  reporter: [["list"]],
  use: { baseURL: url, headless: true, trace: "retain-on-failure" },
  projects: [
    { name: "flow", testMatch: "flow.spec.ts", use: { ...devices["Desktop Chrome"], viewport: { width: 1280, height: 800 } } },
    { name: "light", testMatch: "shots.spec.ts", use: { viewport: { width: 1280, height: 800 }, colorScheme: "light", locale: "en-GB", deviceScaleFactor: 2 } },
    { name: "dark", testMatch: "shots.spec.ts", use: { viewport: { width: 1280, height: 800 }, colorScheme: "dark", locale: "en-GB", deviceScaleFactor: 2 } },
    { name: "phone", testMatch: "shots.spec.ts", use: { ...devices["iPhone 15"], browserName: "chromium", colorScheme: "light", locale: "en-GB" } },
  ],
  webServer: mock
    ? [
        { command: "bun mock/server.ts", port: 5198, reuseExistingServer: true },
        { command: "ZERO_CHECKS=1 bunx vite dev", url: "http://localhost:5199", reuseExistingServer: true },
      ]
    : undefined,
});

import { defineConfig, devices } from "@playwright/test";

// Against a running zerod (ZERO_URL and ZERO_CODE, as `zerod serve` printed them), else against the mock
// behind the dev server. Headless always: nothing on the user's screen.
// MOCK_PORT and WEB_PORT: other ports for the mock and the dev server, when another task's checks hold these.
const [mockPort, webPort] = [
  Number(process.env.MOCK_PORT ?? 5198),
  Number(process.env.WEB_PORT ?? 5199),
];
const url = process.env.ZERO_URL ?? `http://localhost:${webPort}`;
const mock = !process.env.ZERO_URL;

export default defineConfig({
  testDir: "e2e",
  fullyParallel: false,
  workers: 1,
  timeout: 60_000,
  reporter: [["list"]],
  use: { baseURL: url, headless: true, trace: "retain-on-failure" },
  projects: [
    {
      name: "flow",
      testMatch: "flow.spec.ts",
      use: {
        ...devices["Desktop Chrome"],
        viewport: { width: 1280, height: 800 },
      },
    },
    {
      name: "light",
      testMatch: "shots.spec.ts",
      use: {
        viewport: { width: 1280, height: 800 },
        colorScheme: "light",
        locale: "en-GB",
        deviceScaleFactor: 2,
      },
    },
    {
      name: "dark",
      testMatch: "shots.spec.ts",
      use: {
        viewport: { width: 1280, height: 800 },
        colorScheme: "dark",
        locale: "en-GB",
        deviceScaleFactor: 2,
      },
    },
    {
      name: "phone",
      testMatch: "shots.spec.ts",
      use: {
        ...devices["iPhone 15"],
        browserName: "chromium",
        colorScheme: "light",
        locale: "en-GB",
      },
    },
    {
      name: "files",
      testMatch: "files.spec.ts",
      use: {
        viewport: { width: 1280, height: 800 },
        colorScheme: "light",
        locale: "en-GB",
        deviceScaleFactor: 2,
      },
    },
    {
      name: "files-dark",
      testMatch: "files.spec.ts",
      use: {
        viewport: { width: 1280, height: 800 },
        colorScheme: "dark",
        locale: "en-GB",
        deviceScaleFactor: 2,
      },
    },
    {
      name: "account",
      testMatch: "account.spec.ts",
      use: {
        ...devices["Desktop Chrome"],
        viewport: { width: 1280, height: 800 },
        locale: "en-GB",
      },
    },
    {
      name: "relay",
      testMatch: "relay.spec.ts",
      use: {
        ...devices["Desktop Chrome"],
        viewport: { width: 1280, height: 800 },
        locale: "en-GB",
      },
    },
    {
      name: "join",
      testMatch: "join.spec.ts",
      use: {
        ...devices["Desktop Chrome"],
        viewport: { width: 1280, height: 800 },
        locale: "en-GB",
      },
    },
    {
      name: "macs",
      testMatch: "macs.spec.ts",
      use: {
        ...devices["Desktop Chrome"],
        viewport: { width: 1280, height: 800 },
        locale: "en-GB",
      },
    },
    {
      name: "files-phone",
      testMatch: "files.spec.ts",
      use: {
        ...devices["iPhone 15"],
        browserName: "chromium",
        colorScheme: "light",
        locale: "en-GB",
      },
    },
  ],
  webServer: mock
    ? [
        {
          command: "bun mock/server.ts",
          port: mockPort,
          reuseExistingServer: true,
        },
        {
          command: "ZERO_CHECKS=1 bunx vite dev",
          url: url,
          reuseExistingServer: true,
        },
      ]
    : undefined,
});

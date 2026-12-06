import { cloudflareTest, readD1Migrations } from "@cloudflare/vitest-plugin";
import { defineConfig } from "vitest/config";

export default defineConfig(async () => ({
  plugins: [
    cloudflareTest({
      miniflare: {
        bindings: {
          // A throwaway for the local runs only; deploys take theirs from `wrangler secret put`.
          BETTER_AUTH_SECRET:
            "test-only-secret-0123456789abcdef0123456789abcdef",
          MAIL: "record",
          ORIGIN: "https://localhost",
          RP_ID: "localhost",
          TEST_MIGRATIONS: await readD1Migrations("./migrations"),
        },
      },
      wrangler: { configPath: "./wrangler.toml" },
    }),
  ],
  test: {
    setupFiles: ["./test/setup.ts"],
    // Builds and tests run at low priority on the user's machine (AGENTS.md), where a test that hashes passwords
    // takes several times its usual second or two: vitest's 5 seconds failed tests that were only slow.
    testTimeout: 60_000,
  },
}));

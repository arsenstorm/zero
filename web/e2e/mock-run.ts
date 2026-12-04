import { afterAll } from "bun:test";
import { spawn } from "bun";
import { must } from "../src/lib/must";
import { readUntil } from "./wait";

const STARTED =
  /Zero's mock on (?<page>http:\/\/127\.0\.0\.1:\d+)\. Pairing code: (?<code>\d+)/u;

/** The mock on a port the system picks (MOCK_PORT 0), so two runs at once never meet: its page and pairing code. */
export async function startMock(): Promise<{ page: string; code: string }> {
  const mock = spawn(["bun", "mock/server.ts"], {
    cwd: `${import.meta.dir}/..`,
    env: { ...process.env, MOCK_PORT: "0" },
    stdout: "pipe",
    stderr: "inherit",
  });
  afterAll(() => mock.kill());
  const reader = mock.stdout.getReader();
  const out = await readUntil(reader, (text) => STARTED.test(text));
  reader.releaseLock();
  const { page, code } = must(
    out.match(STARTED)?.groups,
    "The mock's page and pairing code"
  );
  return {
    page: must(page, "The mock's page"),
    code: must(code, "The pairing code"),
  };
}

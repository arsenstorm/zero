import { expect, test } from "bun:test";
import {
  archiveOf,
  argsLine,
  argsOf,
  blankServer,
  duration,
  NEVER,
  outcome,
  restartRefused,
  slackAppUrl,
  stuckOf,
  takeBackChoices,
  tokens,
  toSave,
  ttlChoices,
  ttlOf,
  withModel,
} from "./settings";

test("unset, each setting is zerod's default", () => {
  expect(ttlOf({})).toBe(60);
  expect(archiveOf({})).toBe(86_400);
  // One set to a time not among the choices reads as the default; one kept is among the choices.
  expect(archiveOf({ archiveCompleted: 1234 })).toBe(86_400);
  expect(archiveOf({ archiveCompleted: -1 })).toBe(-1);
  expect(stuckOf({ stuck: { when: "stop" } })).toEqual({
    when: "stop",
    hungMinutes: 3,
    times: 3,
    floorMinutes: 3,
    never: [],
  });
  expect(takeBackChoices(4)).toEqual([0, 1, 2, 3, 4, 5]);
  expect(ttlChoices(60)).toEqual([15, 60, 240, 1440, NEVER]);
});

test("an expiry's words, as the Mac says them", () => {
  expect([15, 60, 240, 1440, 2880, NEVER].map(duration)).toEqual([
    "15 min",
    "1 h",
    "4 h",
    "1 day",
    "2 days",
    "Never",
  ]);
});

test("a context size typed as 350k or 350000", () => {
  expect(["350k", " 350000 ", "1.5k", "0", "lots", ""].map(tokens)).toEqual([
    350_000,
    350_000,
    null,
    null,
    null,
    null,
  ]);
});

test("an MCP server saved: its kind's fields only, a value kept from where it says", () => {
  const server = {
    ...blankServer(),
    name: "CVE",
    command: " npx ",
    args: ["cve"],
    url: "https://x.example/mcp",
    env: [
      { name: " TOKEN ", value: "t", from: "file" as const },
      { name: "", value: "x" },
    ],
    headers: [{ name: "Authorization", from: "command" as const }],
  };
  const local = toSave(server, false);
  expect([local.command, local.url, local.headers, local.env]).toEqual([
    "npx",
    null,
    [],
    [{ name: "TOKEN", value: "t", from: "file" }],
  ]);
  const remote = toSave(server, true);
  expect([
    remote.command,
    remote.args,
    remote.env,
    remote.url,
    remote.headers,
  ]).toEqual([
    null,
    [],
    [],
    "https://x.example/mcp",
    [{ name: "Authorization", from: "command" }],
  ]);
});

test("Slack's app page carries chat:write only when agents may post", () => {
  const scopes = (posts: boolean) =>
    JSON.parse(
      decodeURIComponent(slackAppUrl(posts).split("manifest_json=")[1])
    ).oauth_config.scopes.user as string[];
  expect(scopes(false)).not.toContain("chat:write");
  expect(scopes(true)).toContain("chat:write");
});

test("an MCP server's arguments keep one with a space in it, there and back", () => {
  expect(argsOf("-y @acme/mcp")).toEqual(["-y", "@acme/mcp"]);
  expect(argsOf(`--name "my server"  --dir '/Users/a b/c'`)).toEqual([
    "--name",
    "my server",
    "--dir",
    "/Users/a b/c",
  ]);
  expect(argsOf(`--header="X-Key: a b" C:\\dir`)).toEqual([
    "--header=X-Key: a b",
    "C:\\dir",
  ]);
  expect(argsOf("--say it's fine")).toEqual(["--say", "it's", "fine"]);
  const kept = [
    "--name",
    "my server",
    "-y",
    `say "hi" now`,
    "",
    `it's "x" y`,
    "a\\b c",
  ];
  expect(argsOf(argsLine(kept))).toEqual(kept);
  expect(argsLine(["-y", "@acme/mcp"])).toBe("-y @acme/mcp");
});

test("a call's outcome: its refusal in words and false, cleared and true once one lands", async () => {
  const said: (string | null)[] = [];
  expect(
    await outcome(
      Promise.reject(new Error("not allowed through the relay")),
      "save it",
      (e) => said.push(e)
    )
  ).toBe(false);
  expect(await outcome(Promise.resolve(), "save it", (e) => said.push(e))).toBe(
    true
  );
  expect(said).toEqual([
    "Zero couldn't save it: not allowed through the relay",
    null,
  ]);
});

test("a restart refused is said; the connection it closes is the restart, not an error", () => {
  expect(restartRefused(new Error("Zero closed the connection"))).toBeNull();
  expect(restartRefused(new Error("restart is the owner's"))).toBe(
    "Zero couldn't restart: restart is the owner's"
  );
});

test("a model added joins the list read from zerod; with no list read, nothing is sent", () => {
  const a = { cli: "claude" as const, id: "a", name: "A" };
  const b = { cli: "claude" as const, id: "b", name: "B" };
  expect(withModel([a], b)).toEqual([a, b]);
  expect(withModel([a, b], { ...a, name: "A again" })).toEqual([
    b,
    { ...a, name: "A again" },
  ]);
  expect(withModel([], b)).toEqual([b]);
  expect(withModel(undefined, b)).toBeNull();
});

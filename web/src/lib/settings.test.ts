import { expect, test } from "bun:test";
import { archiveOf, blankServer, duration, NEVER, slackAppUrl, stuckOf, takeBackChoices, toSave, tokens, ttlChoices, ttlOf, typesValues } from "./settings";

test("unset, each setting is zerod's default", () => {
  expect(ttlOf({})).toBe(60);
  expect(archiveOf({})).toBe(86400);
  // One set to a time not among the choices reads as the default; one kept is among the choices.
  expect(archiveOf({ archiveCompleted: 1234 })).toBe(86400);
  expect(archiveOf({ archiveCompleted: -1 })).toBe(-1);
  expect(stuckOf({ stuck: { when: "stop" } })).toEqual({ when: "stop", hungMinutes: 3, times: 3, floorMinutes: 3, never: [] });
  expect(takeBackChoices(4)).toEqual([0, 1, 2, 3, 4, 5]);
  expect(ttlChoices(60)).toEqual([15, 60, 240, 1440, NEVER]);
});

test("an expiry's words, as the Mac says them", () => {
  expect([15, 60, 240, 1440, 2880, NEVER].map(duration)).toEqual(["15 min", "1 h", "4 h", "1 day", "2 days", "Never"]);
});

test("a context size typed as 350k or 350000", () => {
  expect(["350k", " 350000 ", "1.5k", "0", "lots", ""].map(tokens)).toEqual([350_000, 350_000, null, null, null, null]);
});

test("an MCP server saved: its kind's fields only, a value typed only from Zero's file", () => {
  const server = {
    ...blankServer(),
    name: "CVE",
    command: " npx ",
    args: ["cve"],
    url: "https://x.example/mcp",
    env: [{ name: " TOKEN ", value: "t", from: "file" as const }, { name: "", value: "x" }],
    headers: [{ name: "Authorization", from: "command" as const }],
  };
  const local = toSave(server, false);
  expect([local.command, local.url, local.headers, local.env]).toEqual(["npx", null, [], [{ name: "TOKEN", value: "t", from: "file" }]]);
  expect(typesValues(local)).toBe(true);
  const remote = toSave(server, true);
  expect([remote.command, remote.args, remote.env, remote.url, remote.headers]).toEqual([null, [], [], "https://x.example/mcp", [{ name: "Authorization", from: "command" }]]);
  expect(typesValues(remote)).toBe(false);
});

test("Slack's app page carries chat:write only when agents may post", () => {
  const scopes = (posts: boolean) => JSON.parse(decodeURIComponent(slackAppUrl(posts).split("manifest_json=")[1])).oauth_config.scopes.user as string[];
  expect(scopes(false)).not.toContain("chat:write");
  expect(scopes(true)).toContain("chat:write");
});

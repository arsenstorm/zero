// The beta build's pair links (job 4): a relay is taken only as wss:// with a relay id, and loopback comes first.
// Run: bun test apps/chrome-beta

import { expect, test } from "bun:test";
import { addresses, parseLink } from "./pairing.js";

const KEY = btoa(String.fromCharCode(...new Uint8Array(32).fill(7)));
const MAC = "0123456789abcdef0123456789abcdef";
const link = (fields) => `zero://pair?${new URLSearchParams({ key: KEY, code: "c0de", ...fields })}`;

test("a link that names no way to zero-beta, or a relay that isn't wss:// with a relay id, is refused", () => {
  for (const fields of [
    {},
    { relay: "wss://relay.example" },
    { relay: "ws://relay.example", mac: MAC },
    { relay: "ws://relay.example", mac: MAC, local: "47300" },
    { relay: "https://relay.example", mac: MAC },
    { relay: "wss://relay.example/elsewhere", mac: MAC },
    { relay: "wss://relay.example", mac: "short" },
    { relay: "wss://relay.example", mac: "../../mac/x0123456789abcdef" },
    { local: "0" },
    { local: "70000" },
  ])
    expect(parseLink(link(fields)), JSON.stringify(fields)).toBeNull();
});

test("this machine first, then the relay; either alone", () => {
  const both = parseLink(link({ relay: "wss://relay.example", mac: MAC, local: "47300" }));
  expect(addresses(both)).toEqual(["ws://127.0.0.1:47300/link", `wss://relay.example/phone/${MAC}`]);
  expect(addresses(parseLink(link({ relay: "wss://relay.example", mac: MAC })))).toEqual([`wss://relay.example/phone/${MAC}`]);
  expect(addresses(parseLink(link({ local: "47300" })))).toEqual(["ws://127.0.0.1:47300/link"]);
});

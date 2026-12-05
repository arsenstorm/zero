import { expect, test } from "bun:test";
import type { FromLink, ToLink } from "./remote-link";
import { type Linking, linker } from "./remote-link";

// A link the test drives: it records what it was asked and speaks when told to.
function fakes() {
  const made: {
    tell: (message: FromLink, to?: MessagePort) => void;
    up: boolean;
    asked: string[];
    dropped: boolean;
  }[] = [];
  const make = (tell: (message: FromLink, to?: MessagePort) => void) => {
    const link = { tell, up: false, asked: [] as string[], dropped: false };
    made.push(link);
    const linking: Linking = {
      get up() {
        return link.up;
      },
      open: () => undefined,
      ask: (_port, text) => link.asked.push(text),
      drop: () => {
        link.dropped = true;
        link.up = false;
        tell({ type: "down" });
      },
    };
    return linking;
  };
  return { made, make };
}

function tab() {
  const heard: FromLink[] = [];
  const port = {
    onmessage: null as ((event: MessageEvent<ToLink>) => void) | null,
    postMessage: (message: FromLink) => heard.push(message),
    start: () => undefined,
  };
  const send = (message: ToLink) =>
    port.onmessage?.({ data: message } as MessageEvent<ToLink>);
  return { port: port as unknown as MessagePort, heard, send };
}

test("a link dropped while it opened never speaks again: its late up and down reach no tab", () => {
  const { made, make } = fakes();
  const serve = linker(make);
  const a = tab();
  serve(a.port);
  a.send({ type: "open" });
  expect(made).toHaveLength(1);
  // Dropped before it was up: the tab opens again, on a new link.
  a.send({ type: "drop" });
  a.send({ type: "open" });
  expect(made).toHaveLength(2);
  a.heard.length = 0;
  // The first one's socket comes up late, then ends: neither is heard, and the second stays the link.
  made[0].up = true;
  made[0].tell({ type: "up" });
  made[0].tell({ type: "down" });
  expect(a.heard).toEqual([]);
  made[1].up = true;
  made[1].tell({ type: "up" });
  expect(a.heard).toEqual([{ type: "up" }]);
  a.send({ type: "line", text: '{"id":1,"op":"list"}' });
  expect(made[1].asked).toEqual(['{"id":1,"op":"list"}']);
  expect(made[0].asked).toEqual([]);
});

test("a request while no link is up is answered with an error, never dropped", () => {
  const { make } = fakes();
  const serve = linker(make);
  const a = tab();
  serve(a.port);
  a.send({ type: "line", text: '{"id":7,"op":"list"}' });
  a.send({ type: "open" });
  a.send({ type: "line", text: '{"id":8,"op":"list"}' });
  const answers = a.heard
    .filter((m) => m.type === "line")
    .map((m) => JSON.parse((m as { text: string }).text));
  expect(answers).toEqual([
    { id: 7, ok: false, error: "Not connected to Zero" },
    { id: 8, ok: false, error: "Not connected to Zero" },
  ]);
});

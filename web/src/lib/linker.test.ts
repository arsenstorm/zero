import { expect, test } from "bun:test";
import type { FromLink, ToLink } from "./remote-link";
import { type Linking, linker, type Pairing, sideLink } from "./remote-link";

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

test("a link that hangs and never says down is still dropped: every tab hears down, the next open makes a new link", () => {
  const made: number[] = [];
  const hung = (_tell: (message: FromLink, to?: MessagePort) => void) => {
    made.push(made.length);
    const linking: Linking = {
      up: false,
      open: () => undefined,
      ask: () => undefined,
      // Stuck inside its open (a read or a socket that never answers): a drop says nothing.
      drop: () => undefined,
    };
    return linking;
  };
  const serve = linker(hung);
  const a = tab();
  const b = tab();
  serve(a.port);
  serve(b.port);
  a.send({ type: "open" });
  b.send({ type: "open" });
  expect(made).toHaveLength(1);
  a.send({ type: "drop" });
  expect(b.heard).toContainEqual({ type: "down" });
  b.send({ type: "open" });
  expect(made).toHaveLength(2);
});

test("a close says its code and the relay's words", async () => {
  const { closedWords } = await import("./remote-link");
  expect(closedWords({ code: 1008, reason: "10 phones at once at most" })).toBe(
    "It closed (1008: 10 phones at once at most)"
  );
  expect(closedWords({ code: 1006, reason: "" })).toBe("It closed (1006)");
});

test("the last tab closed lets the link go: no link stays open with no tab to use it", () => {
  const { made, make } = fakes();
  const serve = linker(make);
  const a = tab();
  const b = tab();
  serve(a.port);
  serve(b.port);
  a.send({ type: "open" });
  made[0].up = true;
  a.send({ type: "close" });
  expect(made[0].dropped).toBe(false);
  b.send({ type: "close" });
  expect(made[0].dropped).toBe(true);
  // A tab that comes after opens a new one.
  const c = tab();
  serve(c.port);
  c.send({ type: "open" });
  expect(made).toHaveLength(2);
});

test("a second link's answers reach its caller: they come to the asking port, not the link's own tell", async () => {
  const fake = (tell: (message: FromLink, to?: MessagePort) => void) => {
    const linking: Linking = {
      up: true,
      open: () => tell({ type: "up" }),
      ask: (port, text) => {
        const { id, op } = JSON.parse(text) as { id: number; op: string };
        tell(
          { type: "line", text: JSON.stringify({ id, ok: true, result: op }) },
          port
        );
      },
      drop: () => undefined,
    };
    return linking;
  };
  const side = await sideLink({} as Pairing, 1000, fake);
  expect(await side?.call("tunnel")).toBe("tunnel");
  expect(await side?.call("pairCode")).toBe("pairCode");
  side?.close();
});

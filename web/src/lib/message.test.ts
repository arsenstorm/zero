import { expect, test } from "bun:test";
import { held, padTitle, quoted, sendButton, afterRefusal, givenBack, keptWith, sentOn, taskDraft } from "./message";

test("a quote puts each line after > and leaves room for the reply", () => {
  expect(quoted("One\n\nTwo")).toBe("> One\n> \n> Two\n\n");
});

test("a pad's name is the first line, without its marks or a folder's slash", () => {
  expect(padTitle("\n## Plan / next\nmore")).toBe("Plan ∕ next");
  expect(padTitle("> quoted words")).toBe("quoted words");
  expect(padTitle("x".repeat(80))).toHaveLength(60);
  expect(padTitle("##")).toBe("Saved");
});

test("a message the CLI holds waits behind what runs; a command can be stopped", () => {
  const mine = { id: "u1", status: "done", kind: { type: "user", text: "Look at this", delivery: { written: 5 } } };
  const step = { id: "c1", status: "running", at: 3, kind: { type: "command", command: `bun test --watch\nmore` } };
  expect(held(mine, [step, mine])).toEqual({ written: 5, behind: "“bun test --watch”", command: "c1", since: 3 });
  expect(held(mine, [mine])).toEqual({ written: 5, behind: "the model" });
  expect(held({ ...mine, kind: { ...mine.kind, delivery: { written: 5, received: 6 } } }, [step])).toBeNull();
  expect(held({ ...mine, kind: { ...mine.kind, text: "<!-- from: zero -->\nhi" } }, [step])).toBeNull();
  expect(held({ id: "u2", status: "done", kind: { type: "user", text: "no word" } }, [step])).toBeNull();
  // Answered, it was read, though its CLI never said so; an answer before it says nothing.
  const answer = { id: "a1", status: "done", kind: { type: "agent", text: "Done." } };
  expect(held(mine, [mine, answer])).toBeNull();
  expect(held(mine, [answer, mine])).toEqual({ written: 5, behind: "the model" });
});

test("the send button: off with nothing to send; off with the box's reason while it's off, words or not", () => {
  const box = { text: "", files: 0, sending: false, queue: false };
  expect(sendButton(box)).toEqual({ disabled: true, label: "Send" });
  expect(sendButton({ ...box, text: "Hi" })).toEqual({ disabled: false, label: "Send" });
  expect(sendButton({ ...box, files: 1, queue: true })).toEqual({ disabled: false, label: "Queue" });
  expect(sendButton({ ...box, text: "Hi", sending: true }).disabled).toBe(true);
  const lost = "Can't reach your machine. What you type stays here";
  expect(sendButton({ ...box, text: "A draft", queue: true, off: lost })).toEqual({ disabled: true, label: lost });
});

test("a refused send's words go back before what was typed since, never over it", () => {
  expect(givenBack("first", "")).toBe("first");
  expect(givenBack("first", "second, typed while it was out")).toBe("first\n\nsecond, typed while it was out");
});

test("a refused send's files go back beside those attached since, none twice", () => {
  expect(keptWith(["a"], [])).toEqual(["a"]);
  expect(keptWith(["a"], ["b"])).toEqual(["a", "b"]);
  expect(keptWith(["a"], ["a", "b"])).toEqual(["a", "b"]);
});

test("a send that fails before the box is emptied (an image not kept) leaves the box as it is", () => {
  expect(afterRefusal("words", "words", false)).toBe("words");
  expect(afterRefusal("words", "", true)).toBe("words");
  expect(afterRefusal("words", "more", true)).toBe("words\n\nmore");
});

test("a task's unsent words are kept by task, and nothing once the box is empty", () => {
  const kept = new Map<string, string>();
  const store = { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => void kept.set(k, v), removeItem: (k: string) => void kept.delete(k) };
  taskDraft("a", store).set("half a thought");
  expect(taskDraft("a", store).get()).toBe("half a thought");
  expect(taskDraft("b", store).get()).toBe("");
  taskDraft("a", store).set("");
  expect(taskDraft("a", store).get()).toBe("");
  taskDraft("a", store).setImages(["/tmp/one.png"]);
  expect(taskDraft("a", store).images()).toEqual(["/tmp/one.png"]);
  expect(taskDraft("b", store).images()).toEqual([]);
  taskDraft("a", store).setImages([]);
  expect(kept.size).toBe(0);
});

test("a store that refuses a write loses no keystroke", () => {
  const full = { getItem: () => null, setItem: () => { throw new Error("full"); }, removeItem: () => {} };
  expect(() => taskDraft("a", full).set("words")).not.toThrow();
});

test("a message the model has says Received and what came since, by time; one it never got says so", async () => {
  const { delivered } = await import("./message");
  const now = new Date(2026, 11, 4, 18, 0).getTime();
  const at = new Date(2026, 11, 4, 17, 39).getTime();
  const u = (id: string, delivery: { written: number; received?: number; lost?: number }) => ({ id, status: "done", at: at - 5000, kind: { type: "user", text: "hi", delivery } });
  const items = [
    u("u1", { written: at - 5000, received: at }),
    { id: "c0", status: "done", at: at - 1000, kind: { type: "command", command: "ls" } },
    { id: "c1", status: "done", at: at + 1000, kind: { type: "command", command: "zero note 'Half way'" } },
    { id: "t1", status: "done", at: at + 2000, kind: { type: "tool", name: "mcp__zero__scratchpad_append", detail: '{"pad":"p1","text":"x"}' } },
    { id: "a1", status: "done", at: at + 3000, kind: { type: "agent", text: "On it." } },
    u("u2", { written: at + 4000, received: at + 5000 }),
    u("u3", { written: at + 6000, lost: at + 7000 }),
  ];
  const lines = delivered(items, now);
  expect(lines.u1.map((p) => p.text).join("")).toBe(`Received · since then 2 tool calls, first words ${new Date(at + 3000).toLocaleString(undefined, { hour: "numeric", minute: "2-digit" })}, 1 note, 1 pad write`);
  expect(lines.u1.find((p) => p.text === "1 note")?.item).toBe("c1");
  expect(lines.u1.find((p) => p.text === "1 pad write")?.pad).toBe("zero://pad/p1");
  expect(lines.u2).toEqual([{ text: "Received" }]);
  expect(lines.u3).toEqual([{ text: "The model never got this message" }]);
});

test("a queued message gone to the agent already is told from another refusal", () => {
  expect(sentOn(new Error("That message isn't queued any more"))).toBe(true);
  expect(sentOn(new Error("Nothing is queued"))).toBe(true);
  expect(sentOn(new Error("Zero isn't connected"))).toBe(false);
});

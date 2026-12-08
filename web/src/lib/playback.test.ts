// The Mac's PlaybackTests.swift, case for case.
import { expect, test } from "bun:test";
import { Playback } from "./playback";
import type { Item, ItemKind } from "./zero";

const item = (id: string, kind: ItemKind): Item => ({
  id,
  kind,
  status: "done",
  at: 0,
});
// Yours, all with the same words: what tells them apart is what they are, never what they say.
const yours = (id: string, sent?: string) =>
  item(id, { type: "user", text: "do it", sent });
const zeroSays = (id: string) =>
  item(id, {
    type: "user",
    text: "<!-- from: zero -->\nThe user answered your ask",
  });
const words = (id: string, count: number, final = true) =>
  item(id, {
    type: "agent",
    text: "word ".repeat(count / 5),
    finalAnswer: final,
  });
const step = (id: string) =>
  item(id, { type: "tool", name: "Read", detail: "a file" });

// A conversation playing on a clock of its own: `t` seconds after it was opened.
class Player {
  playback = new Playback();
  t = 0;
  items: Item[];
  constructor(items: Item[] = []) {
    this.items = items;
    this.give();
  }
  // The last change streamed in (Conversation `step`): each give is one.
  step = 0;
  give(more: Item[] = []) {
    this.items = [...this.items, ...more];
    this.step += 1;
    this.playback.update([...this.items], "c", true, this.t, this.step);
  }
  // What a read put in place (a reload, a task come back to, a link back): no change streamed it in.
  reread(items: Item[]) {
    this.items = items;
    this.playback.update([...this.items], "c", true, this.t);
  }
  // Ticks at 30 a second for `seconds`.
  play(seconds: number) {
    for (let n = 0; n < Math.round(seconds * 30); n += 1) {
      this.t += 1 / 30;
      this.playback.advance(this.t);
    }
  }
  get shown() {
    return this.items.slice(0, this.playback.count).map((i) => i.id);
  }
  read(id: string) {
    return this.playback.readout(id)?.read ?? 0;
  }
}

test("opening shows everything at once", () => {
  const player = new Player([yours("u1"), step("s1"), words("a1", 2000)]);
  expect(player.shown).toEqual(["u1", "s1", "a1"]);
  expect(player.playback.playing).toBe(false);
  expect(player.playback.caughtUp).toBe(true);
});

test("what comes during a read-out waits for it", () => {
  const player = new Player([yours("u1")]);
  player.give([words("a1", 1000, false)]);
  player.play(0.5);
  expect(player.shown).toEqual(["u1", "a1"]);
  expect(player.read("a1")).toBeGreaterThan(0);
  expect(player.read("a1")).toBeLessThan(1000);
  // Turn 1 ends, a Zero message starts turn 2, which gets to work: all of it waits for the answer.
  player.give([zeroSays("z2"), step("s2")]);
  player.play(0.5);
  expect(player.shown).toEqual(["u1", "a1"]);
  expect(player.playback.working(false)).toBe(false);
  expect(player.playback.working(true)).toBe(false);
  player.play(6);
  expect(player.read("a1")).toBe(999);
  expect(player.shown).toEqual(["u1", "a1", "z2", "s2"]);
  expect(player.playback.working(true)).toBe(true);
});

test("nothing waiting reads at the steady pace", () => {
  const player = new Player([yours("u1")]);
  player.give([words("a1", 400)]);
  player.play(1);
  // 240 a second, give or take the word the clock is in and the first beat it starts with.
  expect(player.read("a1")).toBeGreaterThanOrEqual(240);
  expect(player.read("a1")).toBeLessThanOrEqual(275);
});

test("steps step out in order, quickly, not all at once", () => {
  const player = new Player([yours("u1")]);
  player.give([step("s1"), step("s2"), step("s3"), step("s4")]);
  player.play(1 / 30);
  expect(player.shown.length).toBeLessThan(5);
  expect(player.shown[0]).toBe("u1");
  player.play(0.5);
  expect(player.shown).toEqual(["u1", "s1", "s2", "s3", "s4"]);
});

test("catching up keeps the lag bounded and speeds up smoothly", () => {
  const player = new Player([yours("u1")]);
  player.give([words("a1", 0, false)]);
  // The agent writes 600 characters a second, two and a half times the steady pace, for ten seconds.
  let text = "";
  const paces: number[] = [];
  for (let second = 0; second < 10; second += 1) {
    for (let n = 0; n < 30; n += 1) {
      text += "word word word word ";
      player.items[1] = item("a1", {
        type: "agent",
        text,
        finalAnswer: false,
      });
      player.give();
      const before = player.read("a1");
      player.play(1 / 30);
      paces.push((player.read("a1") - before) * 30);
    }
    if (second >= 3) {
      const behind = (text.trimEnd().length - player.read("a1")) / 600;
      expect(behind).toBeLessThan(3);
    }
  }
  // Smooth: the pace never leaps from one frame to the next by more than a few words' worth.
  const changes = paces.slice(1).map((p, n) => Math.abs(p - paces[n]));
  const average = changes.reduce((a, b) => a + b, 0) / paces.length;
  expect(average).toBeLessThan(300);
});

test("a long answer coming whole is read out faster, but still read out", () => {
  const player = new Player([yours("u1")]);
  player.give([words("a1", 2000)]);
  player.play(1);
  expect(player.read("a1")).toBeGreaterThan(400);
  expect(player.read("a1")).toBeLessThan(1999);
  player.play(5);
  expect(player.read("a1")).toBe(1999);
});

test("a calmer cap reads a whole answer steadily", () => {
  const player = new Player([yours("u1")]);
  player.playback.fastest = 2;
  player.playback.limit = 60;
  player.give([words("a1", 6000)]);
  player.play(1);
  expect(player.read("a1")).toBeLessThan(700);
  player.play(10);
  expect(player.read("a1")).toBeLessThan(5999);
});

test("far behind, it shows the rest at once", () => {
  const player = new Player([yours("u1")]);
  player.give([words("a1", 40_000), step("s1")]);
  player.play(10.5);
  expect(player.read("a1")).toBe(39_999);
  expect(player.shown).toEqual(["u1", "a1", "s1"]);
});

test("a crowd of items waiting shows at once", () => {
  const player = new Player([yours("u1")]);
  player.give([words("a1", 2000)]);
  player.play(0.2);
  player.give(Array.from({ length: 40 }, (_, n) => step(`s${n}`)));
  expect(player.playback.count).toBe(player.items.length);
});

test("your message shows at once and what's before it catches up", () => {
  const player = new Player([yours("u1")]);
  player.give([words("a1", 2000), step("s1")]);
  player.play(0.3);
  expect(player.read("a1")).toBeLessThan(1999);
  // Just sent from the composer (the page's own copy until zerod has it): all before it at once.
  player.playback.sending(["sending-1"], player.t);
  expect(player.shown).toEqual(["u1", "a1", "s1"]);
  expect(player.read("a1")).toBe(1999);
  player.play(0.8);
  expect(player.playback.caughtUp).toBe(true);
  expect(player.playback.playing).toBe(false);
  // zerod's copy (it keeps the copy's id): shown at once, not played.
  player.give([yours("u2", "sending-1"), step("s2")]);
  expect(player.shown).toEqual(["u1", "a1", "s1", "u2"]);
});

test("a queued message waits for the answer before it", () => {
  const player = new Player([yours("u1")]);
  player.give([words("a1", 2000)]);
  player.play(0.3);
  player.give([yours("u2"), step("s2")]);
  expect(player.shown).toEqual(["u1", "a1"]);
  expect(player.read("a1")).toBeLessThan(1999);
  player.play(10);
  expect(player.shown).toEqual(["u1", "a1", "u2", "s2"]);
});

test("Zero's messages wait their turn", () => {
  const player = new Player([yours("u1")]);
  player.give([words("a1", 1000), zeroSays("z2")]);
  player.play(0.2);
  expect(player.shown).toEqual(["u1", "a1"]);
});

test("off screen it does not play", () => {
  const player = new Player([yours("u1")]);
  player.items = [...player.items, words("a1", 2000), step("s1")];
  player.playback.update(player.items, "c", false, 0);
  expect(player.playback.count).toBe(3);
  expect(player.playback.playing).toBe(false);
});

test("another conversation opens whole", () => {
  const player = new Player([yours("u1")]);
  player.give([words("a1", 2000)]);
  player.playback.update([yours("v1"), words("b1", 3000)], "d", true, 0);
  expect(player.playback.count).toBe(2);
  expect(player.playback.playing).toBe(false);
});

test("older items coming in above show as they come", () => {
  const player = new Player([yours("u3"), words("a3", 100)]);
  player.items = [
    yours("u1"),
    words("a1", 100),
    yours("u2"),
    words("a2", 100),
    ...player.items,
  ];
  player.give();
  expect(player.playback.count).toBe(6);
});

test("words still coming after it opened are read out", () => {
  const player = new Player([yours("u1"), words("a1", 100, false)]);
  player.items[1] = words("a1", 600, false);
  player.give();
  player.play(0.5);
  expect(player.read("a1")).toBeGreaterThanOrEqual(200);
  expect(player.read("a1")).toBeLessThanOrEqual(600);
});

test("a card comes once what came before it is shown", () => {
  const player = new Player([yours("u1")]);
  player.give([words("a1", 1000, false)]);
  player.play(0.2);
  player.t += 0.01;
  player.give([step("s1")]);
  const seen = player.t + 0.01;
  expect(player.playback.admits(seen)).toBe(false);
  player.t += 0.02;
  player.give([words("a2", 2000)]);
  player.play(4.2);
  expect(player.shown).toContain("s1");
  expect(player.read("a2")).toBeLessThan(1999);
  expect(player.playback.admits(seen)).toBe(true);
  // Opened with it already there: at once.
  const opened = new Player([yours("u1"), step("s1")]);
  expect(opened.playback.admits(0)).toBe(true);
});

test("a queued message with the words of one just sent still waits", () => {
  const player = new Player([yours("u0")]);
  player.playback.sending(["sending-1"], player.t);
  player.give([yours("u1", "sending-1")]);
  expect(player.shown).toEqual(["u0", "u1"]);
  player.give([words("a1", 2000)]);
  player.play(0.3);
  player.give([yours("u2", "queue-1"), step("s2")]);
  expect(player.shown).toEqual(["u0", "u1", "a1"]);
  expect(player.read("a1")).toBeLessThan(1999);
  player.play(10);
  expect(player.shown).toEqual(["u0", "u1", "a1", "u2", "s2"]);
});

test("a message from elsewhere with the same words waits too", () => {
  const player = new Player([yours("u0")]);
  player.playback.sending(["sending-1"], player.t);
  player.give([words("a1", 2000)]);
  player.play(0.3);
  player.give([yours("u2")]);
  expect(player.shown).not.toContain("u2");
});

test("a message drawn here, replaced by zerod's copy, stays shown", () => {
  // A new task's first message as the page drew it, then zerod's own under its id, the drawing gone.
  const player = new Player([yours("t-prompt")]);
  player.items = [yours("u1")];
  player.give();
  expect(player.shown).toEqual(["u1"]);
});

test("a queued message comes once the last words have faded in", () => {
  const player = new Player([yours("u1")]);
  player.give([words("a1", 100), yours("u2", "queue-1")]);
  player.play(0.6);
  expect(player.read("a1")).toBe(99);
  expect(player.shown).toEqual(["u1", "a1"]);
  player.play(0.8);
  expect(player.shown).toEqual(["u1", "a1", "u2"]);
});

test("an answer shown whole is done", () => {
  const player = new Player([yours("u"), words("a", 400)]);
  expect(player.playback.readout("a")?.done).toBe(true);
});

test("each run fades in over 700 ms, linearly", () => {
  const player = new Player([yours("u1")]);
  player.give([words("a1", 400)]);
  player.play(0.2);
  const readout = player.playback.readout("a1");
  const newest = readout?.runs.at(-1)?.at ?? 0;
  expect(readout?.alpha(0)).toBeGreaterThan(0.2);
  expect(readout?.alpha(newest)).toBeLessThan(0.1);
  player.play(2.5);
  expect(readout?.alpha(newest)).toBe(1);
  expect(readout?.done).toBe(true);
});

test("views are told of a tick, and of zerod's items only on flush", () => {
  const player = new Player([yours("u1")]);
  let told = 0;
  player.playback.subscribe(() => {
    told += 1;
  });
  player.give([step("s1")]);
  expect(told).toBe(0);
  player.playback.flush();
  expect(told).toBe(1);
  player.play(0.2);
  expect(told).toBeGreaterThan(1);
});

test("what a read puts in place shows whole, without fading", () => {
  // Come back to a task that ran meanwhile: its newest page held from before, then zerod's with what came since.
  const player = new Player([yours("u1"), words("a1", 100)]);
  player.reread([...player.items, step("s1"), yours("u2"), words("a2", 2000)]);
  expect(player.shown).toEqual(["u1", "a1", "s1", "u2", "a2"]);
  expect(player.playback.playing).toBe(false);
  expect(player.playback.readout("a2")?.done).toBe(true);
  expect(player.playback.readout("a2")?.runs).toEqual([]);
});

test("a read again while the same step shows whole", () => {
  const player = new Player([yours("u1")]);
  player.give([words("a1", 2000)]);
  player.play(0.5);
  const before = player.read("a1");
  expect(before).toBeLessThan(1999);
  // A link back: zerod's page again, the conversation's last step as it was.
  player.playback.update(
    [...player.items, step("s1")],
    "c",
    true,
    player.t,
    player.step
  );
  expect(player.playback.count).toBe(3);
  expect(player.read("a1")).toBe(1999);
  // The rest at once: only the words read out before it still finish fading in.
  const runs = player.playback.readout("a1")?.runs ?? [];
  expect(runs.every((r) => r.at < before)).toBe(true);
  player.play(1);
  expect(player.playback.readout("a1")?.done).toBe(true);
});

test("opened mid-answer, only the words streamed in after fade in", () => {
  const player = new Player([yours("u1"), words("a1", 500, false)]);
  const before = player.read("a1");
  expect(before).toBeGreaterThan(0);
  player.items = [yours("u1"), words("a1", 1000, false)];
  player.step += 1;
  player.playback.update(player.items, "c", true, player.t, player.step);
  player.play(0.1);
  const runs = player.playback.readout("a1")?.runs ?? [];
  expect(runs.length).toBeGreaterThan(0);
  expect(Math.min(...runs.map((r) => r.at))).toBeGreaterThanOrEqual(before);
  player.play(5);
  expect(player.read("a1")).toBe(999);
});

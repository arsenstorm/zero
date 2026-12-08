// A conversation as the page plays it (the Mac's ZeroCore/Playback.swift): what zerod reports, in its order, at a pace
// someone can follow. An answer is read out word by word, and what came after it (the next turn's message, its steps,
// an ask answered, an event) waits until it's read, then steps out a beat at a time. The more is waiting, the faster it
// goes, so the page keeps a couple of seconds behind at most; far behind, it shows the rest at once. Your own message
// never waits: it shows at once, and whatever is before it with it. Only what streams in while the page shows it is
// read out: opened, shown again, or read in again (a reload, a task come back to, a link back), it shows what's there
// as it is, and no history is replayed. Times are in seconds.

import { from, spoken } from "./words";
import type { Item } from "./zero";

// Characters a second an answer is read at with nothing waiting (Codex's, measured from a recording).
const PACE = 240;
// Between one step (or ask, notice, event) and the next, with nothing else waiting.
const BEAT = 0.1;
// The lag the pace aims for: with more than this much waiting (at the steady pace), it speeds up in proportion.
const LAG = 2;
// The fastest it reads, as a multiple of the steady pace.
const FASTEST = 8;
// Further behind than this (since the oldest thing waiting came), or this many items waiting: the rest at once.
const LIMIT = 10;
const CROWD = 30;
// How long a run of words takes to fade in.
export const FADE = 0.7;
const SPACE = /\s/u;

type Listener = () => void;

// How much of one answer is on screen, and what of it is still fading in: read by the answer's view alone, so the
// clock redraws that view and nothing else.
export class Readout {
  readonly id: string;
  // Characters (UTF-16 units) shown, from the start.
  read = 0;
  // The clock's time, for the fade.
  now: number;
  // Read out and faded in: plain text from here.
  done = false;
  // Where each run the clock passed starts, and when.
  runs: { at: number; since: number }[] = [];
  total = 0;
  // How long the answer was at each time it grew: when the words after `read` came.
  arrived: { count: number; at: number }[] = [];
  // Bumped on every change a view draws from (`read`, `now`, `done`).
  version = 0;
  private readonly listeners = new Set<Listener>();

  constructor(id: string, now: number) {
    this.id = id;
    this.now = now;
  }

  subscribe = (listener: Listener) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };
  snapshot = () => this.version;

  // How far character `i` has faded in.
  alpha(i: number) {
    const run = this.runs.findLast((r) => r.at <= i);
    return run ? Math.min(1, Math.max(0, (this.now - run.since) / FADE)) : 1;
  }

  // Told that what it shows changed.
  changed() {
    this.version += 1;
    for (const l of this.listeners) {
      l();
    }
  }
}

const isYours = (item: Item) =>
  item.kind.type === "user" && !from(item.kind.text);

// A message's words, for one of the user's.
const wordsOf = (item: Item) =>
  item.kind.type === "user" ? item.kind.text : null;

const sameItems = (a: Item[], b: Item[]) =>
  a.length === b.length && a.every((item, n) => item === b[n]);

export class Playback {
  // This one's cap on speeding up, and how far behind it shows the rest at once.
  fastest = FASTEST;
  limit = LIMIT;
  // How many of the items given are on screen: always the first ones.
  count = 0;
  // Something to show, read out or fade in: the clock runs only then.
  playing: boolean;
  // Everything given is on screen and read out.
  caughtUp: boolean;
  // When the oldest thing not yet on screen came: null when nothing waits.
  waitingSince: number | null = null;
  // Bumped when any of the four above changes, for the views that read them.
  version = 0;

  private readonly listeners = new Set<Listener>();
  private told = -1;
  private settledCount = 0;
  private cards = new Map<string, number>();
  // Messages just sent from this page (Sending's ids): zerod's copy of one (its `sent`) shows at once too.
  private sent = new Set<string>();
  private items: Item[] = [];
  private conversation: string | null = null;
  // The step of the last change streamed in that was given (Conversation `step`).
  private step: number | undefined;
  // The last item shown: where the conversation's items are, however many come in above.
  private through: string | null = null;
  // When each item first came.
  private came = new Map<string, number>();
  private readouts = new Map<string, Readout>();
  // Those still reading or fading, ticked by the clock.
  private active: Readout[] = [];
  // The answer being read out, or the last one shown, which may yet grow.
  private reading: Readout | null = null;
  // Seconds of the steady pace earned and not yet spent.
  private credit = BEAT;
  private last: number | null = null;
  private readonly lengths = new Map<string, { raw: number; count: number }>();

  constructor() {
    this.playing = false;
    this.caughtUp = true;
  }

  // What's there to read out of an item: an answer's words (without Zero's ending); null for anything else.
  static words(item: Item): string | null {
    return item.kind.type === "agent" ? spoken(item.kind.text) : null;
  }

  subscribe = (listener: Listener) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };
  snapshot = () => this.version;

  // Tells the views what changed since they were last told: the clock does after each tick; the page after it gave
  // zerod's items in its render (telling then would redraw other views mid-render).
  flush() {
    if (this.told === this.version) {
      return;
    }
    this.told = this.version;
    for (const l of this.listeners) {
      l();
    }
  }

  // What's being read out of this answer, or has been: undefined for one shown whole.
  readout(id: string) {
    return this.readouts.get(id);
  }

  // Items given that aren't on screen yet.
  get held() {
    return this.count < this.items.length;
  }

  // At work as the page shows it (the Mac's shownWorking): zerod's word, or its answer still read out here.
  atWork(zerod: boolean) {
    return zerod || (this.playing && this.working(true));
  }

  // The turn on screen still going: zerod's word once everything is shown; until then, unless the next to show is a
  // message, starting a turn of its own.
  working(zerod: boolean) {
    const next = this.items[this.count];
    if (!next) {
      return zerod;
    }
    return next.kind.type !== "user";
  }

  // zerod's items now, `step` the last change streamed into them. Another conversation, one not on screen (`live`
  // false), or items no change streamed in (a read put them in place: `step` as before, or none) are shown whole.
  update(
    items: Item[],
    conversation: string,
    live: boolean,
    now: number,
    step?: number
  ) {
    const streamed = step !== undefined && step !== this.step;
    this.step = step;
    if (
      conversation === this.conversation &&
      live &&
      sameItems(items, this.items)
    ) {
      return;
    }
    const opening = conversation !== this.conversation;
    if (opening) {
      this.reset(conversation);
    }
    this.replaced(items, now);
    this.items = items;
    const at = this.through
      ? items.findLastIndex((i) => i.id === this.through)
      : -1;
    if (at >= 0) {
      this.count = at + 1;
    } else {
      // What was shown went (rewound, a page replaced): what's known stays shown, what's new plays.
      const fresh = items.findIndex((i) => !this.came.has(i.id));
      this.count = fresh < 0 ? items.length : fresh;
    }
    this.arrived(items, now);
    const yours = items.findLastIndex((i) => this.justSent(i));
    if (opening || !live || !streamed) {
      this.show(items.length - 1, now, false);
    } else if (yours >= this.count) {
      // Yours just sent shows at once, and whatever is before it with it, fading in. One queued while it worked
      // (sent on by zerod as the turn ended) waits its turn, as anything else does.
      this.show(yours, now, true);
    } else if (items.length - this.count > CROWD) {
      this.show(items.length - 1, now, true);
    }
    this.settle(now);
  }

  // When each item first came, and how long the answer being read has grown.
  private arrived(items: Item[], now: number) {
    for (const item of items) {
      if (!this.came.has(item.id)) {
        this.came.set(item.id, now);
      }
    }
    const { reading } = this;
    const grown = reading && items.findLast((i) => i.id === reading.id);
    if (reading && grown) {
      const total = this.length(grown);
      if (total > reading.total) {
        reading.arrived.push({ count: total, at: now });
      }
      reading.total = total;
    }
  }

  // A message just sent from this page (not yet zerod's): it shows at once, and everything before it, fading in.
  sending(ids: string[], now: number) {
    const fresh = ids.filter((id) => !this.sent.has(id));
    if (!fresh.length) {
      return;
    }
    for (const id of fresh) {
      this.sent.add(id);
    }
    this.show(this.items.length - 1, now, true);
    this.settle(now);
  }

  // Whether something that came at `seen` (a question card) may show: everything that came before it is on screen.
  admits(seen: number) {
    return this.waitingSince === null || seen < this.waitingSince;
  }

  // When a card was first seen in this conversation (`now` the first time it's asked about).
  cardSeen(id: string, now: number) {
    const at = this.cards.get(id);
    if (at !== undefined) {
      return at;
    }
    this.cards.set(id, now);
    return now;
  }

  // The clock's tick (at most 30 a second, while `playing`).
  advance(now: number) {
    const step = Math.min(Math.max(0, now - (this.last ?? now)), 0.1);
    this.last = now;
    const behind = this.oldestWaiting();
    if (behind !== null && now - behind > this.limit) {
      this.show(this.items.length - 1, now, true);
    }
    this.credit +=
      step * Math.min(this.fastest, Math.max(1, this.waiting() / LAG));
    while (this.credit > 0) {
      const { reading } = this;
      if (reading && reading.read < reading.total) {
        if (!this.read(reading, now)) {
          break;
        }
        continue;
      }
      const item = this.items[this.count];
      if (!item || this.fadingBefore(item, now)) {
        this.credit = Math.min(this.credit, BEAT);
        break;
      }
      if (Playback.words(item) !== null) {
        this.reveal(item, now, false);
        continue;
      }
      if (this.credit < BEAT) {
        break;
      }
      this.credit -= BEAT;
      this.reveal(item, now, false);
    }
    for (const readout of this.active) {
      readout.runs = readout.runs.filter((r) => now - r.since < FADE);
      readout.now = now;
    }
    const ticked = [...this.active];
    this.settle(now);
    for (const readout of ticked) {
      readout.changed();
    }
    this.flush();
  }

  // A message (the next turn's) waits for the last words before it to finish fading in, not just to be read.
  private fadingBefore(item: Item, now: number) {
    return (
      item.kind.type === "user" &&
      !!this.reading?.runs.some((r) => now - r.since < FADE)
    );
  }

  // Reads on as far as the credit goes, to the end of a word; false when it goes nowhere.
  private read(readout: Readout, now: number) {
    const chars = Math.floor(this.credit * PACE);
    const item = this.items.findLast((i) => i.id === readout.id);
    if (chars < 1 || !item) {
      return false;
    }
    const letters = Playback.words(item) ?? "";
    const end = Math.min(letters.length, readout.total);
    let next = Math.min(end, readout.read + chars);
    // Whole words: each fades in as one, never one cut off with half of it there.
    while (next < end && !SPACE.test(letters[next])) {
      next += 1;
    }
    this.credit -= (next - readout.read) / PACE;
    readout.runs.push({ at: readout.read, since: now });
    readout.read = next;
    return next >= readout.total;
  }

  // Shows everything up to and including `index` now: an answer being read out finished, every answer whole.
  private show(index: number, now: number, fading: boolean) {
    const { reading } = this;
    if (reading && reading.read < reading.total) {
      this.finish(reading, now, fading);
    }
    while (this.count <= index) {
      this.reveal(this.items[this.count], now, true, fading);
    }
    this.credit = BEAT;
  }

  // Yours just sent from this page: zerod's copy of a message whose Sending id it keeps. Never by its words: one
  // queued with the same words waits its turn.
  // The last item shown gone, and in its place one of yours with its words (a new task's first message as the page drew
  // it, then zerod's own): the same message, shown as it was, not played again as new.
  private replaced(items: Item[], now: number) {
    const gone = this.items.find((i) => i.id === this.through);
    if (!(gone && isYours(gone)) || items.some((i) => i.id === gone.id)) {
      return;
    }
    const same = items.find(
      (i) => isYours(i) && !this.came.has(i.id) && wordsOf(i) === wordsOf(gone)
    );
    if (same) {
      this.came.set(same.id, this.came.get(gone.id) ?? now);
    }
  }

  private justSent(item: Item) {
    return (
      isYours(item) &&
      item.kind.type === "user" &&
      !!item.kind.sent &&
      this.sent.has(item.kind.sent)
    );
  }

  private reveal(item: Item, now: number, whole: boolean, fading = true) {
    this.count += 1;
    this.through = item.id;
    // Opened, only the last answer can still grow, and be read out.
    if (
      Playback.words(item) === null ||
      (whole && !fading && item.id !== this.items.at(-1)?.id)
    ) {
      this.reading = null;
      return;
    }
    const readout = this.readouts.get(item.id) ?? new Readout(item.id, now);
    this.readouts.set(item.id, readout);
    readout.total = this.length(item);
    readout.arrived = [
      { count: readout.total, at: this.came.get(item.id) ?? now },
    ];
    this.reading = readout;
    if (whole) {
      this.finish(readout, now, fading);
    } else {
      this.track(readout);
    }
  }

  private finish(readout: Readout, now: number, fading: boolean) {
    if (fading && readout.read < readout.total) {
      readout.runs.push({ at: readout.read, since: now });
      readout.now = now;
      this.track(readout);
    }
    readout.read = readout.total;
    // Shown whole, with nothing fading: done now (settle only finishes what it tracks, and this it never tracked).
    if (!fading || readout.runs.length === 0) {
      readout.done = true;
    }
    readout.changed();
  }

  private track(readout: Readout) {
    if (!this.active.includes(readout)) {
      this.active.push(readout);
    }
  }

  // What there is still to show, in seconds at the steady pace.
  private waiting() {
    const { reading } = this;
    let seconds = reading
      ? Math.max(0, reading.total - reading.read) / PACE
      : 0;
    for (const item of this.items.slice(this.count)) {
      seconds +=
        Playback.words(item) === null ? BEAT : this.length(item) / PACE;
    }
    return seconds;
  }

  // When the oldest thing still to show came: the next words of the answer being read, or the next item.
  private oldestWaiting(): number | null {
    const { reading } = this;
    if (reading && reading.read < reading.total) {
      return reading.arrived.find((a) => a.count > reading.read)?.at ?? null;
    }
    const next = this.items[this.count];
    return next ? (this.came.get(next.id) ?? null) : null;
  }

  private settle(now: number) {
    const { reading } = this;
    const unread = !!reading && reading.read < reading.total;
    if (reading && (unread || reading.runs.length)) {
      this.track(reading);
    }
    this.active = this.active.filter((readout) => {
      const done = readout.read >= readout.total && !readout.runs.length;
      if (done !== readout.done) {
        readout.done = done;
        readout.changed();
      }
      return !done;
    });
    const caughtUp = this.count >= this.items.length && !unread;
    const waitingSince = caughtUp ? null : this.oldestWaiting();
    const playing = !caughtUp || this.active.length > 0;
    if (playing && !this.playing) {
      this.last = now;
    }
    if (
      this.count !== this.settledCount ||
      caughtUp !== this.caughtUp ||
      waitingSince !== this.waitingSince ||
      playing !== this.playing
    ) {
      this.version += 1;
    }
    this.settledCount = this.count;
    this.caughtUp = caughtUp;
    this.waitingSince = waitingSince;
    this.playing = playing;
  }

  private reset(conversation: string) {
    this.conversation = conversation;
    this.items = [];
    this.through = null;
    this.came = new Map();
    this.readouts = new Map();
    this.active = [];
    this.reading = null;
    this.count = 0;
    this.credit = BEAT;
    this.last = null;
    this.waitingSince = null;
    this.cards = new Map();
    this.sent = new Set();
  }

  // An answer's length in characters, counted again only when its text changed.
  private length(item: Item) {
    if (item.kind.type !== "agent") {
      return 0;
    }
    const raw = item.kind.text.length;
    const known = this.lengths.get(item.id);
    if (known?.raw === raw) {
      return known.count;
    }
    const count = Playback.words(item)?.length ?? 0;
    this.lengths.set(item.id, { raw, count });
    return count;
  }
}

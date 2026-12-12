import { useRouterState } from "@tanstack/react-router";
import {
  createContext,
  Fragment,
  lazy,
  type MouseEvent,
  memo,
  type ReactNode,
  type Ref,
  type RefObject,
  Suspense,
  type UIEvent,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import {
  ChangeStep,
  Folder,
  Mark,
  step,
  stepButton,
} from "../files/change-step";
import { readAhead } from "../files/diff";
import { startable } from "../lib/agents";
import { stagedNotice } from "../lib/answers";
import { useCopied } from "../lib/copy";
import { keys, pressed } from "../lib/keys";
import { askTitle } from "../lib/linear-write";
import { reducedMotion } from "../lib/media";
import {
  delivered,
  held,
  quoted,
  type Said,
  type Held as Waiting,
} from "../lib/message";
import { providerName, readable } from "../lib/models";
import { looking } from "../lib/notify";
import { zeroHref } from "../lib/pads";
import { pictureSize } from "../lib/picture-size";
import { Playback, type Readout } from "../lib/playback";
import { whileInReach } from "../lib/reach";
import { type Choice, type Rewound, rewindable } from "../lib/rewind";
import { type Place, scrollPlaces } from "../lib/scroll-places";
import { blockStarts, streaming } from "../lib/streaming";
import {
  type AskNotice,
  askNotice,
  askOf,
  askState,
  type Block,
  blocks,
  type Cell,
  carryOns,
  commandLine,
  followed as followedEvents,
  givenRows,
  health,
  heldHeight,
  isAdvisor,
  labelled,
  lasted,
  liveFloor,
  moved,
  notices,
  quietWords,
  type Row,
  rightToLeft,
  rows,
  stepWords,
  tableCell,
  took,
  toolArgs,
  toolDetail,
  toolLink,
  unanswered,
  kept as windowOf,
  worker,
  zeroStep,
} from "../lib/timeline";
import {
  shownText,
  type Tile as TileOf,
  tilesOf,
  tokened,
} from "../lib/token-links";
import { filesIn, kindOf, nameOf, typeOf } from "../lib/tokens";
import { withKeys } from "../lib/with-keys";
import { from, spoken, stamp, toolName } from "../lib/words";
import {
  type Ask,
  askTask,
  type BoardState,
  errorText,
  type Conversation as Held,
  type Item,
  MESSAGE_SIDE,
  type Sending,
  taskName,
  useZero,
  zero,
} from "../lib/zero";
import { FileTile, PlayMark } from "./file-tile";
import { MessageActions, MessageRowMenu, Quoting } from "./message-menu";
import { MessageRail } from "./message-rail";
import {
  Linked,
  OpenImage,
  PictureFrom,
  Prose,
  RefsFor,
  Ticked,
} from "./prose";
import { StatePill } from "./state-icon";
import { Anchor } from "./ui/anchor";
import { Icon, type IconName } from "./ui/icon";
import { hit, wordLink } from "./ui/look";
import { Spinner } from "./ui/spinner";

const SLUG = /^[\w-]+$/u;
const TRAILING_COLON = /:$/u;
const TRAILING_NEWLINES = /\n+$/u;
const ZERO_RUN_ASK_APPROVE =
  /\bzero (?<command>run|ask|approve|linear|slack)\b/u;
const TRAILING_NEWLINE = /\n$/u;

// Another Mac's task: that Mac's key, which its pictures are fetched from.
const Machine = createContext<string | null | undefined>(undefined);
// The task, as its rows need it: the same object while these stay, so a reply streaming in redraws only its own row.
type Task = Pick<Held, "id" | "provider" | "advisor">;
const Turn = createContext<Task | null>(null);
// The user's messages that wait in the CLI's queue (Queued), and the one whose turn failed: few, and the same object
// while they stay.
interface Waits {
  failed: ReturnType<typeof unanswered>;
  waiting: Record<string, Waiting>;
}
const Waits = createContext<Waits>({ waiting: {}, failed: null });
// Going back to a message of yours: the one picked (its bar under it) and how to pick one.
const Rewinding = createContext<((id: string) => void) | null>(null);
// What its CLI said of each message of the user's the model has, or never got (lib/message `delivered`).
const Deliveries = createContext<Record<string, Said[]>>({});
// The conversation's last message, the user's or an answer: its time always shows, the others' on hover.
const Last = createContext<string | undefined>(undefined);
// The conversation's read-out (lib/playback): how much of each answer is shown, and what of it fades in.
const Played = createContext<Playback | null>(null);
const clock = () => performance.now() / 1000;
const REDUCED = "(prefers-reduced-motion: reduce)";
// A page is read while its edge is within 600 px of the view; a side cut only past twice that.
const FAR = 1200;
let motion: MediaQueryList | null = null;
const reduced = () => {
  motion ??= matchMedia(REDUCED);
  return motion;
};
const watchLive = (on: () => void) => {
  const media = reduced();
  document.addEventListener("visibilitychange", on);
  media.addEventListener("change", on);
  return () => {
    document.removeEventListener("visibilitychange", on);
    media.removeEventListener("change", on);
  };
};
// Where each task was left, read up its page, kept across reloads (lib/scroll-places): written as the page is hidden.
const places = scrollPlaces(() => localStorage);
if (typeof window !== "undefined") {
  addEventListener("pagehide", places.save);
  document.addEventListener(
    "visibilitychange",
    () => document.visibilityState === "hidden" && places.save()
  );
}
// The first row in view that has an item's id, and how far under the page's top it was. None at the end.
const placeIn = (el: HTMLElement, shown: Iterable<Element>): Place | null => {
  const view = el.getBoundingClientRect().top;
  for (const row of shown) {
    // An item's id, never one a menu or popup made for itself.
    const marked = row.id
      ? row
      : [...row.querySelectorAll("[id]")].find(
          (n) => !n.id.startsWith("base-ui")
        );
    const top = marked?.getBoundingClientRect().top;
    if (marked && top !== undefined && top >= view) {
      return { id: marked.id, at: top - view };
    }
  }
  return null;
};
// Read out only in a tab in front, with motion allowed: hidden or reduced, everything shows at once.
const isLive = () =>
  document.visibilityState === "visible" && !reduced().matches;
const notLive = () => false;
// The read-out's clock: ticks at most 30 times a second while something is read out or fading in (none in a hidden
// tab: the browser holds its frames).
function usePlaybackClock(playback: Playback) {
  const { playing } = playback;
  useEffect(() => {
    if (!playing) {
      return;
    }
    let frame = 0;
    let last = 0;
    const tick = (t: number) => {
      frame = requestAnimationFrame(tick);
      if (t - last < 29) {
        return;
      }
      last = t;
      playback.advance(clock());
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [playback, playing]);
}
const RewindBar = lazy(() => import("./rewind"));
// Read on a click, or ahead as the pointer reaches an image.
const loadViewer = () => import("./image-viewer");
const ImageViewer = lazy(loadViewer);
// What the page does with a rewind done: the message back in its composer, a branch opened (t.$id.tsx).
export interface Rewinds {
  branched: (back: Rewound) => void;
  cancelled: () => void;
  rewound: (back: Rewound, choice: Choice) => void;
}

// `endRoom`: room kept under the last row, for what's docked over the page's end. `onBelow`: told how far the view's
// foot is above the content's end as the page scrolls or its view changes (0 at the end).
export function Conversation({
  conversation,
  sending,
  rewinds,
  endRoom = 0,
  onBelow,
  playback: given,
}: {
  conversation: Held;
  sending: Sending[];
  rewinds?: Rewinds;
  endRoom?: number;
  onBelow?: (px: number) => void;
  playback?: Playback;
}) {
  // Answers picked here: the line Zero's message will draw, from the click until it comes (lib/answers.ts).
  const answers = useZero((s) => s.answers);
  const asks = useZero((s) => s.asks);
  const answering = useMemo(
    () =>
      answers.length
        ? asks.filter(
            (a) =>
              answers.includes(a.id) &&
              askTask(a) === conversation.id &&
              a.state !== "waiting"
          )
        : [],
    [answers, asks, conversation.id]
  );
  // A turn stopped on an approval is still its turn.
  const working =
    conversation.status === "working" || conversation.status === "waiting";
  // What's on screen is what playback has reached: opened, shown again or read in again, it's all there; what streams
  // in after is read out at a steady pace. Given here, told to the other views once this is drawn (flush).
  const [own] = useState(() => new Playback());
  const playback = given ?? own;
  const live = useSyncExternalStore(watchLive, isLive, notLive);
  playback.update(
    conversation.items,
    conversation.id,
    live,
    clock(),
    conversation.step
  );
  playback.sending(
    sending.map((s) => s.id),
    clock()
  );
  useSyncExternalStore(playback.subscribe, playback.snapshot);
  useLayoutEffect(() => playback.flush());
  usePlaybackClock(playback);
  const playedTo = playback.count;
  // The turn on screen still going: its answer still read out here though zerod's turn ended.
  const shownWorking = playback.working(working);
  // Its agent still getting ready, or woken by a message just sent: said so, rather than an empty page.
  const starting =
    conversation.status === "starting" ||
    (conversation.status === "offline" && sending.length > 0);
  // Answers whose words began under their turn's heading, alone in its live work: they keep that heading ("Thought
  // for…") as the turn ends (gone, the answer moved up by its height).
  const began = useRef(new Set<string>());
  const made = useMemo(() => {
    const all = blocks(
      playedTo < conversation.items.length
        ? conversation.items.slice(0, playedTo)
        : conversation.items,
      shownWorking
    );
    for (const b of all) {
      if (
        b.type === "work" &&
        b.live &&
        b.items.length === 1 &&
        b.items[0].kind.type === "agent"
      ) {
        began.current.add(b.items[0].id);
      }
    }
    return all.flatMap((b, n): Block[] => {
      const asked = all[n - 1];
      if (
        b.type !== "answer" ||
        !began.current.has(b.item.id) ||
        asked?.type !== "user"
      ) {
        return [b];
      }
      return [
        {
          type: "work",
          id: `work-${b.item.id}`,
          items: [],
          start: asked.item.at ?? undefined,
          end: b.item.at ?? undefined,
          live: false,
        },
        b,
      ];
    });
  }, [conversation.items, playedTo, shownWorking]);
  const shown = useMemo(() => rows(made), [made]);
  const lastId = lastMessageId(made, sending);
  // The last message of anyone's: the turns before it fold.
  const lastUser = shown.findLastIndex(
    (r) => r.type === "block" && r.block.type === "user"
  );
  const [loadingEarlier, setLoadingEarlier] = useState(false);
  // Each the same object while what it holds is the same (as text): the rows that read it redraw only when it changes.
  const deliveries = useSame(delivered(conversation.items));
  const waits = useSame<Waits>({
    waiting: Object.fromEntries(
      conversation.items
        .flatMap((i) =>
          i.kind.type === "user" && i.kind.delivery
            ? [[i.id, held(i, conversation.items)]]
            : []
        )
        .filter(([, w]) => w)
    ),
    failed: unanswered(conversation),
  });
  const task = useMemo<Task>(
    () => ({
      id: conversation.id,
      provider: conversation.provider,
      advisor: conversation.advisor,
    }),
    [conversation.id, conversation.provider, conversation.advisor]
  );
  const pictures = useMemo(
    () => ({ session: conversation.id, device: conversation.device }),
    [conversation.id, conversation.device]
  );
  // Well above the end: a way back down.
  const [away, setAway] = useState(false);
  // Come from an ask's About (AskCard gives the ask in the link's state): until the way back is taken.
  const fromAsk = useRouterState({
    select: (s) => (s.location.state as { ask?: string } | undefined)?.ask,
  });
  const [left, setLeft] = useState<string | null>(null);
  const back = !!fromAsk && fromAsk !== left;
  const [picked, setPicked] = useState<string | null>(null);
  const [choice, setChoice] = useState<Choice>("both");
  const mine = rewindable(conversation.items).map((i) => i.id);
  // Gone (rewound, or another task opened): nothing picked.
  const rewinding = picked && mine.includes(picked) ? picked : null;
  // Esc, then Esc again within half a second: back to your latest message (↑↓ then move to the others).
  const latest = mine.at(-1);
  const can = !!rewinds;
  useEffect(() => {
    if (!can || rewinding) {
      return;
    }
    let last = 0;
    const key = (e: KeyboardEvent) => {
      if (
        !pressed(e, keys.rewind.chord) ||
        document.querySelector("[data-popup-open]")
      ) {
        return;
      }
      if (Date.now() - last < 500 && latest) {
        last = 0;
        setPicked(latest);
      } else {
        last = Date.now();
      }
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  }, [can, rewinding, latest]);
  // Esc within the take-back window takes the last answer back, before rewind sees the key.
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (
        !pressed(e, keys.takeBack.chord) ||
        document.querySelector("[data-popup-open]") ||
        !zero.takeBack()
      ) {
        return;
      }
      e.preventDefault();
      e.stopPropagation();
    };
    addEventListener("keydown", key, true);
    return () => removeEventListener("keydown", key, true);
  }, []);
  const earlier = useZero((s) => s.earlier[conversation.id] ?? 0);
  // Held as a window that doesn't reach the end: newer pages read as the page nears its foot.
  const later = useZero((s) => s.newer[conversation.id] ?? 0);
  const windowed = useRef(later);
  windowed.current = later;
  const [earlierError, setEarlierError] = useState<string | null>(null);
  const scroller = useRef<HTMLDivElement | null>(null);
  const top = useRef<HTMLDivElement | null>(null);
  const foot = useRef<HTMLDivElement | null>(null);
  const pinned = useRef<boolean>(true);
  // As rows go in or out above (an older page, turns far above let go): a row in view and where it was, put back
  // there until the frame is drawn.
  const kept = useRef<{ row: Element; top: number } | null>(null);
  // Reads only refs: one function for the page's life.
  const hold = useCallback(() => {
    const el = scroller.current;
    // Not the line at the top that pages come in under: it stays first.
    const view = el?.getBoundingClientRect().top ?? 0;
    const row = [...(page.current?.children ?? [])].find(
      (r) => r !== top.current && r.getBoundingClientRect().bottom > view
    );
    if (!row) {
      return;
    }
    kept.current = { row, top: row.getBoundingClientRect().top };
    requestAnimationFrame(() => {
      kept.current = null;
    });
  }, []);

  // An older page put in above what's read leaves it where it was; otherwise the end is kept in view while the
  // reply streams, unless the user scrolled up to read.
  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el) {
      return;
    }
    if (kept.current?.row.isConnected) {
      nudge(
        el,
        kept.current.row.getBoundingClientRect().top - kept.current.top
      );
    } else if (pinned.current && !later) {
      el.scrollTop = el.scrollHeight;
    }
  });

  // Past the window's turns: those far from the view let go (read again on the way back to them). Pinned at the end,
  // the oldest; reading, those on the side of the page the view is further from. Never while a page comes in.
  const { items } = conversation;
  useEffect(() => {
    const el = scroller.current;
    if (!el) {
      return;
    }
    const end =
      (pinned.current && !later) ||
      el.scrollTop + el.clientHeight / 2 > el.scrollHeight / 2;
    const far =
      (end ? el.scrollTop : el.scrollHeight - el.scrollTop - el.clientHeight) >
      FAR;
    const keep = windowOf(items, end, far);
    if (!keep) {
      return;
    }
    // Pinned while a turn is live, the page's floor would keep the height let go as blank room at its foot, and the
    // view off the end: it's given back, and the end stays in view (the layout effect below).
    if (pinned.current && !later) {
      floor.current = 0;
      page.current?.style.removeProperty("min-height");
    } else if (end) {
      hold();
    }
    zero.trim(conversation.id, ...keep);
  }, [items, later, conversation.id, hold]);
  // Its edits' code view read once the page is idle, so the first group opened draws its diffs at once.
  const edits = items.some((i) => i.kind.type === "fileChange");
  useEffect(() => {
    if (!edits) {
      return;
    }
    const idle =
      window.requestIdleCallback ??
      ((run: () => void) => setTimeout(run, 2000));
    idle(readAhead);
  }, [edits]);
  // A task's page left: it keeps only its newest page.
  useEffect(() => () => zero.leave(conversation.id), [conversation.id]);

  // Near the foot of a window, the page after: one at a time, again while the foot stays in reach.
  useEffect(() => {
    const el = scroller.current;
    const mark = foot.current;
    if (!(el && mark && later)) {
      return;
    }
    return whileInReach(el, mark, "0px 0px 600px 0px", async () => {
      await zero
        .loadLater(conversation.id)
        .catch((e) => setEarlierError(errorText(e)));
      return true;
    });
  }, [conversation.id, later]);

  // Near the top, the page before: one at a time, again while the top stays in reach.
  useEffect(() => {
    const el = scroller.current;
    const mark = top.current;
    if (!(el && mark && earlier) || earlierError) {
      return;
    }
    return whileInReach(el, mark, "600px 0px 0px 0px", async () => {
      setLoadingEarlier(true);
      let failed = false;
      try {
        await zero.loadEarlier(conversation.id, hold);
      } catch (e) {
        // Refused (the link down, the task gone): said at the top, with the way to try again.
        failed = true;
        setEarlierError(errorText(e));
      }
      // Once the page is drawn: a page dropped, or the top still in reach, is watched afresh without a scroll.
      await new Promise((drawn) => requestAnimationFrame(drawn));
      setLoadingEarlier(false);
      return !failed;
    });
  }, [conversation.id, earlier, earlierError, hold]);
  // Gone to from an ask's About (#its item): those words in the middle of the view, lit a moment, once they're here.
  const target = useRouterState({ select: (s) => s.location.hash });
  const reached = useRef<string | null>(null);
  const asked = useRef<string | null>(null);
  useEffect(() => {
    const words =
      target && target !== reached.current
        ? document.querySelector<HTMLElement>(`#${CSS.escape(target)}`)
        : null;
    // A message older than what's read (a copied link to it): its items read first, as the rail's jump does; once.
    if (
      target &&
      !words &&
      (earlier > 0 || later > 0) &&
      asked.current !== target &&
      SLUG.test(target)
    ) {
      asked.current = target;
      zero
        .jump(conversation.id, target)
        .catch((e) => setEarlierError(errorText(e)));
    }
    if (!words) {
      return;
    }
    reached.current = target;
    pinned.current = false;
    words.scrollIntoView({ block: "center" });
    if (!reducedMotion()) {
      // Once the page is there: washed in over 0.2 s, held 1.4 s, gone over 0.6 s (the Mac's `lit`).
      words.animate(
        [
          { backgroundColor: "transparent" },
          { backgroundColor: "var(--selected)", offset: 0.09 },
          { backgroundColor: "var(--selected)", offset: 0.73 },
          { backgroundColor: "transparent" },
        ],
        { duration: 2200, delay: 300, easing: "ease-out" }
      );
    }
  });
  // Read: shown in front at its end, or the user's hand on the page (as the Mac's seenIfAtEnd and its activity watch).
  const answer = conversation.items.findLast(
    (i) => i.kind.type === "agent" && i.kind.finalAnswer
  )?.id;
  // A new answer shown while the page is at its end, in front, and read out.
  const { caughtUp } = playback;
  useEffect(() => {
    if (answer && caughtUp && pinned.current && looking()) {
      zero.markSeen(conversation.id);
    }
  }, [conversation.id, answer, caughtUp]);
  useEffect(() => {
    const atEnd = () =>
      pinned.current &&
      playback.caughtUp &&
      looking() &&
      zero.markSeen(conversation.id);
    let at = 0;
    const touched = () => {
      if (Date.now() - at < 1000) {
        return;
      }
      at = Date.now();
      zero.markSeen(conversation.id);
    };
    const events = ["pointermove", "pointerdown", "wheel", "keydown"] as const;
    for (const e of events) {
      document.addEventListener(e, touched, { passive: true });
    }
    window.addEventListener("focus", atEnd);
    document.addEventListener("visibilitychange", atEnd);
    return () => {
      for (const e of events) {
        document.removeEventListener(e, touched);
      }
      window.removeEventListener("focus", atEnd);
      document.removeEventListener("visibilitychange", atEnd);
    };
  }, [conversation.id, playback]);
  // The view shrinking as the composer grows (an image attached, words wrapping) keeps the end in it. Growing as
  // what's docked under it leaves (an ask answered, a run ended), the words keep their place, as on the Mac (its
  // `room`): the page keeps the height it had, what comes next fills that room, and it's given back once scrolled
  // further from the end than it is tall.
  const page = useRef<HTMLDivElement | null>(null);
  const told = useRef(onBelow);
  told.current = onBelow;
  const room = useRef<number>(0);
  const floor = useRef<number>(0);
  const giveBack = useCallback(() => {
    floor.current = 0;
    room.current = 0;
    if (page.current) {
      page.current.style.minHeight = "";
    }
  }, []);
  useEffect(() => {
    const el = scroller.current;
    if (!el) {
      return;
    }
    let was = el.clientHeight;
    let win = innerHeight;
    const keep = new ResizeObserver(() => {
      const grew = el.clientHeight - was;
      const at = page.current;
      // What's docked under the page (the composer, an ask card) grew or shrank, the window's height the same: the
      // words keep their place. The page holds room under its last row for that: it takes the room as the foot
      // shrinks, and gives it back as the foot grows; past the room it holds, the words go up from the bottom. The
      // room is what's really under the last row (held less natural), so nothing drifts over many lines.
      // ponytail: a foot that changes as the window resizes moves the words with it, as before.
      if (
        at &&
        grew &&
        win === innerHeight &&
        (pinned.current || (grew < 0 && room.current))
      ) {
        const holding = Number.parseFloat(at.style.minHeight) || 0;
        at.style.minHeight = "";
        const natural = at.offsetHeight;
        const next = Math.max(holding, natural) + grew;
        at.style.minHeight = next > natural ? `${next}px` : "";
        room.current = Math.max(0, next - natural);
      }
      was = el.clientHeight;
      win = innerHeight;
      if (pinned.current) {
        el.scrollTop = el.scrollHeight;
      }
      told.current?.(
        Math.max(0, el.scrollHeight - el.scrollTop - el.clientHeight)
      );
    });
    keep.observe(el);
    return () => keep.disconnect();
  }, []);
  // Read up the page, what's read stays put as the page changes size above it (a picture coming in, its placeholder
  // shorter than it): the first row in view put back where it was, before the frame is drawn. zerod's image op gives
  // no size to hold its room with.
  const reading = useRef<{ row: Element; top: number } | null>(null);
  const mark = useCallback(() => {
    const el = scroller.current;
    const view = el?.getBoundingClientRect().top ?? 0;
    // The first row starting in view: one cut by the view's top may be what grows (a picture above what's read).
    const children = [...(page.current?.children ?? [])].filter(
      (r) => r !== top.current
    );
    const row =
      children.find((r) => r.getBoundingClientRect().top >= view) ??
      children.findLast((r) => r.getBoundingClientRect().top < view);
    reading.current = row
      ? { row, top: row.getBoundingClientRect().top }
      : null;
  }, []);
  // A place put back stays wanted until the user's own hand moves the page: the room under the page's end (a docked
  // card's) comes a moment after the page, and a place near the end, cut short by the page's foot until then, would
  // read as the end (pinned there, the place dropped). It's put again as that room comes.
  const wanted = useRef<Place | null>(null);
  const putBack = useCallback(() => {
    const el = scroller.current;
    const place = wanted.current;
    const row = place
      ? document.querySelector(`#${CSS.escape(place.id)}`)
      : null;
    if (!(el && place && row && el.contains(row))) {
      return false;
    }
    pinned.current = false;
    nudge(
      el,
      row.getBoundingClientRect().top -
        el.getBoundingClientRect().top -
        place.at
    );
    mark();
    return true;
  }, [mark]);
  // A task opens at its end (the page is keyed by its task), and stays there as its newest page comes in; or, left read
  // up the page, where it was (the Mac's ScrollMemory): its first row in view at the same height. A row held is put
  // back before the paint; one let go since (zerod keeps a left task's newest page, a reload reads only that) is read
  // as the rail's jump does, the page hidden meanwhile so its end never shows first. One zerod no longer has: the end.
  useLayoutEffect(() => {
    const el = scroller.current;
    const place = places.get(conversation.id);
    if (!el) {
      return;
    }
    if (!place) {
      el.scrollTop = el.scrollHeight;
      return;
    }
    wanted.current = place;
    const handMoved = () => {
      wanted.current = null;
    };
    const hand = ["wheel", "touchstart", "pointerdown", "keydown"] as const;
    for (const e of hand) {
      el.addEventListener(e, handMoved, { passive: true });
    }
    let open = true;
    const { earlier: before, newer: after } = zero.state;
    if (!putBack()) {
      el.scrollTop = el.scrollHeight;
      // Gone to an item by the address (an ask's About): that wins.
      if (
        (before[conversation.id] || after[conversation.id]) &&
        !location.hash
      ) {
        el.style.visibility = "hidden";
        // An unanswered read shows the end after 1.5 s, as a link down would.
        Promise.race([
          zero.jump(conversation.id, place.id).catch(() => undefined),
          new Promise((late) => setTimeout(late, 1500)),
        ])
          .then(() => new Promise((drawn) => requestAnimationFrame(drawn)))
          .then(() => {
            if (open && !putBack()) {
              handMoved();
              el.scrollTop = el.scrollHeight;
            }
            el.style.visibility = "";
          });
      } else {
        handMoved();
      }
    }
    return () => {
      open = false;
      handMoved();
      el.style.visibility = "";
      for (const e of hand) {
        el.removeEventListener(e, handMoved);
      }
    };
  }, [conversation.id, putBack]);
  useEffect(() => {
    const el = scroller.current;
    const at = page.current;
    if (!(el && at)) {
      return;
    }
    const watch = new ResizeObserver(() => {
      // As a page comes in or goes, its own row is the one kept.
      const was =
        kept.current ??
        (pinned.current || lifting.current ? null : reading.current);
      if (was?.row.isConnected) {
        nudge(el, was.row.getBoundingClientRect().top - was.top);
      } else if (pinned.current && !lifting.current && !windowed.current) {
        // At its end as an answer is read out (its own view grows, not the page's): the end kept in view.
        el.scrollTop = el.scrollHeight;
      }
      mark();
      // The page shorter with no scroll (a group closed at the top, and it fits): no way down left to show.
      if (!lifting.current) {
        setAway(
          el.scrollHeight - el.scrollTop - el.clientHeight > 200 ||
            windowed.current > 0
        );
      }
    });
    watch.observe(at);
    return () => watch.disconnect();
  }, [mark]);
  // Live and at its end, the page never gets shorter (lib/timeline `liveFloor`): the words above go up as rows come,
  // and never come back down for the frames a live line is taller than what it becomes.
  useLayoutEffect(() => {
    const el = scroller.current;
    const at = page.current;
    if (!(el && at)) {
      return;
    }
    const next = liveFloor(
      floor.current,
      at.offsetHeight,
      working || playback.playing,
      pinned.current
    );
    if (next === floor.current) {
      return;
    }
    floor.current = next;
    at.style.minHeight = `${next}px`;
    // Given back once scrolled away from the end, as held room is.
    room.current = Math.max(room.current, 40);
    el.scrollTop = el.scrollHeight;
  });
  // A message just sent goes to the top of the page as it shows, 52 px under it, in one slide (the Mac's placeLift):
  // the page takes the room for that under it, which the answer then fills; scrolled away, the room is given back.
  const lifting = useRef<boolean>(false);
  // The slide under way ends when it's over, not when its message changes: zerod's copy replaces Zero's own a few ms
  // after the send, and a slide ended then was cancelled by the next write to the page's scroll.
  const endLift = useRef<(() => void) | null>(null);
  useEffect(() => () => endLift.current?.(), []);
  const sent = sending.at(-1)?.id;
  useLayoutEffect(() => {
    const el = scroller.current;
    const message = sent
      ? [...(el?.querySelectorAll<HTMLElement>("[data-sending]") ?? [])].at(-1)
      : null;
    if (!(el && page.current && message)) {
      return;
    }
    // Under the pinned issue strip's closed row where the task has one (it lies over the page's top): the message's own row keeps 16 px over its bubble.
    const strip = document.querySelector(
      'section[aria-label="Issues"]'
    )?.firstElementChild;
    const under = Math.max(
      52,
      strip
        ? strip.getBoundingClientRect().bottom - el.getBoundingClientRect().top
        : 0
    );
    const topEdge =
      el.scrollTop +
      message.getBoundingClientRect().top -
      el.getBoundingClientRect().top -
      under;
    // As tall as the scroll needs to bring it there: a page shorter than the view has no end to scroll to.
    const short = topEdge + el.clientHeight - page.current.offsetHeight;
    if (short > 0) {
      room.current += short;
      page.current.style.minHeight = `${topEdge + el.clientHeight}px`;
    }
    const still = reducedMotion();
    // Until the slide is over (or 1.5 s, where the browser doesn't say).
    endLift.current?.();
    lifting.current = true;
    const over = () => {
      lifting.current = false;
      endLift.current = null;
      clearTimeout(late);
      el.removeEventListener("scrollend", over);
    };
    const late = setTimeout(over, 1500);
    el.addEventListener("scrollend", over);
    endLift.current = over;
    pinned.current = false;
    el.scrollTo({ top: topEdge, behavior: still ? "auto" : "smooth" });
  }, [sent]);
  // A docked card leaving (its `endRoom` gone): the page keeps the height it had, so the words keep their place;
  // what comes next fills that room, a card coming takes it again, and a scroll away from the end gives it back.
  const hadRoom = useRef(endRoom);
  useLayoutEffect(() => {
    const was = hadRoom.current;
    hadRoom.current = endRoom;
    const el = scroller.current;
    if (!(page.current && el) || was === endRoom) {
      return;
    }
    const at = page.current;
    const min = Number.parseFloat(at.style.minHeight) || 0;
    at.style.minHeight = "";
    const natural = at.offsetHeight;
    const holding = heldHeight(min, natural, was, endRoom, pinned.current);
    at.style.minHeight = holding ? `${holding}px` : "";
    room.current = holding ? holding - natural : 0;
    if (pinned.current) {
      el.scrollTop = el.scrollHeight;
    } else if (wanted.current) {
      putBack();
    }
    // The room changed how far the end is with no scroll: told, so a docked card folds as a scroll there would have.
    onBelow?.(Math.max(0, el.scrollHeight - el.scrollTop - el.clientHeight));
  }, [endRoom, putBack, onBelow]);

  // The rail's jump: to a message loaded, smoothly; to one not yet, a window from it in place of what's held (the
  // Mac's Workspace.jump), and straight there.
  const session = conversation.id;
  const raised = !!conversation.issues?.length;
  const go = useCallback(
    async (id: string) => {
      pinned.current = false;
      const loaded = !!zero.state.conversations[session]?.items.some(
        (i) => i.id === id
      );
      if (!loaded) {
        await zero.jump(session, id);
      }
      requestAnimationFrame(() => {
        const el = scroller.current;
        const message = document.querySelector<HTMLElement>(
          `#${CSS.escape(id)}`
        );
        if (!(el && message)) {
          return;
        }
        const topEdge =
          el.scrollTop +
          message.getBoundingClientRect().top -
          el.getBoundingClientRect().top -
          (raised ? 84 : 24);
        el.scrollTo({
          top: topEdge,
          behavior: loaded && !reducedMotion() ? "smooth" : "auto",
        });
      });
    },
    [session, raised]
  );
  const scrolled = useCallback(
    (e: UIEvent<HTMLDivElement>) => {
      const el = e.currentTarget;
      const below = el.scrollHeight - el.scrollTop - el.clientHeight;
      // A place still wanted isn't the end, however near it the page's foot cuts it for now.
      pinned.current = below < 40 && !later && !wanted.current;
      mark();
      if (!wanted.current) {
        places.keep(
          conversation.id,
          pinned.current ? null : placeIn(el, page.current?.children ?? [])
        );
      }
      onBelow?.(Math.max(0, below));
      // While a message just sent slides to the top, the end is a page away for a moment: no way down, its room kept.
      if (lifting.current) {
        return;
      }
      setAway(below > 200 || later > 0);
      if (room.current && below >= room.current) {
        giveBack();
      }
    },
    [later, mark, onBelow, giveBack, conversation.id]
  );
  const retryEarlier = useCallback(() => setEarlierError(null), []);
  const toEnd = useCallback(async () => {
    const el = scroller.current;
    if (!el) {
      return;
    }
    setLeft(fromAsk ?? null);
    // Held as a window: the newest page in its place, at its end at once.
    if (later) {
      await zero.toLatest(session);
    }
    pinned.current = true;
    el.scrollTo({
      top: el.scrollHeight,
      behavior: later || reducedMotion() ? "auto" : "smooth",
    });
  }, [fromAsk, later, session]);

  return (
    <div className="relative flex min-h-0 flex-1 flex-col">
      <div
        // Its top fades out at the very top: on a wider screen the task's bar lies over it (no band of its own), so the
        // words fade under the bar over its 42 px; on a phone, under PhoneBar over 28 px. The scrollbar's room is kept on
        // both sides, so the column never moves as the page starts to scroll, and stays centred over the composer.
        className="min-h-0 flex-1 [scrollbar-gutter:stable_both-edges] overflow-y-auto [mask-image:linear-gradient(to_bottom,transparent,black_28px)] [overflow-anchor:none] md:[mask-image:linear-gradient(to_bottom,transparent_8px,black_50px)]"
        onScroll={scrolled}
        ref={scroller}
      >
        {/* As on the Mac: more room after the user's message, and an answer close under the "Worked for" line it ends. */}
        <div
          className={`mx-auto flex max-w-[832px] flex-col gap-7 px-5 pb-10 md:px-9 ${conversation.issues?.length ? "band:md:pt-[57px]! pt-[84px] md:pt-[118px] xl:pt-[54px] xl:group-data-crowded/page:pt-[118px]" : "band:md:pt-3! pt-5 md:pt-[54px]"} [&>[data-given]+[data-given]]:-mt-4 [&>[data-rewind=conversation]~*]:opacity-30 [&>[data-work]+[data-answer]]:-mt-3.5`}
          ref={page}
          style={endRoom ? { paddingBottom: 40 + endRoom } : undefined}
        >
          {earlier > 0 ? (
            <Earlier
              error={earlierError}
              loading={loadingEarlier}
              onRetry={retryEarlier}
              ref={top}
            />
          ) : null}
          <RefsFor task={conversation.id}>
            <Machine.Provider value={conversation.device}>
              <PictureFrom.Provider value={pictures}>
                <Turn.Provider value={task}>
                  <Waits.Provider value={waits}>
                    <Deliveries.Provider value={deliveries}>
                      <Last.Provider value={lastId}>
                        <Rewinding.Provider value={rewinds ? setPicked : null}>
                          <Played.Provider value={playback}>
                            <Folder value={conversation.cwd}>
                              {shown.map((row, at) => {
                                if (row.type === "quiet") {
                                  return (
                                    <Quiet
                                      key={row.id}
                                      row={row}
                                      target={target}
                                    />
                                  );
                                }
                                const { block } = row;
                                const next = shown[at + 1];
                                return (
                                  <Fragment
                                    key={
                                      block.type === "work"
                                        ? block.id
                                        : block.item.id
                                    }
                                  >
                                    <BlockRow
                                      answered={
                                        next?.type === "block" &&
                                        next.block.type === "answer"
                                      }
                                      block={block}
                                      followed={at < lastUser}
                                      target={target}
                                    />
                                    {rewinds &&
                                      block.type === "user" &&
                                      rewinding === block.item.id && (
                                        <RewindAt
                                          choice={choice}
                                          message={rewinding}
                                          mine={mine}
                                          pick={setPicked}
                                          rewinds={rewinds}
                                          session={conversation.id}
                                          setChoice={setChoice}
                                          working={
                                            working ||
                                            conversation.status === "waiting"
                                          }
                                        />
                                      )}
                                  </Fragment>
                                );
                              })}
                            </Folder>
                          </Played.Provider>
                        </Rewinding.Provider>
                      </Last.Provider>
                    </Deliveries.Provider>
                  </Waits.Provider>
                </Turn.Provider>
              </PictureFrom.Provider>
            </Machine.Provider>
          </RefsFor>
          {later > 0 && <div className="h-6" ref={foot} />}
          {sending.map((s) => (
            <Bubble fresh images={s.images} key={s.id} text={s.text} />
          ))}
          {answering.map((ask) => (
            <Told ask={ask} key={ask.id} />
          ))}
          {starting ? (
            <Thinking
              text={`Starting ${providerName[conversation.provider] ?? "the agent"}…`}
            />
          ) : null}
          <Health conversation={conversation} />
        </div>
        {/* The composer's room (t.$id.tsx sets --foot): it floats over the page's end, so growing as the user types
            it covers more of the page rather than pushing it up. Out of the page the follow-the-end observers watch. */}
        <div aria-hidden className="h-(--foot,0px) shrink-0" />
      </div>
      {away ? <WayDown back={back} docked={!!endRoom} onClick={toEnd} /> : null}
      <ReplyChip scroller={scroller} />
      <MessageRail
        go={go}
        key={conversation.id}
        scroller={scroller}
        session={conversation.id}
      />
    </div>
  );
}

// The rewind bar under the message gone back to: what it does once done, and ↑↓ to the user's other messages.
function RewindAt({
  rewinds,
  message,
  mine,
  pick,
  session,
  choice,
  setChoice,
  working,
}: {
  rewinds: Rewinds;
  message: string;
  mine: string[];
  pick: (id: string | null) => void;
  session: string;
  choice: Choice;
  setChoice: (choice: Choice) => void;
  working: boolean;
}) {
  const branched = useCallback(
    (back: Rewound) => {
      pick(null);
      return rewinds.branched(back);
    },
    [pick, rewinds]
  );
  const cancel = useCallback(() => {
    pick(null);
    return rewinds.cancelled();
  }, [pick, rewinds]);
  const move = useCallback(
    (by: number) => {
      const index = mine.indexOf(message) + by;
      if (mine[index]) {
        pick(mine[index]);
      }
    },
    [mine, message, pick]
  );
  const rewound = useCallback(
    (back: Rewound, how: Choice) => {
      pick(null);
      return rewinds.rewound(back, how);
    },
    [pick, rewinds]
  );
  return (
    <Suspense fallback={null}>
      <RewindBar
        branched={branched}
        cancel={cancel}
        choice={choice}
        message={message}
        move={move}
        rewound={rewound}
        session={session}
        setChoice={setChoice}
        working={working}
      />
    </Suspense>
  );
}

// Words selected in a message (the Mac's ReplyChip): "Reply", its right edge at the first selected line's end, 4 px
// above it; a click quotes them into the composer. Gone as the selection goes or the page scrolls. With a mouse only:
// under a finger the system's own selection menu is there.
// The conversation's last message, the user's or an answer: none while one is on its way.
function lastMessageId(made: Block[], sending: Sending[]) {
  const lastMessage = made.findLast(
    (b) =>
      (b.type === "answer" &&
        b.item.kind.type === "agent" &&
        !!spoken(b.item.kind.text)) ||
      (b.type === "user" &&
        b.item.kind.type === "user" &&
        !from(b.item.kind.text))
  );
  return sending.length || lastMessage?.type === "work"
    ? undefined
    : lastMessage?.item.id;
}

// 12 px over what's docked under the page, as the Mac's WayDown: over a docked card's top (it keeps 46 px
// above the composer while sunk) when one is there. Gone to a passage from an ask: the way back to it, said so.
function WayDown({
  back,
  docked,
  onClick,
}: {
  back: boolean;
  docked: boolean;
  onClick: () => void;
}) {
  return (
    <button
      aria-label={back ? undefined : "Go to the latest"}
      className={`way-down arrive border-stroke bg-composer text-ink hover:bg-selected absolute left-1/2 z-10 flex h-8 -translate-x-1/2 items-center justify-center gap-1.5 rounded-full border text-[12px] font-medium whitespace-nowrap transition-colors duration-150 before:absolute before:-inset-1.5 ${back ? "pr-3 pl-2.5" : "w-8"}`}
      data-docked={docked || undefined}
      onClick={onClick}
      title={back ? undefined : "Go to the latest"}
      type="button"
    >
      <Icon
        className={`rotate-180 ${back ? "size-3" : "size-3.5"}`}
        name="arrow-up"
      />
      {back ? "Back to the ask" : null}
    </button>
  );
}

function ReplyChip({
  scroller,
}: {
  scroller: RefObject<HTMLDivElement | null>;
}) {
  const quote = useContext(Quoting);
  const [at, setAt] = useState<{
    left: number;
    top: number;
    text: string;
  } | null>(null);
  useEffect(() => {
    if (!(quote && matchMedia("(pointer: fine)").matches)) {
      return;
    }
    const read = () => {
      const picked = getSelection();
      const el = scroller.current;
      const box = el?.parentElement;
      const range =
        picked && !picked.isCollapsed && picked.rangeCount
          ? picked.getRangeAt(0)
          : null;
      const text = picked?.toString().trim();
      const within = (node: Node | null) =>
        (node instanceof Element ? node : node?.parentElement)?.closest(
          "[data-answer], [data-user]"
        );
      if (
        !(
          el &&
          box &&
          picked &&
          range &&
          text &&
          within(picked.anchorNode) &&
          el.contains(picked.focusNode)
        )
      ) {
        return setAt(null);
      }
      const line = [...range.getClientRects()].find((r) => r.width > 1);
      if (!line) {
        return setAt(null);
      }
      const frame = box.getBoundingClientRect();
      setAt({
        left: line.right - frame.left,
        top: line.top - frame.top - 4,
        text,
      });
    };
    // Once the pointer lets go: while it drags, the chip would follow each word.
    const up = () => setTimeout(read);
    const gone = () => setAt(null);
    const changed = () => getSelection()?.isCollapsed && setAt(null);
    const el = scroller.current;
    document.addEventListener("pointerup", up);
    document.addEventListener("keyup", up);
    document.addEventListener("selectionchange", changed);
    el?.addEventListener("scroll", gone, { passive: true });
    return () => {
      document.removeEventListener("pointerup", up);
      document.removeEventListener("keyup", up);
      document.removeEventListener("selectionchange", changed);
      el?.removeEventListener("scroll", gone);
    };
  }, [quote, scroller]);
  const words = at?.text;
  const reply = useCallback(() => {
    if (!(quote && words)) {
      return;
    }
    quote(quoted(words));
    getSelection()?.removeAllRanges();
    setAt(null);
  }, [quote, words]);
  if (!(at && quote)) {
    return null;
  }
  return (
    <button
      className="border-stroke bg-composer text-ink shadow-float hover:bg-selected absolute z-20 flex h-[26px] -translate-x-full -translate-y-full items-center gap-[5px] rounded-full border px-2.5 text-[12px] font-medium transition-colors duration-150"
      onClick={reply}
      // The selection stays as the pointer comes down on it.
      onPointerDown={keepSelection}
      style={{ left: Math.max(76, at.left), top: Math.max(30, at.top) }}
      title="Reply to what's selected"
      type="button"
    >
      <Icon className="size-3 -scale-x-100" name="arrow-turn-up-2" />
      Reply
    </button>
  );
}

const keepSelection = (e: { preventDefault: () => void }) => e.preventDefault();

// Turns Zero started that changed nothing for the user (lib/timeline `rows`): one row, opened in place to read them.
function Quiet({
  row,
  target,
}: {
  row: Extract<Row, { type: "quiet" }>;
  target: string;
}) {
  const holds =
    !!target &&
    row.blocks.some((b) =>
      b.type === "work"
        ? b.items.some((i) => i.id === target)
        : b.item.id === target
    );
  const [open, setOpen] = useState(holds);
  const flip = useCallback(() => setOpen((o) => !o), []);
  useEffect(() => {
    if (holds) {
      setOpen(true);
    }
  }, [holds]);
  const board = useZero((s) => s.rows);
  const tasks = useZero((s) => s.tasks);
  const senders = row.blocks.flatMap((b) => {
    const given =
      b.type === "user" && b.item.kind.type === "user"
        ? from(b.item.kind.text)
        : null;
    return given ? givenRows(given.from, given.text).map((r) => r.from) : [];
  });
  const words = quietWords(
    senders.map((id) => (id === "zero" ? "Zero" : taskName(id, board, tasks))),
    row.turns,
    senders.every((id) => id === "zero")
  );
  return (
    <div className="flex flex-col" data-given>
      <button
        aria-expanded={open}
        className="text-muted hover:text-ink relative flex h-5 max-w-full items-center gap-1.5 self-start text-sm transition-colors duration-150 before:absolute before:-inset-x-2 before:-inset-y-2"
        onClick={flip}
        title={open ? "Hide them" : "Show what they said"}
        type="button"
      >
        {senders.some((id) => id !== "zero") && (
          <Icon className="mr-0.5 size-3.5 shrink-0" name="robot" />
        )}
        <span className="min-w-0 truncate">{words}</span>
        <span className="shrink-0"> · nothing needed</span>
        <Chevron open={open} />
      </button>
      {open ? (
        <div className="mt-3.5 flex flex-col gap-3">
          {row.blocks.map((block) => (
            <BlockView
              answered
              block={block}
              key={block.type === "work" ? block.id : block.item.id}
              target={target}
            />
          ))}
        </div>
      ) : null}
    </div>
  );
}

// Something that went wrong, as the Mac's CautionCallout: a shell with the warning mark and a label in its strip, the
// words on a rounded panel inside, bled out so they line up with the page's. Rose for a failure, amber for trouble
// that may pass (stuck, out of usage). A notice that names itself ("Blocked: …") gives the label.
const tones = {
  rose: [
    "bg-[#ffe4e6] text-[#4d051a] dark:bg-[#3d081a] dark:text-[#ffe4e6]",
    "bg-[#fff1f2] dark:bg-[#660f2e]",
  ],
  amber: [
    "bg-[#ffecd5] text-[#5c2e00] dark:bg-[#422405] dark:text-[#ffecd5]",
    "bg-[#fff4e6] dark:bg-[#66380a]",
  ],
};
function Callout({
  text,
  tone = "rose",
  children,
}: {
  text: string;
  tone?: keyof typeof tones;
  children?: ReactNode;
}) {
  const [label, words] = labelled(text);
  const [shell, panel] = tones[tone];
  return (
    <div
      className={`-mx-4 rounded-xl p-0.5 ${shell}`}
      role={tone === "rose" ? "alert" : "status"}
    >
      <p className="flex items-center gap-1.5 px-3.5 py-[7px] text-[12px] leading-4 font-medium tracking-[-0.2px]">
        <Icon className="size-[13px]" fill="glyph" name="triangle-warning" />
        {label}
      </p>
      <div
        className={`flex flex-col items-start gap-3 rounded-[10px] p-3.5 text-[13px] leading-[1.45] wrap-anywhere whitespace-pre-wrap ${panel}`}
      >
        <p>
          <Linked text={words} />
        </p>
        {children}
      </div>
    </div>
  );
}

// Stuck or out of usage: a callout where the trouble is, at the end of the work. Out of usage, the task carries on
// with another provider, the whole conversation with it; a command that looks stuck is ended, so its agent carries on.
const act =
  "relative h-7 rounded-md bg-black/[0.07] px-2.5 text-[12px] font-medium transition-colors duration-150 before:absolute before:-inset-y-2 before:inset-x-0 hover:bg-black/[0.12] dark:bg-white/10 dark:hover:bg-white/[0.16]";
function Health({ conversation: c }: { conversation: Held }) {
  const [error, setError] = useState<string | null>(null);
  const said = health(c);
  // Only an agent this machine can really start: its CLI found and an account of it signed in.
  const can = useZero((s) => startable(s).join());
  const { id, provider } = c;
  const stuck = said?.label === "Stuck" ? c.stuck : null;
  const carryOn = useCallback(
    (other: string) => {
      setError(null);
      zero
        .switchModel(id, other, null, null)
        .then(() =>
          zero.send(
            id,
            `You've taken this task over from ${providerName[provider] ?? provider}, which ran out of usage. Carry on from where it stopped.`
          )
        )
        .catch((e) => setError(`Zero couldn't hand it over: ${errorText(e)}`));
    },
    [id, provider]
  );
  const stop = useCallback(() => {
    if (!stuck) {
      return;
    }
    setError(null);
    zero
      .call("stopCommand", { session: id, item: stuck })
      .catch((e) => setError(`Zero couldn't stop it: ${errorText(e)}`));
  }, [id, stuck]);
  if (!said) {
    return null;
  }
  const others =
    said.label === "Usage limit" ? carryOns(c.provider, can.split(",")) : [];
  return (
    <Callout text={`${said.label}: ${said.text}`} tone="amber">
      {(others.length > 0 || stuck) && (
        <div className="flex flex-wrap gap-2">
          {others.map((other) => (
            <CarryOn carryOn={carryOn} key={other} other={other} />
          ))}
          {stuck ? (
            <button className={act} onClick={stop} type="button">
              Stop it
            </button>
          ) : null}
        </div>
      )}
      {error ? <p role="alert">{error}</p> : null}
    </Callout>
  );
}

function CarryOn({
  other,
  carryOn,
}: {
  other: string;
  carryOn: (other: string) => void;
}) {
  const choose = useCallback(() => carryOn(other), [carryOn, other]);
  return (
    <button className={act} onClick={choose} type="button">
      Continue with {providerName[other] ?? other}
    </button>
  );
}

// A fold's chevron, as the Mac's: down when open, turned to the right when shut, at once.
function Chevron({
  open,
  className = "",
}: {
  open: boolean;
  className?: string;
}) {
  return (
    <Icon
      className={`size-2.5 shrink-0 ${open ? "" : "-rotate-90"} ${className}`}
      name="chevron-down"
    />
  );
}

// "Thinking…", breathing, while the agent works with nothing new to show: never mistaken for stuck.
function Thinking({
  text = "Thinking…",
  hidden,
}: {
  text?: string;
  hidden?: boolean;
}) {
  return (
    <p
      className={`text-muted text-sm leading-5 motion-safe:animate-[pulse_1.8s_ease-in-out_infinite] ${hidden ? "invisible" : ""}`}
    >
      {text}
    </p>
  );
}

// Above the messages held while earlier ones are left: a row that says so only while a page comes in, or why it
// couldn't load in its place.
function Earlier({
  error,
  loading,
  onRetry,
  ref,
}: {
  error: string | null;
  loading: boolean;
  onRetry: () => void;
  ref: Ref<HTMLDivElement>;
}) {
  if (error) {
    // One height with the spinner: nothing under it moves.
    return (
      <p
        className="text-muted flex h-6 items-center justify-center gap-2 text-sm"
        role="alert"
      >
        <span className="truncate">
          Zero couldn't load earlier messages: {error}
        </span>
        <button
          className="text-ink relative shrink-0 font-medium before:absolute before:-inset-2"
          onClick={onRetry}
          type="button"
        >
          Try again
        </button>
      </p>
    );
  }
  // Nothing while idle, said only while a page comes in: one height either way.
  return (
    <div
      className="text-muted flex h-6 items-center justify-center gap-2 text-[12px]"
      ref={ref}
    >
      {loading ? (
        <>
          <Spinner />
          Loading earlier…
        </>
      ) : null}
    </div>
  );
}

// A row redrawn only when what it shows changed: its block's items (the same objects while unchanged) or its place.
const sameBlock = (a: Block, b: Block) => {
  if (a.type !== b.type) {
    return false;
  }
  if (a.type !== "work" || b.type !== "work") {
    return (a as { item: Item }).item === (b as { item: Item }).item;
  }
  return (
    a.id === b.id &&
    a.live === b.live &&
    a.start === b.start &&
    a.end === b.end &&
    a.items.length === b.items.length &&
    a.items.every((i, n) => i === b.items[n])
  );
};
interface RowProps {
  answered?: boolean;
  block: Block;
  followed?: boolean;
  target: string;
}
const BlockRow = memo(
  BlockView,
  (a: RowProps, b: RowProps) =>
    a.target === b.target &&
    a.answered === b.answered &&
    a.followed === b.followed &&
    sameBlock(a.block, b.block)
);

// The value given again while it reads the same as text: few and small (deliveries, waits), so cheap to compare.
function useSame<T>(value: T): T {
  const kept = useRef<{ text: string; value: T } | null>(null);
  const text = JSON.stringify(value);
  if (kept.current?.text !== text) {
    kept.current = { text, value };
  }
  return kept.current.value;
}

function BlockView({
  block,
  target,
  answered,
  followed,
}: {
  block: Block;
  target: string;
  answered?: boolean;
  followed?: boolean;
}) {
  switch (block.type) {
    case "user":
      return <Given item={block.item} />;
    case "answer":
      // Only Zero's ending: nothing to show (it's the task's state, in the sidebar).
      return block.item.kind.type === "agent" &&
        spoken(block.item.kind.text) ? (
        <Answer
          at={block.item.at}
          id={block.item.id}
          running={block.item.status === "running"}
          text={spoken(block.item.kind.text)}
        />
      ) : null;
    case "step":
      return <Step item={block.item} />;
    case "work":
      return (
        <Work
          answered={!!answered}
          block={block}
          followed={!!followed}
          target={target}
        />
      );
    default:
      break;
  }
}

function Given({ item }: { item: Item }) {
  if (item.kind.type !== "user") {
    return null;
  }
  const given = from(item.kind.text);
  // Zero's or another agent's message to the task: a line of the conversation, not the user's bubble.
  if (given) {
    // Zero's word about an ask (how a run ended, what was answered): a line each, as the Mac's rows.
    const about =
      given.from === "zero"
        ? notices(given.text).map((text) => ({ text, notice: askNotice(text) }))
        : [];
    if (about.some((a) => a.notice)) {
      return <Answered about={about} item={item} text={given.text} />;
    }
    // What zerod joined into one message, a row each, each with its own sender.
    const each = givenRows(given.from, given.text);
    return (
      <div className="flex scroll-my-24 flex-col gap-3" data-given id={item.id}>
        {withKeys(each, (part) => `${part.from}\n${part.text}`).map(
          ({ key, item: part }) => (
            <GivenRow from={part.from} key={key} text={part.text} />
          )
        )}
      </div>
    );
  }
  return <Bubble images={item.kind.images} item={item} text={item.kind.text} />;
}

// An outcome's words in its tone's colour.
const toneText = { red: "text-red", orange: "text-orange" };

// A followed thing's title: opening it where it has a link.
function GroupTitle({ title, url }: { title: string; url?: string }) {
  if (!url) {
    return (
      <span className="text-ink min-w-0 truncate font-medium">{title}</span>
    );
  }
  return (
    <Anchor
      className={`${wordLink} min-w-0 truncate`}
      href={url}
      title={`Open ${url}`}
    >
      {title}
    </Anchor>
  );
}

// Words Zero gave the task, not the user's (the Mac's GivenMessage): a worker's report to its lead, another task's
// message, Zero's own note. One quiet line: who it is from (its name opens that task) and its first line; a click opens
// the whole of it under, and closes it again. The report's closing note on how to reply (for the agent) stays out.
function GivenRow({ from: sender, text }: { from: string; text: string }) {
  const [open, setOpen] = useState(false);
  const flip = useCallback(() => setOpen((o) => !o), []);
  const board = useZero((s) => s.rows);
  const tasks = useZero((s) => s.tasks);
  const { zeros, report, went, known, named, line, rest, opens, icon } =
    givenParts(sender, text, board, tasks);
  const events = zeros && open ? followedEvents(report) : [];
  return (
    <div className={step}>
      <div className="flex min-w-0 items-start gap-2">
        <Icon className="size-3.5 shrink-0 translate-y-px" name={icon} />
        {went ? <span className="shrink-0">{went.says}</span> : null}
        {named ? (
          <Anchor
            className={`${hit} text-ink max-w-[360px] shrink-0 truncate font-medium max-md:max-w-[45%]`}
            href={`/t/${named.id}`}
            title={`Open ${named.name}`}
          >
            {named.name}
          </Anchor>
        ) : null}
        {!went && (
          <button
            aria-expanded={opens ? open : undefined}
            className="enabled:hover:text-ink relative flex min-w-0 flex-1 items-start gap-1.5 text-left transition-colors duration-150 before:absolute before:inset-x-0 before:-inset-y-2"
            disabled={!opens}
            onClick={flip}
            type="button"
          >
            {!(open && known) && (
              <span
                className={open ? "min-w-0 wrap-anywhere" : "min-w-0 truncate"}
              >
                {line}
              </span>
            )}
            {opens ? <Chevron className="mt-[3px]" open={open} /> : null}
          </button>
        )}
      </div>
      {open && opens && events.length > 0 && (
        // Events on what's followed as cards of their own (their text is written for the agent): a card a thing, its
        // short name and its title opening it, its events under it, each with its words and a link to it.
        <div className="flex flex-col gap-2 pl-[22px]">
          {events.map((group) => (
            <div
              className="bg-selected flex flex-col gap-2.5 rounded-[10px] p-3"
              key={group.topic}
            >
              <p className="flex min-w-0 items-baseline gap-2">
                <span className="shrink-0">{group.name}</span>
                {group.title ? (
                  <GroupTitle title={group.title} url={group.url} />
                ) : null}
              </p>
              {withKeys(
                group.events,
                (e) => `${e.summary}\n${e.body}\n${e.url ?? ""}`
              ).map(({ key, item: event }) => (
                <div className="flex flex-col gap-1" key={key}>
                  <p className="text-ink flex min-w-0 items-baseline gap-2">
                    <span className="bg-muted size-[5px] shrink-0 -translate-y-0.5 rounded-full" />
                    <span className="line-clamp-2 min-w-0 wrap-anywhere">
                      {event.summary}
                    </span>
                    {event.mine ? (
                      <span className="text-muted shrink-0">
                        Possibly yours
                      </span>
                    ) : null}
                    <span className="flex-1" />
                    {event.url ? (
                      <Anchor
                        className={`${wordLink} ${hit} shrink-0`}
                        href={event.url}
                        title={`Open ${event.url}`}
                      >
                        View
                      </Anchor>
                    ) : null}
                  </p>
                  {event.body ? (
                    <p className="line-clamp-6 pl-[13px] wrap-anywhere whitespace-pre-wrap">
                      {event.body}
                    </p>
                  ) : null}
                </div>
              ))}
            </div>
          ))}
        </div>
      )}
      {open && opens && !events.length && (
        <div className="prose-zero text-ink pl-[22px] text-[13.5px]">
          <Prose text={known ? report : rest} />
        </div>
      )}
    </div>
  );
}

// zerod's line for words from another machine's task (federation.rs agent_peer): "<task> on <machine>: …".
const SAYS_WHO = /^[^\n:]+ on [^\n:]+: /u;

// A given message's parts: who it's from and their task, its first line and the rest, and its icon.
function givenParts(
  sender: string,
  text: string,
  board: Parameters<typeof taskName>[1],
  tasks: Parameters<typeof taskName>[2]
) {
  const zeros = sender === "zero";
  const [report] = text.split("\n\n(It is session ");
  const reported = zeros ? null : worker(text);
  const went = zeros ? moved(text) : null;
  // Another task's message, not a worker's report (which says whose it is): the task's name.
  const known =
    zeros || text.startsWith("Worker ")
      ? ""
      : taskName(sender, board, tasks, "");
  let named: { name: string; id: string } | null = null;
  if (went) {
    named = { name: went.name, id: went.id };
  } else if (reported) {
    named = { name: reported.name, id: sender };
  } else if (known && !(sender.includes("@") && SAYS_WHO.test(text))) {
    // Another machine's task: zerod's line already says "<task> on <machine>: ", so no name before it.
    named = { name: known, id: sender };
  }
  const line = (reported?.says ?? text.split("\n")[0])
    .replaceAll("**", "")
    .replaceAll("`", "")
    .replace(TRAILING_COLON, "");
  const rest = report.includes("\n")
    ? report.slice(report.indexOf("\n")).trim()
    : "";
  const opens = !went && (!!rest || !!known);
  let icon: IconName = "robot";
  if (zeros) {
    icon = text.startsWith("Scheduled: ") ? "clock" : "circle-info";
  }
  return { zeros, report, went, known, named, line, rest, opens, icon };
}

// Zero's word about the user's answers: a line each, and Rewind to here (a turn it started may fail for good).
function Answered({
  item,
  text,
  about,
}: {
  item: Item;
  text: string;
  about: { text: string; notice: AskNotice | null }[];
}) {
  const turn = useContext(Turn);
  const rewinding = useContext(Rewinding);
  const rewind = rewinding ? () => rewinding(item.id) : undefined;
  return (
    <MessageRowMenu
      link={turn ? messageLink(turn.id, item.id) : undefined}
      rewind={rewind}
      text={text}
    >
      <div className="flex flex-col gap-1" id={item.id}>
        {withKeys(about, (a) => a.text).map(({ key, item: a }) =>
          a.notice ? (
            <AskLine at={item.at} key={key} notice={a.notice} />
          ) : (
            <p className="text-muted line-clamp-2 text-sm" key={key}>
              {a.text}
            </p>
          )
        )}
      </div>
    </MessageRowMenu>
  );
}

// What came of an ask, where its card was until it ended: its kind's icon, the command's first line (monospaced) or
// the question, what came of it and when, on one line of one height. A click opens what the run printed (the whole of
// it while Zero still holds the ask, else the last of it, as its agent got it).
// An answer given here, drawn as Zero's message about it will be, at the time it was given.
function Told({ ask }: { ask: Ask }) {
  const [at] = useState(Date.now);
  const notice = stagedNotice(ask);
  return notice ? (
    <div className="flex flex-col gap-1" data-told>
      <AskLine at={at} notice={notice} />
    </div>
  ) : null;
}

function AskLine({
  notice: given,
  at,
}: {
  notice: AskNotice;
  at?: number | null;
}) {
  const [open, setOpen] = useState(false);
  const flip = useCallback(() => setOpen((o) => !o), []);
  // An answer with files: its words on the line, its files as tiles under it (lib/tokens filesIn).
  const { outcome, output: words } = given;
  const { notice, paths } = useMemo(() => {
    const said = filesIn(outcome);
    const more = filesIn(words ?? "");
    return {
      notice: { ...given, outcome: said.text, output: more.text || null },
      paths: [...said.paths, ...more.paths],
    };
  }, [given, outcome, words]);
  const whole = useZero((s) =>
    notice.command ? s.asks.find((a) => a.id === notice.id)?.output : undefined
  );
  const output = whole?.trim()
    ? whole.replace(TRAILING_NEWLINES, "")
    : notice.output;
  return (
    <div className="text-muted flex flex-col gap-1.5 text-sm">
      <button
        aria-expanded={output ? open : undefined}
        className="enabled:hover:text-ink relative flex h-7 max-w-full items-center gap-2 self-start rounded-md text-left transition-colors duration-150 before:absolute before:-inset-x-2 before:-inset-y-1"
        disabled={!output}
        onClick={flip}
        type="button"
      >
        <Icon
          className="size-3.5 shrink-0"
          name={notice.command ? "terminal" : "circle-question"}
        />
        <span
          className={`min-w-0 truncate ${notice.command ? "font-mono text-[13px]" : ""}`}
          title={notice.name}
        >
          {notice.name}
        </span>
        <span
          className={`${notice.command ? "shrink-0" : "max-w-[50%] truncate"} ${notice.tone ? toneText[notice.tone] : ""}`}
        >
          · {notice.outcome}
        </span>
        {at ? (
          <time
            className="text-faint shrink-0 tabular-nums max-md:hidden"
            dateTime={new Date(at).toISOString()}
          >
            {stamp(at)}
          </time>
        ) : null}
        {output ? (
          <Icon
            className={`size-4 shrink-0 transition-transform duration-200 ease-out ${open ? "rotate-90" : ""}`}
            name="chevron-right"
          />
        ) : null}
      </button>
      {notice.by ? (
        <p className="text-faint pl-5.5 text-[13px] text-pretty wrap-anywhere">
          <Ticked text={notice.by} />
        </p>
      ) : null}
      {paths.length ? <AnswerFiles paths={paths} /> : null}
      {open && output ? (
        <figure aria-label={notice.command ? "Output" : undefined}>
          {/* Focusable, so a keyboard scrolls it too. */}
          <pre
            className={`border-stroke bg-sunk text-ink max-h-64 overflow-auto overscroll-contain rounded-xl border px-3 py-2 text-[13px] leading-normal ${notice.command ? "font-mono whitespace-pre" : "font-sans whitespace-pre-wrap"}`}
            // biome-ignore lint/a11y/noNoninteractiveTabindex: a scrolling output box takes keyboard focus so keys can scroll it (WCAG 2.1.1; Safari won't focus it alone); allowed by the user, 2026-12-04
            tabIndex={0}
          >
            {output}
          </pre>
        </figure>
      ) : null}
    </div>
  );
}

// The files that came with an answer, as a message's tiles: an image opens in the viewer.
function AnswerFiles({ paths }: { paths: string[] }) {
  const { tiles, viewer, tile } = useViewer("", paths);
  return (
    <div className="flex flex-wrap gap-1.5">
      {tiles.map((t) => (
        <Tile key={t.path} open={tile} tile={t} />
      ))}
      {viewer}
    </div>
  );
}

// A message's tiles, and the viewer its images open in: from a tile, or from an image's pill in its words.
function useViewer(text: string, images?: string[]) {
  const device = useContext(Machine);
  const tiles = useMemo(() => tilesOf(text, images ?? []), [text, images]);
  // The images a click opens and steps between (the Mac's `among`): not a video, not a file.
  const among = useMemo(
    () =>
      tiles
        .filter((t) => !t.video && kindOf(typeOf(nameOf(t.path))) === "Image")
        .map((t) => t.path),
    [tiles]
  );
  const [viewing, setViewing] = useState<string | null>(null);
  const shut = useCallback(() => setViewing(null), []);
  // An image's pill: the n-th attachment, n the pill's value.
  const pill = useCallback(
    (e: MouseEvent<HTMLButtonElement>) => {
      const path = images?.[Number(e.currentTarget.value) - 1];
      if (path && among.includes(path)) {
        setViewing(path);
      }
    },
    [images, among]
  );
  const tile = useCallback(
    (e: MouseEvent<HTMLButtonElement>) => setViewing(e.currentTarget.value),
    []
  );
  const viewer = viewing ? (
    <Suspense fallback={null}>
      <ImageViewer
        close={shut}
        device={device}
        index={Math.max(0, among.indexOf(viewing))}
        paths={among}
      />
    </Suspense>
  ) : null;
  return { tiles, viewer, pill, tile };
}

// The user's message: its images above its words, as on the Mac. While it is sent, `previews` are its images as this
// browser has them; zerod's copy brings their paths (`images`).
function Bubble({
  text,
  images,
  fresh,
  item,
}: {
  text: string;
  images?: string[];
  fresh?: boolean;
  item?: Item;
}) {
  const turn = useContext(Turn);
  const rewinding = useContext(Rewinding);
  const waits = useContext(Waits);
  const waiting = item ? (waits.waiting[item.id] ?? null) : null;
  const said = useContext(Deliveries)[item?.id ?? ""];
  const last = useContext(Last);
  // Its turn failed: said where the user sent it, with what Zero does next, unless the model never had it (said on
  // its row instead): one or the other, never both.
  const failed =
    item && !item.kind.type.startsWith("agent") ? waits.failed : null;
  const notAnswered =
    failed &&
    failed.id === item?.id &&
    !said?.some((p) => p.text.startsWith("The model never"))
      ? failed
      : null;
  const { tiles, viewer, pill, tile } = useViewer(text, images);
  const rewind = item && rewinding ? () => rewinding(item.id) : undefined;
  return (
    <MessageRowMenu
      link={item && turn ? messageLink(turn.id, item.id) : undefined}
      rewind={rewind}
      text={text}
    >
      <div
        className={`${fresh ? "arrive" : ""}group/message flex max-w-[calc(100%-80px)] flex-col items-end gap-2 self-end max-md:max-w-[85%]`}
        data-sending={fresh ? "" : undefined}
        data-user
        id={item?.id}
      >
        {tiles.length ? (
          <div className="flex flex-wrap justify-end gap-1.5">
            {tiles.map((t) => (
              <Tile key={t.path} open={tile} tile={t} />
            ))}
          </div>
        ) : null}
        {viewer}
        {text ? (
          // As an answer reads: links that open and code as code; each line of the user's own stays a line. Its loops
          // and slash commands as the user's tokens, filled as the Mac's.
          <div className="prose-zero bg-bubble [&_[data-token]]:bg-token-fill max-w-full rounded-2xl px-3.5 py-[9px] text-[14.5px] !leading-normal [overflow-wrap:anywhere] [&_[data-token]]:rounded-[5px] [&_[data-token]]:px-1 [&_[data-token]]:py-px [&_[data-token]]:!no-underline [&_a]:![text-decoration-style:solid] [&_li:not(:has(>p))]:whitespace-pre-wrap [&_p]:whitespace-pre-wrap">
            <OpenImage.Provider value={pill}>
              <Prose text={tokened(shownText(text))} yours />
            </OpenImage.Provider>
          </div>
        ) : null}
        {text ? (
          // Its row, 11 px under the words: Rewind, Copy and More, then when it was sent; a fault only when one
          // happens (never got, or held a while behind a step). On a phone the fault takes a line of its own.
          <div className="mt-[3px] flex min-h-7 max-w-full flex-wrap items-center justify-end md:h-4 md:min-h-0 md:flex-nowrap">
            <MessageActions rewind={rewind} text={text} />
            {item?.at !== null && item?.at !== undefined && (
              <Sent
                at={item.at}
                className="pl-1"
                dot={!!said}
                last={last === item.id}
              />
            )}
            <Fault said={said} turn={turn} waiting={waiting} />
          </div>
        ) : null}
        {notAnswered ? (
          <div
            className="mt-2 flex max-w-full flex-col items-end gap-0.5 text-right text-[12px] leading-4"
            role="alert"
          >
            <p className="flex items-start gap-[5px]">
              <Icon className="text-red mt-0.5 size-3" name="circle-xmark" />
              <span className="line-clamp-2 wrap-anywhere">
                Not answered: {notAnswered.what}
              </span>
            </p>
            {notAnswered.again ? (
              <p className="text-muted">{notAnswered.again}</p>
            ) : null}
          </div>
        ) : null}
      </div>
    </MessageRowMenu>
  );
}

// When a message was sent, on its row: shown with its actions (on hover, on focus, always under a finger), the
// conversation's last message's always. Its room is kept, so nothing moves as the pointer passes.
function Sent({
  at,
  last,
  className = "",
  dot,
}: {
  at: number;
  last: boolean;
  className?: string;
  dot?: boolean;
}) {
  const shown = last
    ? ""
    : "opacity-0 transition-opacity duration-150 group-hover/message:opacity-100 group-focus-within/message:opacity-100 group-has-data-popup-open/message:opacity-100 pointer-coarse:opacity-100";
  return (
    <time
      className={`text-muted shrink-0 text-[11.5px] tabular-nums ${shown} ${className}`}
      dateTime={new Date(at).toISOString()}
    >
      {stamp(at)}
      {dot ? <span className="whitespace-pre max-md:hidden"> · </span> : null}
    </time>
  );
}

// A message's own address: its task's page, which goes to it and lights it (#its item).
const messageLink = (task: string, item: string) =>
  `${location.origin}/t/${task}#${item}`;

// Held by its CLI behind what runs (ConversationView's DeliveryMark): for how long, behind what, and for a command,
// Stop it, so the model reads the message now. The turn goes on. Only once it is a fault: a message waits a moment
// behind a step as a matter of course, and the user wants no words under a message in the normal case.
const HELD_SAYS = 20_000;
function Queued({
  waiting,
  session,
  provider,
}: {
  waiting: Waiting;
  session: string;
  provider: string;
}) {
  const now = useNow(true);
  const [error, setError] = useState<string | null>(null);
  const seconds = (at: number) => Math.max(0, (now - at) / 1000);
  const item = waiting.command;
  const stop = useCallback(
    () =>
      zero
        .call("stopCommand", { session, item })
        .catch((e) => setError(`Zero couldn't stop it: ${errorText(e)}`)),
    [session, item]
  );
  if (now - waiting.written < HELD_SAYS && !error) {
    return null;
  }
  const words = `${took("Waiting", seconds(waiting.written), true)} in ${providerName[provider] ?? "the agent"}’s queue, behind ${waiting.behind}${waiting.since ? ` (${took("running", seconds(waiting.since), true)})` : ""}`;
  return (
    <span className="text-muted flex min-w-0 items-center gap-2 text-[11.5px] max-md:w-full max-md:justify-end">
      <span className="truncate tabular-nums" title={error ?? words}>
        <span className="whitespace-pre max-md:hidden"> · </span>
        {error ?? words}
      </span>
      {waiting.command ? (
        <button
          className={`${hit} hover:text-ink shrink-0 font-medium transition-colors duration-150`}
          onClick={stop}
          title="Stop this command so the model reads your message. The turn goes on."
          type="button"
        >
          Stop it
        </button>
      ) : null}
    </span>
  );
}

// A message's fault, when it has one: held behind a step in the CLI's queue, else what came of it.
function Fault({
  waiting,
  turn,
  said,
}: {
  waiting: Waiting | null;
  turn: Task | null;
  said: Said[] | undefined;
}) {
  if (waiting && turn) {
    return (
      <Queued provider={turn.provider} session={turn.id} waiting={waiting} />
    );
  }
  return said ? <Delivered said={said} /> : null;
}

// Where a piece of the line opens: its pad, or the item it names.
function saidHref(part: Said) {
  if (part.pad) {
    return zeroHref(part.pad);
  }
  return part.item ? `#${part.item}` : null;
}

// Once the model has it, or never got it: one line, each count of what the task wrote through Zero opening it.
function Delivered({ said }: { said: Said[] }) {
  return (
    <span
      className="text-muted min-w-0 truncate text-[11.5px] tabular-nums max-md:w-full max-md:text-right"
      title={said.map((p) => p.text).join("")}
    >
      {withKeys(said, (p) => p.text).map(({ key, item: part }) => {
        const href = saidHref(part);
        if (!href) {
          return <Fragment key={key}>{part.text}</Fragment>;
        }
        return (
          <Anchor
            className="hover:text-ink font-medium underline decoration-dashed underline-offset-[3px] transition-colors duration-150"
            href={href}
            key={key}
          >
            {part.text}
          </Anchor>
        );
      })}
    </span>
  );
}

// A message's attachment: a file that isn't an image or a video by its name, no picture (no size: zerod gives none);
// a video by its first frame under a play mark, opening nothing here (the web can't play it); an image, opening.
function Tile({
  tile,
  open,
}: {
  tile: TileOf;
  open: (e: MouseEvent<HTMLButtonElement>) => void;
}) {
  const kind = tile.video ? "Video" : kindOf(typeOf(nameOf(tile.path)));
  if (kind === "File") {
    return (
      <span className="h-[72px] w-[184px]">
        <FileTile name={nameOf(tile.path)} />
      </span>
    );
  }
  return (
    <Picture
      open={kind === "Image" ? open : undefined}
      path={tile.path}
      video={kind === "Video"}
    />
  );
}

// 200 px high and up to 1.6 times as wide, as the Mac draws a message's image; its square keeps the place until it
// comes. A video shows its first frame under a play mark. `open`: a click opens it in the viewer.
function Picture({
  path,
  open,
  video,
}: {
  path: string;
  open?: (e: MouseEvent<HTMLButtonElement>) => void;
  video?: boolean;
}) {
  const device = useContext(Machine);
  const [shown, setShown] = useState(
    () => zero.seen.get(`${MESSAGE_SIDE} ${path}`) || null
  );
  const [failed, setFailed] = useState(false);
  // From the preview it was sent with, until zerod's JPEG comes (a HEIC or TIFF this browser can't draw, it can).
  useEffect(() => {
    if (!zero.seen.get(`${MESSAGE_SIDE} ${path}`)?.startsWith("data:")) {
      zero
        .image(path, MESSAGE_SIDE, device)
        .then(setShown, () => setFailed(true));
    }
  }, [path, device]);
  const name = nameOf(path);
  const size = useMemo(() => (shown ? pictureSize(shown) : undefined), [shown]);
  const tile = shown ? (
    <img
      alt={name}
      className="border-stroke block h-[200px] w-auto max-w-[320px] rounded-[10px] border object-cover"
      height={size?.height}
      src={shown}
      width={size?.width}
    />
  ) : (
    // Said in its box when it can't be read, as a pad's image is.
    <span
      aria-label={failed ? `${name} can't be shown` : name}
      className="border-stroke bg-selected text-muted flex size-[200px] flex-col items-center justify-center gap-2 rounded-[10px] border px-3 text-center text-[13px]"
      role="img"
    >
      {failed && !video ? (
        <>
          <Icon className="size-[18px]" name="image" />
          Zero can't show this image
        </>
      ) : null}
    </span>
  );
  if (video) {
    return (
      <span className="relative" title={name}>
        {tile}
        <PlayMark />
      </span>
    );
  }
  if (!(open && shown)) {
    return tile;
  }
  return (
    <button
      aria-label={`Open ${name}`}
      className="cursor-zoom-in rounded-[10px]"
      onClick={open}
      onFocus={loadViewer}
      onPointerEnter={loadViewer}
      title={name}
      type="button"
      value={path}
    >
      {tile}
    </button>
  );
}

// The page's scroll moved by `by` px to keep what's read in place; never written for no move, as any write cancels a
// smooth scroll under way (a message's slide to the top, the way down, the rail's jump).
function nudge(el: HTMLElement, by: number) {
  if (Math.abs(by) >= 0.5) {
    el.scrollTop += by;
  }
}

const unwatched = () => () => undefined;
const unread = () => 0;
// The words of an answer as far as they're read out (the Mac's StreamingText): each run the clock passed fades in,
// linearly, over 700 ms; nothing moves, blurs or scales. The blocks read before stay as drawn: only those still fading
// in are drawn again on a tick, the last one with its open marks closed (streaming).
function Reading({ readout, text }: { readout: Readout; text: string }) {
  const shown = text.slice(0, readout.read);
  const starts = blockStarts(shown);
  const first = readout.runs[0]?.at ?? Number.POSITIVE_INFINITY;
  const runs = readout.runs.map((r) => ({
    at: r.at,
    alpha: readout.alpha(r.at),
  }));
  return starts.map((start, n) => {
    const end = starts[n + 1] ?? shown.length;
    const words = shown.slice(start, end);
    return (
      <Prose
        fade={end > first ? { from: start, runs } : undefined}
        key={start}
        text={n === starts.length - 1 ? streaming(words) : words}
      />
    );
  });
}

// Its time under it once written and read out; the line is kept while it streams, so nothing moves when the time
// comes. `read`: the item it is (for its read-out) when it isn't given an `id` of its own. `room`: the time's line
// kept under words still being written, so nothing moves as they become the answer.
function Answer({
  id,
  read,
  text,
  running,
  at,
  room,
}: {
  id?: string;
  read?: string;
  text: string;
  running: boolean;
  at?: number | null;
  room?: boolean;
}) {
  const turn = useContext(Turn);
  const last = useContext(Last);
  const readout = useContext(Played)?.readout(read ?? id ?? "");
  useSyncExternalStore(
    readout?.subscribe ?? unwatched,
    readout?.snapshot ?? unread
  );
  // Read out while it's being read, or still growing; whole, plain Markdown again.
  const reading = readout && (!readout.done || running) ? readout : null;
  const stamped = !(reading || running);
  // Its row at the right under an answer that runs right to left, whose words start there.
  const atEnd = rightToLeft(text);
  return (
    <MessageRowMenu
      link={id && turn ? messageLink(turn.id, id) : undefined}
      text={text}
    >
      <div
        className="group/message -mx-2 flex scroll-my-24 flex-col gap-2 rounded-lg px-2"
        data-answer
        id={id}
      >
        <div className="prose-zero text-[14.5px] [&_a]:![text-decoration-style:solid]">
          {reading ? (
            <Reading readout={reading} text={text} />
          ) : (
            <Prose text={running ? streaming(text) : text} />
          )}
        </div>
        {(room || (at !== null && at !== undefined)) && (
          // Kept while it streams, so nothing moves when the time comes.
          <div
            className={`mt-[3px] flex h-7 min-w-0 items-center md:h-4 ${atEnd ? "flex-row-reverse" : ""}`}
          >
            {stamped && at !== null && at !== undefined && (
              <Sent
                at={at}
                className={atEnd ? "pl-1" : "pr-1"}
                last={last === id}
              />
            )}
            {stamped && <MessageActions text={text} />}
          </div>
        )}
      </div>
    </MessageRowMenu>
  );
}

// A table the agent handed to Zero (`zero table`), as the Mac's TableCard: the headings in the shell's strip, rows on
// the panel with a hairline between, bled out so its words line up with the page's. A cell that is a state reads as
// the board's pill, a risk as its grade (the gaps behind it on hover), the rest as words with their links and code.
const risks = { low: "text-green", medium: "text-orange", high: "text-red" };
// A cell as its column reads it: a merge risk's pill, a state's, a dash for nothing, else its words.
function TableCell({ cell }: { cell: Cell }) {
  if (cell.type === "risk") {
    return (
      <span
        className={`inline-flex h-[22px] items-center gap-1.5 rounded-full bg-current/12 pr-2 pl-2 text-[12px] font-medium ${risks[cell.level]}`}
        title={cell.gaps || undefined}
      >
        <span className="size-[7px] rounded-full bg-current" />
        <span className="text-ink">
          {cell.level[0].toUpperCase() + cell.level.slice(1)}
        </span>
      </span>
    );
  }
  if (cell.type === "state") {
    return <StatePill state={cell.state as BoardState} />;
  }
  if (cell.type === "empty") {
    return <span className="text-faint">–</span>;
  }
  return (
    <div className="prose-zero [&_a]:![text-decoration-style:solid]">
      <Prose text={cell.text} />
    </div>
  );
}
function Table({
  title,
  columns,
  rows: tableRows,
}: {
  title: string;
  columns: string[];
  rows: string[][];
}) {
  // Every column shares the width alike; under what they need, the table scrolls sideways.
  const grid = {
    gridTemplateColumns: `repeat(${Math.max(columns.length, 1)}, minmax(96px, 1fr))`,
  };
  return (
    <div className="flex flex-col gap-2">
      {title ? <p className="pb-0.5 text-sm font-semibold">{title}</p> : null}
      <div className="bg-raised -mx-4 overflow-x-auto rounded-xl p-0.5">
        <div className="min-w-fit">
          <div
            className="grid gap-4 px-4 py-[7px] text-[12px] leading-4 font-medium tracking-[-0.2px]"
            style={grid}
          >
            {withKeys(columns).map(({ key, item: c }) => (
              <span key={key}>{c}</span>
            ))}
          </div>
          <div className="bg-composer rounded-[10px]">
            {tableRows.length === 0 && (
              <p className="text-muted py-4 text-center text-sm">
                Nothing in it
              </p>
            )}
            {withKeys(tableRows, (row) => row.join("\t")).map(
              ({ key, item: row }, r) => (
                <div
                  className={`grid items-start gap-4 px-4 py-2.5 text-sm ${r ? "border-stroke border-t" : ""}`}
                  key={key}
                  style={grid}
                >
                  {withKeys(row).map(({ key: cellKey, item: text }, c) => (
                    <div className="min-w-0" key={cellKey}>
                      <TableCell cell={tableCell(text, columns[c] ?? "")} />
                    </div>
                  ))}
                </div>
              )
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

// A note zerod wrote ("Following …", "Interrupted"): its mark on the first line, however many lines it runs to.
function Notice({ text, running }: { text: string; running?: boolean }) {
  return (
    <p
      className="text-muted flex items-start gap-1.5 text-[12px] leading-4 wrap-anywhere"
      data-given
    >
      {running ? (
        <span className="mt-px flex size-3.5 shrink-0 items-center justify-center">
          <Spinner />
        </span>
      ) : (
        <Icon className="mt-px size-3.5 shrink-0" name="circle-info" />
      )}
      <span className="min-w-0">
        <Linked text={text} />
      </span>
    </p>
  );
}

function Step({ item }: { item: Item }) {
  const { kind } = item;
  if (kind.type === "table") {
    return <Table columns={kind.columns} rows={kind.rows} title={kind.title} />;
  }
  return kind.type === "notice" ? (
    <Notice running={item.status === "running"} text={kind.text} />
  ) : null;
}

// A turn's work under one line: "Worked for 8m", opened for its steps; while live, its latest words and step show.
// Opened by itself when the words gone to are among its steps.
function Work({
  block,
  target,
  answered,
  followed,
}: {
  block: Extract<Block, { type: "work" }>;
  target: string;
  answered: boolean;
  followed: boolean;
}) {
  const holds = !!target && block.items.some((i) => i.id === target);
  const [open, setOpen] = useState(holds);
  const flip = useCallback(() => setOpen((o) => !o), []);
  useEffect(() => {
    if (holds) {
      setOpen(true);
    }
  }, [holds]);
  // A message after it: the page moves for it anyway, so the turn folds (only the user's click opens it).
  const was = useRef(followed);
  useEffect(() => {
    if (followed && !was.current && !block.live) {
      setOpen(false);
    }
    was.current = followed;
  }, [followed, block.live]);
  const now = useNow(block.live);
  const steps = block.items;
  const advisor = useAdvisor();
  // How many times it asked its advisor and had an answer: a failed call isn't advice.
  const consulted = steps.filter(
    (i) =>
      i.kind.type === "tool" && isAdvisor(i.kind.name) && i.status !== "failed"
  ).length;
  const last = steps.at(-1);
  // Steps of substance: reading, running, editing. Thought alone isn't work, nor its words.
  const worked = steps.some(
    (i) => i.kind.type !== "reasoning" && i.kind.type !== "agent"
  );
  const label = workLabel(block, worked, now);
  // Where it is: its latest step on one line of fixed height whatever its kind; under it "Thinking…", its place
  // always kept and shown only between steps. A step starting or ending changes words, never the height.
  const writing =
    block.live && last?.kind.type === "agent" && !!spoken(last.kind.text);
  // Its words still the last thing a moment and a half after they started (an answer, not a note between steps, which
  // a step follows at once): its notes fold away and the answer reads on from the heading. A step after all: back.
  const playback = useContext(Played);
  const words = writing ? last?.id : undefined;
  const [answering, setAnswering] = useState(false);
  useEffect(() => {
    if (!words) {
      setAnswering(false);
      return;
    }
    const later = setTimeout(() => {
      if (!playback?.held) {
        setAnswering(true);
      }
    }, 1500);
    return () => clearTimeout(later);
  }, [words, playback]);
  // Folded, what it has said shows (and a failure, as said), not its steps: while it works, until its answer comes;
  // over, when it ended with no answer to stand in for them (the Mac's showsNotes).
  const notes =
    open || (!block.live && answered)
      ? []
      : steps.filter(
          (i) =>
            (!(answering && block.live) || i === last) &&
            ((i.kind.type === "agent" && spoken(i.kind.text)) ||
              (i.kind.type === "notice" && i.kind.error))
        );
  const latest =
    block.live &&
    !open &&
    !writing &&
    last &&
    !(last.kind.type === "notice" && last.kind.error)
      ? last
      : null;

  const stepsTitle = open ? "Hide the steps" : "Show every step";
  return (
    <div className="flex flex-col gap-2.5" data-work>
      <button
        aria-expanded={open}
        className="text-muted enabled:hover:text-ink relative flex h-5 items-center gap-1.5 self-start rounded-md text-sm tabular-nums transition-colors duration-150 before:absolute before:-inset-x-2 before:-inset-y-2"
        disabled={!steps.length}
        onClick={flip}
        // About to open: its diffs' code view read now, so they draw at once.
        onFocus={readAhead}
        onPointerEnter={readAhead}
        title={steps.length ? stepsTitle : undefined}
        type="button"
      >
        {label ?? <Thinking />}
        {/* Its advisor asked: said on the line itself, folded or not. Its pill reaches past the line, not taller. */}
        {consulted > 0 && (
          <span className="bg-selected text-ink/75 -my-[3px] flex items-center gap-1 rounded-full px-[7px] py-[3px] text-[12px] leading-4">
            <Icon className="size-3" name="graduation-cap" />
            Asked {advisor}
            {consulted > 1 && ` ${consulted}×`}
          </span>
        )}
        {steps.length > 0 && <Chevron open={open} />}
      </button>
      {open && steps.length > 0 && (
        <ol className="flex flex-col gap-3 pt-1">
          {steps.map((item, n) => (
            <li className="-mx-2 rounded-lg px-2" id={item.id} key={item.id}>
              <StepLine
                item={item}
                until={steps[n + 1]?.at ?? (block.live ? undefined : block.end)}
              />
            </li>
          ))}
        </ol>
      )}
      {notes.map((item, n) => (
        <div className={n ? "" : "pt-1"} key={item.id}>
          {writing && item === last && item.kind.type === "agent" ? (
            // The words being written: as tall as the answer they become, its time's line there already.
            <Answer read={item.id} room running text={spoken(item.kind.text)} />
          ) : (
            <StepLine item={item} />
          )}
        </div>
      ))}
      {latest ? (
        <div className="flex h-[22px] items-center">
          <OneLine item={latest} />
        </div>
      ) : null}
      {block.live && !open && !writing && worked && (
        <Thinking hidden={last?.status === "running"} />
      )}
    </div>
  );
}

// The task's advisor as people say it ("Fable"): what its steps say they asked.
// The turn's line: how long it worked or thought, or how long it has worked so far; none while it only thinks.
function workLabel(
  block: Extract<Block, { type: "work" }>,
  worked: boolean,
  now: number
) {
  const last = block.items.at(-1);
  const since = (end?: number | null) =>
    block.start && end ? (end - block.start) / 1000 : undefined;
  // Answering with no steps, its words streaming in: the heading it ends with already.
  if (block.live && !worked && last?.kind.type === "agent") {
    return took("Thought", since(last.at));
  }
  if (block.live) {
    return worked ? took("Working", since(now), true) : null;
  }
  return took(worked ? "Worked" : "Thought", since(block.end));
}

function useAdvisor() {
  const advisor = useContext(Turn)?.advisor;
  return advisor ? readable(advisor) : "its advisor";
}

// A step's row (the Mac's StepRow): the row itself the button, its chevron right after its words, shown on hover or
// while open (its place kept, so nothing shifts).
function StepRow({
  open,
  setOpen,
  opens,
  children,
}: {
  open: boolean;
  setOpen: (open: boolean) => void;
  opens: boolean;
  children: ReactNode;
}) {
  const flip = useCallback(() => setOpen(!open), [setOpen, open]);
  return (
    <div className="group/step relative flex w-full min-w-0 items-start gap-2 text-left">
      {children}
      {opens ? (
        <button
          aria-expanded={open}
          aria-label={open ? "Hide it" : "Show all of it"}
          className="hover:text-ink flex h-4 shrink-0 items-center transition-colors duration-150 before:absolute before:inset-x-0 before:-inset-y-1.5"
          onClick={flip}
          type="button"
        >
          <Chevron
            className={
              open
                ? ""
                : "opacity-0 group-focus-within/step:opacity-100 group-hover/step:opacity-100 pointer-coarse:opacity-100"
            }
            open={open}
          />
        </button>
      ) : null}
    </div>
  );
}

// A tool's step (the Mac's ToolCard): its name as people say it and its arguments' values on one line, a web page it
// is about as a link that opens it; opened, each argument by its name with its whole value, in a box beneath it.
function ToolStep({ item }: { item: Item }) {
  const [open, setOpen] = useState(false);
  if (item.kind.type !== "tool") {
    return null;
  }
  const { name, detail } = item.kind;
  const link = toolLink(detail);
  const words = (
    <span className="text-faint min-w-0 truncate">{toolDetail(detail)}</span>
  );
  return (
    <div className={step}>
      <StepRow open={open} opens={!!detail} setOpen={setOpen}>
        <Mark status={item.status} />
        <span className="shrink-0 font-medium">{toolName(name)}</span>
        {link ? (
          // Above the row's own click: it's there to be opened.
          <Anchor
            className="text-faint relative z-10 min-w-0 truncate hover:underline"
            href={link}
            title={link}
          >
            {toolDetail(detail)}
          </Anchor>
        ) : (
          words
        )}
      </StepRow>
      {open && detail ? (
        <dl className="border-stroke bg-sunk flex flex-col gap-2.5 rounded-lg border px-3 py-2.5">
          {toolArgs(detail).map((arg) => (
            <div className="flex flex-col gap-[3px]" key={arg.key}>
              {arg.key ? (
                <dt className="text-faint text-xs font-medium">{arg.key}</dt>
              ) : null}
              <dd className="font-mono text-[11.5px] leading-[1.45] wrap-anywhere whitespace-pre-wrap">
                {arg.value}
              </dd>
            </div>
          ))}
        </dl>
      ) : null}
    </div>
  );
}

// Its advisor asked (the Mac's AdvisorCard): the advisor's mark for its tick, "Asked Fable", and what the agent took
// from the advice (the advice itself is the agent's alone; an older advisor's plain words are said as its own).
function AdvisorStep({ item }: { item: Item }) {
  const [open, setOpen] = useState(false);
  const advisor = useAdvisor();
  if (item.kind.type !== "tool") {
    return null;
  }
  const { name, detail } = item.kind;
  return (
    <div className={step}>
      <StepRow
        open={open}
        opens={!!detail && item.status !== "failed"}
        setOpen={setOpen}
      >
        <Mark icon="graduation-cap" status={item.status} />
        <span className="shrink-0 font-medium">Asked {advisor}</span>
        <span className="text-faint min-w-0 truncate">{detail}</span>
      </StepRow>
      {open && detail ? (
        <div className="border-stroke bg-sunk flex flex-col gap-[3px] rounded-lg border px-3 py-2.5">
          <p className="text-faint text-xs font-medium">
            {name === "advisor-took"
              ? "What it took from the advice"
              : "The advice"}
          </p>
          <p className="text-[12.5px] leading-[1.45] wrap-anywhere whitespace-pre-wrap">
            {detail}
          </p>
        </div>
      ) : null}
    </div>
  );
}

// A step as one line, for the live turn's latest: its state's mark and what it is, cut to the line.
function OneLine({ item }: { item: Item }) {
  const words = stepWords(item);
  const advisor = useAdvisor();
  const consulting = item.kind.type === "tool" && isAdvisor(item.kind.name);
  const consultIcon = consulting ? "graduation-cap" : undefined;
  return (
    <p className="text-muted flex min-w-0 items-center gap-2 text-[12px] leading-4">
      <Mark
        icon={item.kind.type === "reasoning" ? "brain" : consultIcon}
        status={item.status}
      />
      <span className={`min-w-0 truncate ${words.mono ? "font-mono" : ""}`}>
        {words.strong ? (
          <span className="font-medium">
            {consulting ? `Asked ${advisor}` : words.strong}{" "}
          </span>
        ) : null}
        <span className={words.strong ? "text-faint" : ""}>{words.text}</span>
      </span>
    </p>
  );
}

// A thought as a step's row (the Mac's ReasoningRow): "Thought for 4s" and its first line; opened, all of it under.
// The latest of a turn still going counts on.
function Thought({
  text,
  at,
  until,
}: {
  text: string;
  at?: number | null;
  until?: number;
}) {
  const [open, setOpen] = useState(false);
  const flip = useCallback(() => setOpen((o) => !o), []);
  const counting = at !== null && at !== undefined && until === undefined;
  const now = useNow(counting);
  const label = took(
    "Thought",
    at === null || at === undefined ? undefined : ((until ?? now) - at) / 1000,
    counting
  );
  return (
    <div className={step}>
      <button
        aria-expanded={open}
        className="group/step hover:text-ink relative flex w-full min-w-0 items-start gap-2 text-left transition-colors duration-150 before:absolute before:inset-x-0 before:-inset-y-1.5"
        onClick={flip}
        type="button"
      >
        <Mark icon="brain" status="done" />
        <span className="shrink-0 font-medium tabular-nums">{label}</span>
        {!open && (
          <span className="text-faint min-w-0 truncate">
            {text.split("\n").find((l) => l.trim()) ?? ""}
          </span>
        )}
        <Chevron
          className={`mt-[3px] ${open ? "" : "opacity-0 group-hover/step:opacity-100 group-focus-visible/step:opacity-100 pointer-coarse:opacity-100"}`}
          open={open}
        />
      </button>
      {open ? (
        <p className="pl-[22px] wrap-anywhere whitespace-pre-wrap">{text}</p>
      ) : null}
    </div>
  );
}

function StepLine({ item, until }: { item: Item; until?: number }) {
  const { kind } = item;
  const turn = useContext(Turn);
  // Read only by a step that could have asked: the others never redraw with the asks.
  const asking =
    kind.type === "command" && ZERO_RUN_ASK_APPROVE.test(kind.command);
  const asks = useZero((s) => (asking ? s.asks : null));
  const asked =
    asks && turn
      ? askOf(
          item,
          asks.filter(
            (a) =>
              askTask(a) === turn.id &&
              !a.request &&
              a.kind !== "note" &&
              a.kind !== "message"
          )
        )
      : null;
  const running = item.status === "running";
  switch (kind.type) {
    case "agent":
      return (
        <Answer read={item.id} running={running} text={spoken(kind.text)} />
      );
    case "reasoning":
      return <Thought at={item.at} text={kind.text} until={until} />;
    case "plan":
      return (
        <pre className="border-stroke bg-composer text-ink rounded-xl border p-3 font-mono text-[12px] leading-normal wrap-anywhere whitespace-pre-wrap">
          {kind.text}
        </pre>
      );
    case "command":
      return asked ? <AskedStep asked={asked} /> : <CommandStep item={item} />;
    case "tool":
      return isAdvisor(kind.name) ? (
        <AdvisorStep item={item} />
      ) : (
        <ToolStep item={item} />
      );
    case "fileChange":
      return <ChangeStep changes={kind.changes} status={item.status} />;
    case "notice":
      return kind.error ? (
        <Callout text={kind.text} />
      ) : (
        <Notice running={running} text={kind.text} />
      );
    default:
      return null;
  }
}

// A command's step (the Mac's CommandCard): what it does (the agent's words, where it gave them) with the command
// after it, quieter; without them, the command's line that says something. Running, how long it has been, and after
// 3 s the latest line it printed in the command's place, on the row's one line. Failed, its exit code. Opened, the
// command whole and what it printed in a box that scrolls past 300 px.
// ponytail: the UI family's icons stand in for the Mac's pixel family (px-robot-plus, px-ticket, …), which the web
// doesn't carry yet; one map to swap when it does.
const did = {
  spawn: "robot",
  send: "paper-plane",
  note: "pen",
  issue: "hashtag",
  later: "bookmark",
  follow: "eye",
  watch: "eye",
  done: "circle-check",
  blocked: "ban",
} as const;
// The agent asking the user through Zero: that ask in the step's place, as the Mac's ("Asked to run … · ran").
function AskedStep({ asked }: { asked: Ask }) {
  const state = askState(asked);
  const run = asked.kind === "run";
  const what = run ? (asked.command ?? asked.title) : askTitle(asked);
  return (
    <p className="text-muted flex items-center gap-2 text-[12px] leading-4">
      <Icon
        className="size-3.5 shrink-0"
        name={run ? "terminal" : "circle-question"}
      />
      <span className="shrink-0 font-medium">
        {run ? "Asked to run" : "Asked"}
      </span>
      <span
        className={`min-w-0 truncate ${run && asked.command ? "font-mono" : ""}`}
        title={what}
      >
        {run && asked.command ? (
          what.split("\n")[0]
        ) : (
          <Linked text={what.split("\n")[0]} />
        )}
      </span>
      <span className={`shrink-0 ${state.tone ? toneText[state.tone] : ""}`}>
        · {state.words}
      </span>
    </p>
  );
}

function CommandStep({ item }: { item: Item }) {
  const [open, setOpen] = useState(false);
  const flip = useCallback(() => setOpen((o) => !o), []);
  const [copied, copyText] = useCopied();
  const running = item.status === "running";
  const now = useNow(running);
  // What Copy takes: the output, else the command.
  const copying =
    item.kind.type === "command" ? item.kind.output || item.kind.command : "";
  const copy = useCallback(() => copyText(copying), [copyText, copying]);
  if (item.kind.type !== "command") {
    return null;
  }
  const { command, output, exitCode, description = "" } = item.kind;
  const ran = running && item.at ? (now - item.at) / 1000 : null;
  const opens = !!output || !!description || command.includes("\n");
  const named = item.status === "done" && !exitCode ? zeroStep(command) : null;
  return (
    <div className={step}>
      <button
        aria-expanded={opens ? open : undefined}
        className={stepButton}
        disabled={!opens}
        onClick={flip}
        type="button"
      >
        {named ? (
          <NamedStep named={named} />
        ) : (
          <CommandLine
            command={command}
            description={description}
            latest={lastLine(output, ran)}
            status={item.status}
          />
        )}
        {opens ? (
          <Chevron
            className={
              open
                ? ""
                : "opacity-0 group-hover/step:opacity-100 group-focus-visible/step:opacity-100 pointer-coarse:opacity-100"
            }
            open={open}
          />
        ) : null}
        <span className="flex-1" />
        {!!exitCode && (
          <span className="text-red shrink-0 text-xs">
            ran, exited {exitCode}
          </span>
        )}
        {ran !== null && ran !== undefined && (
          <span className="text-faint shrink-0 text-xs tabular-nums">
            {lasted(ran)}
          </span>
        )}
      </button>
      {open && opens ? (
        <CommandOutput
          command={command}
          copied={copied}
          copy={copy}
          output={output}
        />
      ) : null}
    </div>
  );
}

// Running 3 s or more: the last line it printed, in place of the command.
function lastLine(output: string, ran: number | null) {
  if (ran === null || ran === undefined || ran < 3) {
    return;
  }
  return output
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean)
    .at(-1);
}

// An agent's own `zero` step, once it went through: named for what it did.
function NamedStep({
  named,
}: {
  named: NonNullable<ReturnType<typeof zeroStep>>;
}) {
  return (
    <>
      <span className="flex h-4 w-3.5 shrink-0 items-center justify-center">
        <Icon className="size-3.5" name={did[named.did]} />
      </span>
      <span className="shrink-0">{named.words}</span>
      {named.detail ? (
        <span className="text-faint min-w-0 truncate">{named.detail}</span>
      ) : null}
    </>
  );
}

// A command's line: its mark, what it's for, and the command (or the last line it printed).
function CommandLine({
  command,
  description,
  latest,
  status,
}: {
  command: string;
  description: string;
  latest?: string;
  status: Item["status"];
}) {
  return (
    <>
      <Mark status={status} />
      {description ? (
        <span className="max-w-[60%] shrink-0 truncate">{description}</span>
      ) : null}
      <span
        className={`min-w-0 truncate font-mono ${description || latest ? "text-faint" : ""}`}
        title={command}
      >
        {description || latest ? (
          (latest ?? commandLine(command))
        ) : (
          <>
            <span className="text-faint">$ </span>
            {commandLine(command)}
          </>
        )}
      </span>
    </>
  );
}

// A command opened: the whole of it, how many lines it printed, Copy, and what it printed.
function CommandOutput({
  command,
  output,
  copied,
  copy,
}: {
  command: string;
  output: string;
  copied: boolean;
  copy: () => void;
}) {
  const lines = output.replace(TRAILING_NEWLINE, "").split("\n").length;
  const copyWhat = output ? "Copy the output" : "Copy the command";
  return (
    <div className="border-stroke bg-sunk ml-[22px] overflow-hidden rounded-[10px] border">
      <div className="flex items-start gap-2 py-1.5 pr-1.5 pl-3">
        <pre className="text-ink min-w-0 flex-1 py-0.5 font-mono text-[11.5px] leading-normal wrap-anywhere whitespace-pre-wrap">
          <span className="text-faint">$ </span>
          {command}
        </pre>
        {output ? (
          <span className="text-faint shrink-0 py-0.5 text-xs tabular-nums">
            {lines === 1 ? "1 line" : `${lines} lines`}
          </span>
        ) : null}
        <button
          aria-label={copied ? "Copied" : copyWhat}
          className={`${hit} text-muted hover:bg-hover hover:text-ink flex size-[22px] shrink-0 items-center justify-center rounded-md transition-colors duration-150`}
          onClick={copy}
          title={copyWhat}
          type="button"
        >
          <Icon className="size-[13px]" name={copied ? "check" : "copy"} />
        </button>
      </div>
      {output ? (
        <figure aria-label="Output">
          {/* Focusable, so a keyboard scrolls it too. */}
          <pre
            className="border-stroke text-muted max-h-[300px] overflow-auto overscroll-contain border-t px-3 py-2.5 font-mono text-[11.5px] leading-[1.45] whitespace-pre"
            // biome-ignore lint/a11y/noNoninteractiveTabindex: a scrolling output box takes keyboard focus so keys can scroll it (WCAG 2.1.1; Safari won't focus it alone); allowed by the user, 2026-12-04
            tabIndex={0}
          >
            {output.replace(TRAILING_NEWLINE, "")}
          </pre>
        </figure>
      ) : null}
    </div>
  );
}

function useNow(ticking: boolean) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!ticking) {
      return;
    }
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [ticking]);
  return ticking ? now : Date.now();
}

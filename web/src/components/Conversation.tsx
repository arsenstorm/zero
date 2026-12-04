import { useRouterState } from "@tanstack/react-router";
import { Icon } from "./ui/icon";
import { createContext, Fragment, lazy, Suspense, useContext, useEffect, useLayoutEffect, useRef, useState } from "react";
import remend from "remend";
import { type AskNotice, askNotice, askOf, askState, type Block, blocks, from, notices, spoken, stamp, took } from "../lib/timeline";
import { type Held as Waiting, held } from "../lib/message";
import { providerName } from "../lib/models";
import { type Choice, type Rewound, yours } from "../lib/rewind";
import { MessageActions, MessageRowMenu } from "./MessageMenu";
import { askTask, errorText, type Conversation as Held, type Item, MESSAGE_SIDE, type Sending, useZero, zero } from "../lib/zero";
import { ChangeStep, Folder } from "../files/ChangeStep";
import { Linked, Prose } from "./Prose";
import { MessageRail } from "./MessageRail";
import { looking } from "../lib/notify";
import { hit } from "./ui/look";
import { keys, pressed } from "../lib/keys";

// Another Mac's task: that Mac's key, which its pictures are fetched from.
const Machine = createContext<string | null | undefined>(undefined);
// The task's items, for what a message the CLI holds waits behind (Queued).
const Turn = createContext<Held | null>(null);
// Going back to a message of yours: the one picked (its bar under it) and how to pick one.
const Rewinding = createContext<((id: string) => void) | null>(null);
const RewindBar = lazy(() => import("./Rewind"));
// What the page does with a rewind done: the message back in its composer, a branch opened (t.$id.tsx).
export type Rewinds = { rewound: (back: Rewound, choice: Choice) => void; branched: (back: Rewound) => void; cancelled: () => void };

export function Conversation({ conversation, sending, rewinds }: { conversation: Held; sending: Sending[]; rewinds?: Rewinds }) {
  const working = conversation.status === "working" || conversation.status === "starting";
  const shown = blocks(conversation.items, working);
  const [picked, setPicked] = useState<string | null>(null);
  const [choice, setChoice] = useState<Choice>("both");
  const mine = yours(conversation.items).map((i) => i.id);
  // Gone (rewound, or another task opened): nothing picked.
  const rewinding = picked && mine.includes(picked) ? picked : null;
  // Esc, then Esc again within half a second: back to your latest message (↑↓ then move to the others).
  const latest = mine.at(-1);
  const can = !!rewinds;
  useEffect(() => {
    if (!can || rewinding) return;
    let last = 0;
    const key = (e: KeyboardEvent) => {
      if (!pressed(e, keys.rewind.chord) || document.querySelector("[data-popup-open]")) return;
      if (Date.now() - last < 500 && latest) {
        last = 0;
        setPicked(latest);
      } else last = Date.now();
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  }, [can, rewinding, latest]);
  // Esc within the take-back window takes the last answer back, before rewind sees the key.
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (!pressed(e, keys.takeBack.chord) || document.querySelector("[data-popup-open]") || !zero.takeBack()) return;
      e.preventDefault();
      e.stopPropagation();
    };
    addEventListener("keydown", key, true);
    return () => removeEventListener("keydown", key, true);
  }, []);
  useEffect(() => setPicked(null), [conversation.id]);
  const earlier = useZero((s) => s.earlier[conversation.id] ?? 0);
  const [earlierError, setEarlierError] = useState<string | null>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const top = useRef<HTMLDivElement>(null);
  const pinned = useRef(true);
  // As an older page lands: the distance from the content's end to the view's top, kept while it goes in above.
  const anchor = useRef<number | null>(null);

  // An older page put in above what's read leaves it where it was; otherwise the end is kept in view while the
  // reply streams, unless the user scrolled up to read.
  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el) return;
    if (anchor.current !== null) el.scrollTop = el.scrollHeight - anchor.current;
    else if (pinned.current) el.scrollTop = el.scrollHeight;
  });

  // Near the top, the page before: one at a time, again while the top stays in reach.
  useEffect(() => {
    const el = scroller.current;
    const mark = top.current;
    if (!el || !mark || !earlier || earlierError) return;
    let loading = false;
    const watch = new IntersectionObserver(
      async ([entry]) => {
        if (!entry.isIntersecting || loading) return;
        loading = true;
        let failed = false;
        try {
          await zero.loadEarlier(conversation.id, () => {
            anchor.current = el.scrollHeight - el.scrollTop;
          });
        } catch (e) {
          // Refused (the link down, the task gone): said at the top, with the way to try again.
          failed = true;
          setEarlierError(errorText(e));
        } finally {
          requestAnimationFrame(() => {
            anchor.current = null;
            loading = false;
            // A page dropped, or the top still in reach: watched afresh, so it asks again without a scroll.
            if (!failed) (watch.unobserve(mark), watch.observe(mark));
          });
        }
      },
      { root: el, rootMargin: "600px 0px 0px 0px" },
    );
    watch.observe(mark);
    return () => watch.disconnect();
  }, [conversation.id, earlier, earlierError]);
  useEffect(() => {
    const el = scroller.current;
    if (el) el.scrollTop = el.scrollHeight;
    setEarlierError(null);
  }, [conversation.id]);
  // Gone to from an ask's About (#its item): those words in the middle of the view, lit a moment, once they're here.
  const target = useRouterState({ select: (s) => s.location.hash });
  const reached = useRef<string | null>(null);
  const asked = useRef<string | null>(null);
  useEffect(() => {
    const words = target && target !== reached.current ? document.getElementById(target) : null;
    // A message older than what's read (a copied link to it): its items read first, as the rail's jump does; once.
    if (target && !words && earlier > 0 && asked.current !== target && /^[\w-]+$/.test(target)) {
      asked.current = target;
      void zero.loadEarlier(conversation.id, undefined, target).catch((e) => setEarlierError(errorText(e)));
    }
    if (!words) return;
    reached.current = target;
    pinned.current = false;
    words.scrollIntoView({ block: "center" });
    if (!matchMedia("(prefers-reduced-motion: reduce)").matches)
      words.animate([{ backgroundColor: "var(--selected)" }, { backgroundColor: "transparent" }], { duration: 2000, easing: "ease-out" });
  });
  // Read: shown in front at its end, or the user's hand on the page (as the Mac's seenIfAtEnd and its activity watch).
  const answer = conversation.items.findLast((i) => i.kind.type === "agent" && i.kind.finalAnswer)?.id;
  useEffect(() => {
    const id = conversation.id;
    const atEnd = () => pinned.current && looking() && zero.markSeen(id);
    atEnd();
    let at = 0;
    const touched = () => {
      if (Date.now() - at < 1000) return;
      at = Date.now();
      zero.markSeen(id);
    };
    const events = ["pointermove", "pointerdown", "wheel", "keydown"] as const;
    events.forEach((e) => document.addEventListener(e, touched, { passive: true }));
    window.addEventListener("focus", atEnd);
    document.addEventListener("visibilitychange", atEnd);
    return () => {
      events.forEach((e) => document.removeEventListener(e, touched));
      window.removeEventListener("focus", atEnd);
      document.removeEventListener("visibilitychange", atEnd);
    };
  }, [conversation.id, answer]);
  // The view shrinking as the composer grows (an image attached, words wrapping) keeps the end in it. Growing as
  // what's docked under it leaves (an ask answered, a run ended), the words keep their place, as on the Mac (its
  // `room`): the page keeps the height it had, what comes next fills that room, and it's given back once scrolled
  // further from the end than it is tall.
  const page = useRef<HTMLDivElement>(null);
  const room = useRef(0);
  const giveBack = () => {
    room.current = 0;
    if (page.current) page.current.style.minHeight = "";
  };
  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    let was = el.clientHeight;
    let win = innerHeight;
    const keep = new ResizeObserver(() => {
      const grew = el.clientHeight - was;
      // ponytail: the window's own height unchanged means the foot shrank; a foot that shrinks as the window resizes
      // is missed (the words then move with it, as before).
      if (grew > 0 && pinned.current && win === innerHeight && page.current) {
        // Added to room still held (a run ended, then the next ask answered); filled since, it only counts for more.
        room.current += grew;
        page.current.style.minHeight = `${page.current.offsetHeight + grew}px`;
      }
      // The foot growing again (the next ask's card) takes its room back first.
      else if (grew < 0 && room.current && page.current) {
        room.current += grew;
        if (room.current <= 0) giveBack();
        else page.current.style.minHeight = `${Number.parseFloat(page.current.style.minHeight) + grew}px`;
      }
      was = el.clientHeight;
      win = innerHeight;
      if (pinned.current) el.scrollTop = el.scrollHeight;
    });
    keep.observe(el);
    return () => keep.disconnect();
  }, []);
  useEffect(giveBack, [conversation.id]);

  // The rail's jump: to a message loaded, smoothly; to one not yet, its items loaded first and straight there.
  const go = async (id: string) => {
    pinned.current = false;
    const held = () => !!zero.state.conversations[conversation.id]?.items.some((i) => i.id === id);
    const loaded = held();
    // ponytail: loads every item from it to what's held (the Mac swaps in a window of 60); a window if that's slow.
    // Twice: a page the top's watch had under way when it was clicked drops this one.
    for (let tries = 0; tries < 2 && !held(); tries++) await zero.loadEarlier(conversation.id, undefined, id);
    requestAnimationFrame(() => {
      const el = scroller.current;
      const message = document.getElementById(id);
      if (!el || !message) return;
      const top = el.scrollTop + message.getBoundingClientRect().top - el.getBoundingClientRect().top - (conversation.issues?.length ? 84 : 24);
      el.scrollTo({ top, behavior: loaded && !matchMedia("(prefers-reduced-motion: reduce)").matches ? "smooth" : "auto" });
    });
  };

  return (
    <div className="relative flex min-h-0 flex-1 flex-col">
    <div
      ref={scroller}
      onScroll={(e) => {
        const el = e.currentTarget;
        const below = el.scrollHeight - el.scrollTop - el.clientHeight;
        pinned.current = below < 40;
        if (room.current && below >= room.current) giveBack();
      }}
      className="min-h-0 flex-1 overflow-y-auto [overflow-anchor:none]"
    >
      {/* As on the Mac: more room after the user's message, and an answer close under the "Worked for" line it ends. */}
      <div ref={page} className={`mx-auto flex max-w-[832px] flex-col gap-7 px-5 pb-10 md:px-9 ${conversation.issues?.length ? "pt-[84px] md:pt-[76px]" : "pt-6"} [&>[data-user]+*]:mt-4 [&>[data-work]+[data-answer]]:-mt-6 [&>[data-rewind=conversation]~*]:opacity-40`}>
        {earlier > 0 && earlierError ? (
          // One height with the spinner: nothing under it moves.
          <p role="alert" className="flex h-6 items-center justify-center gap-2 text-sm text-muted">
            <span className="truncate">Zero couldn't load earlier messages: {earlierError}</span>
            <button type="button" onClick={() => setEarlierError(null)} className="relative shrink-0 font-medium text-ink before:absolute before:-inset-2">
              Try again
            </button>
          </p>
        ) : earlier > 0 ? (
          <div ref={top} aria-hidden className="flex h-6 items-center justify-center">
            <Icon name="loader" className="size-4 animate-spin text-faint" />
          </div>
        ) : null}
        <Machine.Provider value={conversation.device}>
        <Turn.Provider value={conversation}>
        <Rewinding.Provider value={rewinds ? setPicked : null}>
        <Folder value={conversation.cwd}>
          {shown.map((block) => (
            <Fragment key={block.type === "work" ? block.id : block.item.id}>
              <BlockView block={block} target={target} />
              {rewinds && block.type === "user" && rewinding === block.item.id && (
                <Suspense fallback={null}>
                  <RewindBar
                    session={conversation.id}
                    message={rewinding}
                    working={working || conversation.status === "waiting"}
                    choice={choice}
                    setChoice={setChoice}
                    move={(step) => {
                      const at = mine.indexOf(rewinding) + step;
                      if (mine[at]) setPicked(mine[at]);
                    }}
                    cancel={() => (setPicked(null), rewinds.cancelled())}
                    rewound={(back, how) => (setPicked(null), rewinds.rewound(back, how))}
                    branched={(back) => (setPicked(null), rewinds.branched(back))}
                  />
                </Suspense>
              )}
            </Fragment>
          ))}
        </Folder>
        </Rewinding.Provider>
        </Turn.Provider>
        </Machine.Provider>
        {sending.map((s) => (
          <Bubble key={s.id} text={s.text} previews={s.previews} fresh />
        ))}
      </div>
    </div>
    <MessageRail key={conversation.id} session={conversation.id} version={`${latest}:${answer}`} scroller={scroller} go={go} />
    </div>
  );
}

function BlockView({ block, target }: { block: Block; target: string }) {
  switch (block.type) {
    case "user":
      return <Given item={block.item} />;
    case "answer":
      return block.item.kind.type === "agent" ? <Answer id={block.item.id} text={spoken(block.item.kind.text)} running={block.item.status === "running"} at={block.item.at} /> : null;
    case "step":
      return <Step item={block.item} />;
    case "work":
      return <Work block={block} target={target} />;
  }
}

function Given({ item }: { item: Item }) {
  if (item.kind.type !== "user") return null;
  const given = from(item.kind.text);
  // Zero's or another agent's message to the task: a line of the conversation, not the user's bubble.
  if (given) {
    // Zero's word about an ask (how a run ended, what was answered): a line each, as the Mac's rows.
    const about = given.from === "zero" ? notices(given.text).map((text) => ({ text, notice: askNotice(text) })) : [];
    if (about.some((a) => a.notice)) {
      return (
        <div id={item.id} className="flex flex-col gap-1">
          {about.map((a, n) =>
            // biome-ignore lint/suspicious/noArrayIndexKey: the parts of a message that never changes
            a.notice ? <AskLine key={n} notice={a.notice} at={item.at} /> : <p key={n} className="line-clamp-2 text-sm text-muted">{a.text}</p>,
          )}
        </div>
      );
    }
    return (
      <p className="line-clamp-2 text-sm text-muted" title={given.text}>
        <span className="font-medium">{given.from === "zero" ? "Zero" : given.from}:</span> {given.text}
      </p>
    );
  }
  return <Bubble text={item.kind.text} images={item.kind.images} item={item} />;
}

// What came of an ask, where its card was until it ended: its kind's icon, the command's first line (monospaced) or
// the question, what came of it and when, on one line of one height. A click opens what the run printed (the whole of
// it while Zero still holds the ask, else the last of it, as its agent got it).
function AskLine({ notice, at }: { notice: AskNotice; at?: number | null }) {
  const [open, setOpen] = useState(false);
  const whole = useZero((s) => (notice.command ? s.asks.find((a) => a.id === notice.id)?.output : undefined));
  const output = whole?.trim() ? whole.replace(/\n+$/, "") : notice.output;
  return (
    <div className="flex flex-col gap-1.5 text-sm text-muted">
      <button
        type="button"
        disabled={!output}
        aria-expanded={output ? open : undefined}
        onClick={() => setOpen(!open)}
        className="relative flex h-7 max-w-full items-center gap-2 self-start rounded-md text-left transition-colors duration-150 before:absolute before:-inset-x-2 before:-inset-y-1 enabled:hover:text-ink"
      >
        <Icon name={notice.command ? "terminal" : "circle-question"} className="size-3.5 shrink-0" />
        <span className={`min-w-0 truncate ${notice.command ? "font-mono text-[13px]" : ""}`} title={notice.name}>
          {notice.name}
        </span>
        <span className={`${notice.command ? "shrink-0" : "max-w-[50%] truncate"} ${notice.tone === "red" ? "text-red" : notice.tone === "orange" ? "text-orange" : ""}`}>· {notice.outcome}</span>
        {at ? <time dateTime={new Date(at).toISOString()} className="shrink-0 text-faint tabular-nums max-md:hidden">{stamp(at)}</time> : null}
        {output && <Icon name="chevron-right" className={`size-4 shrink-0 transition-transform duration-200 ease-out ${open ? "rotate-90" : ""}`} />}
      </button>
      {open && output && (
        // Focusable, so a keyboard scrolls it too.
        <pre aria-label={notice.command ? "Output" : undefined} tabIndex={0} className={`max-h-64 overflow-auto overscroll-contain rounded-xl border border-stroke bg-sunk px-3 py-2 text-[13px] leading-normal text-ink ${notice.command ? "font-mono whitespace-pre" : "font-sans whitespace-pre-wrap"}`}>
          {output}
        </pre>
      )}
    </div>
  );
}

// The user's message: its images above its words, as on the Mac. While it is sent, `previews` are its images as this
// browser has them; zerod's copy brings their paths (`images`).
function Bubble({ text, images, previews, fresh, item }: { text: string; images?: string[]; previews?: string[]; fresh?: boolean; item?: Item }) {
  const turn = useContext(Turn);
  const rewinding = useContext(Rewinding);
  const waiting = item && turn ? held(item, turn.items) : null;
  const pictures = images?.length ? images.map((path) => <Picture key={path} path={path} />) : previews?.map((src, n) => <Picture key={n} src={src} />);
  const rewind = item && rewinding ? () => rewinding(item.id) : undefined;
  return (
    <MessageRowMenu text={text} link={item && turn ? messageLink(turn.id, item.id) : undefined} rewind={rewind}>
      <div data-user id={item?.id} className={`${fresh ? "arrive " : ""}group/message flex max-w-[85%] flex-col items-end gap-2 self-end`}>
        {pictures?.length ? <div className="flex flex-wrap justify-end gap-2">{pictures}</div> : null}
        {text && <div className="rounded-2xl bg-bubble px-4 py-2.5 text-[15px] leading-normal whitespace-pre-wrap [overflow-wrap:anywhere]">{text}</div>}
        {text && (
          <div className="-mt-1 flex h-7 max-w-full items-center justify-end gap-1.5 md:h-5">
            {waiting && turn && <Queued waiting={waiting} session={turn.id} provider={turn.provider} />}
            <MessageActions text={text} rewind={rewind} />
          </div>
        )}
      </div>
    </MessageRowMenu>
  );
}

// A message's own address: its task's page, which goes to it and lights it (#its item).
const messageLink = (task: string, item: string) => `${location.origin}/t/${task}#${item}`;

// Held by its CLI behind what runs (ConversationView's DeliveryMark): for how long, behind what, and for a command,
// Stop it, so the model reads the message now. The turn goes on.
function Queued({ waiting, session, provider }: { waiting: Waiting; session: string; provider: string }) {
  const now = useNow(true);
  const [error, setError] = useState<string | null>(null);
  const seconds = (at: number) => Math.max(0, (now - at) / 1000);
  const words = `${took("Waiting", seconds(waiting.written), true)} in ${providerName[provider] ?? "the agent"}’s queue, behind ${waiting.behind}${waiting.since ? ` (${took("running", seconds(waiting.since), true)})` : ""}`;
  return (
    <span className="flex min-w-0 items-center gap-2 text-[13px] text-muted">
      <span className="truncate tabular-nums" title={error ?? words}>
        {error ?? words}
      </span>
      {waiting.command && (
        <button
          type="button"
          title="Stop this command so the model reads your message. The turn goes on."
          onClick={() => zero.call("stopCommand", { session, item: waiting.command }).catch((e) => setError(`Zero couldn't stop it: ${errorText(e)}`))}
          className={`${hit} shrink-0 font-medium transition-colors duration-150 hover:text-ink`}
        >
          Stop it
        </button>
      )}
    </span>
  );
}

// 200 px high and up to 1.6 times as wide, as the Mac draws a message's image; its square keeps the place until it
// comes. A video shows its first frame.
function Picture({ path, src }: { path?: string; src?: string }) {
  const device = useContext(Machine);
  const [shown, setShown] = useState(() => (path && zero.seen.get(`${MESSAGE_SIDE} ${path}`)) || src || null);
  const [failed, setFailed] = useState(false);
  // From the preview it was sent with, until zerod's JPEG comes (a HEIC or TIFF this browser can't draw, it can).
  useEffect(() => {
    if (path && !shown?.startsWith("data:")) zero.image(path, MESSAGE_SIDE, device).then(setShown, () => setFailed(true));
  }, [path]);
  const name = path?.split("/").pop() ?? "Image";
  return shown ? (
    <img src={shown} alt={name} className="h-[200px] w-auto max-w-[320px] rounded-[10px] border border-stroke object-cover" />
  ) : (
    <span role="img" aria-label={failed ? `${name} can't be shown` : name} title={failed ? "Zero can't show this image" : undefined} className="block size-[200px] rounded-[10px] border border-stroke bg-selected" />
  );
}

// While it streams, its open ** or ` is closed for it (remend), so the marks never show and then vanish; a link
// still coming is its words alone, an image still coming nothing, until each is whole.
const streaming = (text: string) => remend(text, { linkMode: "text-only" }).replace(/!\[[^\]]*\]\(streamdown:incomplete-image\)/g, "");

// Its time under it once written; the line is kept while it streams, so nothing moves when the time comes.
function Answer({ id, text, running, at }: { id?: string; text: string; running: boolean; at?: number | null }) {
  const turn = useContext(Turn);
  return (
    <MessageRowMenu text={text} link={id && turn ? messageLink(turn.id, id) : undefined}>
      <div id={id} data-answer className="group/message -mx-2 flex scroll-my-24 flex-col gap-2 rounded-lg px-2">
        <div className="prose-zero text-[15px]">
          <Prose text={running ? streaming(text) : text} />
        </div>
        {at != null && (
          <div className="flex h-7 min-w-0 items-center gap-1.5 md:h-5">
            <time dateTime={new Date(at).toISOString()} className="text-[13px] text-muted tabular-nums">
              {running ? null : stamp(at)}
            </time>
            {!running && <MessageActions text={text} />}
          </div>
        )}
      </div>
    </MessageRowMenu>
  );
}

function Step({ item }: { item: Item }) {
  const kind = item.kind;
  if (kind.type === "table") {
    return (
      <div className="prose-zero text-[15px]">
        {kind.title && <p className="font-medium">{kind.title}</p>}
        <table>
          <thead>
            <tr>{kind.columns.map((c) => <th key={c}>{c}</th>)}</tr>
          </thead>
          <tbody>
            {kind.rows.map((row, r) => (
              <tr key={r}>{row.map((cell, c) => <td key={c}>{cell}</td>)}</tr>
            ))}
          </tbody>
        </table>
      </div>
    );
  }
  return kind.type === "notice" ? <p className="text-sm wrap-anywhere text-muted"><Linked text={kind.text} /></p> : null;
}

// A turn's work under one line: "Worked for 8m", opened for its steps; while live, its latest words and step show.
// Opened by itself when the words gone to are among its steps.
function Work({ block, target }: { block: Extract<Block, { type: "work" }>; target: string }) {
  const holds = !!target && block.items.some((i) => i.id === target);
  const [open, setOpen] = useState(holds);
  useEffect(() => {
    if (holds) setOpen(true);
  }, [holds]);
  const now = useNow(block.live);
  const seconds = block.start ? ((block.live ? now : (block.end ?? now)) - block.start) / 1000 : undefined;
  const label = took(block.live ? "Working" : "Worked", seconds, block.live);
  const steps = block.items;
  // While it works: its words so far and what it is running now, as the Mac shows them under the line.
  const words = [...steps].reverse().find((i) => i.kind.type === "agent");
  const last = steps[steps.length - 1];
  const live = block.live && !open ? [words, last !== words ? last : undefined].filter((i): i is Item => !!i) : [];

  return (
    <div data-work className="flex flex-col gap-1">
      <button
        type="button"
        onClick={() => setOpen(!open)}
        aria-expanded={open}
        disabled={!steps.length}
        className="relative flex h-7 items-center gap-1 self-start rounded-md before:absolute before:-inset-x-2 before:-inset-y-2 text-sm text-muted tabular-nums transition-colors duration-150 hover:text-ink disabled:hover:text-muted"
      >
        {label}
        {steps.length > 0 && (
          <Icon name="chevron-right" className={`size-4 transition-transform duration-200 ease-out ${open ? "rotate-90" : ""}`} />
        )}
      </button>
      {open && (
        <ol className="flex flex-col gap-2.5 border-l border-line pl-4">
          {steps.map((item) => (
            <li key={item.id} id={item.id} className="-mx-2 rounded-lg px-2">
              <StepLine item={item} />
            </li>
          ))}
        </ol>
      )}
      {live.map((item) => (
        <StepLine key={item.id} item={item} />
      ))}
    </div>
  );
}

function StepLine({ item }: { item: Item }) {
  const kind = item.kind;
  const turn = useContext(Turn);
  // Read only by a step that could have asked: the others never redraw with the asks.
  const asking = kind.type === "command" && /\bzero (run|ask|approve)\b/.test(kind.command);
  const asks = useZero((s) => (asking ? s.asks : null));
  const asked = asks && turn ? askOf(item, asks.filter((a) => askTask(a) === turn.id && !a.request && a.kind !== "note" && a.kind !== "message")) : null;
  const running = item.status === "running";
  switch (kind.type) {
    case "agent":
      return <Answer text={kind.text} running={running} />;
    case "reasoning":
    case "plan":
      return <p className="line-clamp-3 text-sm text-muted whitespace-pre-wrap">{kind.text}</p>;
    case "command":
      if (asked) {
        // The agent asking the user through Zero: that ask in the step's place, as the Mac's ("Asked to run … · ran").
        const state = askState(asked);
        const what = asked.kind === "run" ? (asked.command ?? asked.title) : asked.title;
        return (
          <p className="flex items-center gap-2 text-sm text-muted">
            <Icon name={asked.kind === "run" ? "terminal" : "circle-question"} className="size-3.5 shrink-0" />
            <span className="shrink-0 font-medium">{asked.kind === "run" ? "Asked to run" : "Asked"}</span>
            <span className={`min-w-0 truncate ${asked.kind === "run" && asked.command ? "font-mono text-[13px]" : ""}`} title={what}>
              {what.split("\n")[0]}
            </span>
            <span className={`shrink-0 ${state.tone === "red" ? "text-red" : state.tone === "orange" ? "text-orange" : ""}`}>· {state.words}</span>
          </p>
        );
      }
      return (
        <p className={`flex items-center gap-2 font-mono text-[13px] ${kind.exitCode ? "text-red" : "text-muted"}`}>
          {running && <Icon name="loader" label="Running" className="size-3.5 shrink-0 animate-spin" />}
          <span className="truncate" title={kind.command}>
            $ {kind.description || kind.command}
          </span>
        </p>
      );
    case "tool":
      return (
        <p className="flex items-center gap-2 truncate text-sm text-muted">
          {running && <Icon name="loader" label="Running" className="size-3.5 shrink-0 animate-spin" />}
          {kind.name}
          {kind.detail && <span className="truncate text-faint"> · {kind.detail}</span>}
        </p>
      );
    case "fileChange":
      return <ChangeStep changes={kind.changes} running={running} />;
    case "notice":
      return <p className={`text-sm wrap-anywhere ${kind.error ? "text-red" : "text-muted"}`}><Linked text={kind.text} /></p>;
    default:
      return null;
  }
}

function useNow(ticking: boolean) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!ticking) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [ticking]);
  return ticking ? now : Date.now();
}

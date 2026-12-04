import { Link } from "@tanstack/react-router";
import {
  type ChangeEvent,
  type FormEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { ApprovalChanges } from "../files/change-step";
import { dockOrder } from "../lib/dock";
import { pageKey } from "../lib/keyboard";
import { carriesFocus, pickedDigit } from "../lib/keys";
import { withKeys } from "../lib/with-keys";
import {
  type Approval,
  type Ask,
  answersHere,
  askTask,
  useZero,
  zero,
} from "../lib/zero";
import { Linked } from "./prose";
import { Icon } from "./ui/icon";

const ANSWER_IT_IN_ZERO =
  /\s*Answer it in (?:Zero|zero-beta)'s page on its own machine\.?\s*$/u;
const TRAILING_ELLIPSIS = /(?<ellipsis>…|\.\.\.)$/u;
const TRAILING_NEWLINE = /\n$/u;
const ELLIPSIS_END = /…|\.\.\.$/u;

// An option that asks for words ("Something else…"): picked, it opens into a box with the same wording.
const wantsWords = (option: string) =>
  option.endsWith("…") || option.endsWith("...");

// What the task waits on, one at a time ("1 of 3"), answered in place: the provider's approvals first (the agent is
// held on them), then its asks: an option, the words an option asks for, or a reply where there are no options.
// `said`: the conversation's last words from the agent, which an ask about them needn't link back to. `strip`: the
// queue's strip sits between it and the composer.
// `onRoom`: told the height it takes over the page's end (0 with no card), for the conversation to keep under its last row.
export function AskCard({
  asks,
  approvals,
  session,
  said,
  strip,
  onRoom,
}: {
  asks: Ask[];
  approvals: Approval[];
  session: string;
  said?: string;
  strip?: boolean;
  onRoom?: (px: number) => void;
}) {
  const [index, setIndex] = useState(0);
  const cards = dockOrder(asks, approvals);
  // A card come to a page already open rises from behind the composer (the Mac's Foot.rise); there as the page
  // opened, or under reduced motion, it shows in place.
  const dock = useRef<HTMLDivElement | null>(null);
  const was = useRef<{ session: string; has: boolean } | null>(null);
  const has = cards.length > 0;
  useLayoutEffect(() => {
    const before = was.current;
    was.current = { session, has };
    if (
      !(has && before) ||
      before.session !== session ||
      before.has ||
      matchMedia("(prefers-reduced-motion: reduce)").matches
    ) {
      return;
    }
    dock.current?.firstElementChild?.animate(
      [{ translate: "0 100%" }, { translate: "0 0" }],
      { duration: 260, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)" }
    );
  }, [session, has]);
  const room = useRef(onRoom);
  room.current = onRoom;
  // The dock is there while there are cards: its height told as it changes, and nothing once it goes.
  const docked = useCallback((el: HTMLDivElement) => {
    dock.current = el;
    const tell = () => room.current?.(Math.max(0, el.offsetHeight - TUCK));
    const seen = new ResizeObserver(tell);
    seen.observe(el);
    return () => {
      seen.disconnect();
      room.current?.(0);
      dock.current = null;
    };
  }, []);
  const at = Math.min(index, cards.length - 1);
  const card = cards[at];
  const previous = useCallback(() => setIndex(at - 1), [at]);
  const next = useCallback(() => setIndex(at + 1), [at]);
  if (!card) {
    return null;
  }
  const pager = cards.length > 1 && (
    <span className="text-muted flex shrink-0 items-center gap-0.5 text-[13px] tabular-nums">
      <button
        aria-label="Previous ask"
        className={turn}
        disabled={at === 0}
        onClick={previous}
        type="button"
      >
        <Icon className="size-4 rotate-180" name="chevron-right" />
      </button>
      {at + 1} of {cards.length}
      <button
        aria-label="Next ask"
        className={turn}
        disabled={at === cards.length - 1}
        onClick={next}
        type="button"
      >
        <Icon className="size-4" name="chevron-right" />
      </button>
    </span>
  );
  return (
    // Docked under the composer, as on the Mac: inset from its sides, its foot tucked behind it. Over the queue's strip,
    // inset within the strip's sides, so none of its foot shows beside the strip's. Over the conversation's end, out of
    // the flow (the page keeps room for it, `onRoom`): scrolled up from the end (`--below`, set by the page), it sinks
    // behind the composer one for one until its top 38 px show, its title whole (the Mac's Sinking leaves 24 pt), and comes back up while the pointer
    // is on it or a box in it is typed in.
    // Its most height, the Mac's AskDock.most: 45% of the page (146 px at least) and its tuck; past it, it scrolls inside.
    // ponytail: 45% of the window, not of the conversation's pane (a top bar taller).
    // The outer box clips its rise: it comes up from behind the composer, never from under the page's foot.
    <div
      className={`${strip ? "px-9 md:px-16" : "px-6 md:px-12"} pointer-events-none absolute inset-x-0 bottom-[calc(100%-28px)] z-10 mx-auto max-w-[832px] overflow-clip`}
      ref={docked}
    >
      <section
        aria-label="Ask"
        className="border-stroke bg-sidebar pointer-events-auto flex max-h-[calc(max(146px,45dvh-14px)+36px)] translate-y-[min(var(--below,0px),calc(100%-66px))] flex-col overflow-hidden rounded-2xl border pb-9 hover:translate-y-0 hover:transition-transform hover:duration-200 has-[textarea:focus,input:focus]:translate-y-0 motion-reduce:transition-none"
      >
        {"ask" in card ? (
          <One ask={card.ask} docked key={card.id} pager={pager} said={said} />
        ) : (
          <Allow
            approval={card.approval}
            key={card.id}
            pager={pager}
            session={session}
          />
        )}
      </section>
    </div>
  );
}

// How much of a docked card lies behind the composer's top edge.
const TUCK = 28;

// Docked, a card is as short as what must be read lets it be: its rows closer, its title, "About" and the pager on
// one line. The inbox's card keeps its room.
const tight = "gap-2 px-4 py-3";
// "1 of 3" at the end of the title's line. Its buttons are 24 px to see; their tap area reaches up into the card's
// padding, not down onto the line under them.
const turn =
  "relative flex size-6 items-center justify-center rounded-md transition-colors duration-150 before:absolute before:-inset-x-2 before:-top-3 before:-bottom-1 hover:bg-hover disabled:opacity-30";

// An answer given from inside a card (its row focused): the next ask's first row takes the focus as it comes, so the
// next answer doesn't start again from the top of the page. When: a card that comes later has nothing to do with it.
let carried = 0;
// Only from the keyboard (a visible focus): a click focuses a row in Chrome too, and a stray Enter would then answer.
const remember = () => {
  carried = document.activeElement?.matches("[data-ask] :focus-visible")
    ? Date.now()
    : 0;
  return carried;
};

// The control that comes in its place takes the focus: an ask's first row, or a run's Stop. Checked on each render: a
// run's button shows only once it starts. `on` false (a card that approves, carriesFocus): no control takes the focus,
// so an Enter pressed after the last answer never approves anything; the card's heading takes it (useCarriedHeading).
function useCarried<T extends HTMLElement>(on = true) {
  const ref = useRef<T | null>(null);
  useEffect(() => {
    if (!on) {
      return;
    }
    const lost =
      !document.activeElement || document.activeElement === document.body;
    if (
      ref.current &&
      !(ref.current as HTMLElement & { disabled?: boolean }).disabled &&
      lost &&
      Date.now() - carried < 3000
    ) {
      carried = 0;
      ref.current.focus();
    }
  });
  return ref;
}

// A card that approves: the carried focus goes to its heading, which a key does nothing on, so the next Tab goes on
// from the card (not from the page's top) and Run or Allow still needs its own Tab and Enter.
const useCarriedHeading = (card: Parameters<typeof carriesFocus>[0]) =>
  useCarried<HTMLHeadingElement>(!carriesFocus(card));
const heading =
  "rounded-sm text-[15px] font-semibold text-balance outline-offset-2";

// A pick in flight: its row shows a spinner; refused, the error shows and the rows come back.
// `id`: the ask's or approval's. Answered, its card goes at once (zero.guess); refused, it comes back, and the store
// keeps why for it.
function usePick(id: string) {
  const [picked, setPicked] = useState<number | null>(null);
  const [failed, setError] = useState<string | null>(null);
  const kept = useZero((s) => s.answerRefused?.[id]);
  const error = failed || kept || null;
  const act = useCallback(
    async (index: number | null, run: () => Promise<unknown>) => {
      setPicked(index ?? -1);
      setError(null);
      remember();
      try {
        await run();
      } catch (e) {
        setPicked(null);
        setError(e instanceof Error ? e.message : String(e));
      }
    },
    []
  );
  return { picked, error, act };
}

// 1 to 9 pick a row, as on the Mac, unless the user is typing somewhere or a dialog or a menu is open over the card.
function useNumberKeys(count: number, pick: (index: number) => void) {
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const n = pickedDigit(e);
      if (!(n && pageKey(e.target as HTMLElement, document))) {
        return;
      }
      if (n <= count) {
        pick(n - 1);
      }
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  });
}

// What an approval asks: to run its command, to make its changes, else its title as a question.
function questionOf(approval: Approval) {
  if (approval.command) {
    return "Allow this command?";
  }
  if (approval.changes.length) {
    return approval.changes.length === 1
      ? "Allow this change?"
      : "Allow these changes?";
  }
  return approval.title.endsWith("?") ? approval.title : `${approval.title}?`;
}

// The Mac's ApprovalCard: "Allow this command?", the agent's reason, the command, and the provider's choices.
function Allow({
  approval,
  session,
  pager,
}: {
  approval: Approval;
  session: string;
  pager?: ReactNode;
}) {
  const { picked, error, act } = usePick(approval.id);
  const pick = useCallback(
    (index: number) => {
      if (picked === null) {
        act(index, () =>
          zero.decide(session, approval.id, approval.choices[index].id)
        );
      }
    },
    [picked, act, session, approval]
  );
  useNumberKeys(approval.choices.length, pick);
  const title = useCarriedHeading(approval);
  const question = questionOf(approval);
  const reason =
    approval.reason?.trim() &&
    !approval.title.toLowerCase().includes(approval.reason.trim().toLowerCase())
      ? approval.reason.trim()
      : null;
  // Its question and choices always in view: only the lines of what it would run give way, folded, and scroll in their
  // box.
  return (
    <div className={`flex min-h-0 flex-col ${tight}`} data-ask>
      <div className="flex shrink-0 flex-col gap-0.5">
        <div className="flex items-start justify-between gap-2">
          <h2 className={heading} ref={title} tabIndex={-1}>
            {question}
          </h2>
          {pager}
        </div>
        {reason ? <Why text={reason} /> : null}
      </div>
      <div className="flex min-h-0 flex-col gap-2 empty:hidden">
        {approval.command ? <Folded text={approval.command} /> : null}
        <ApprovalChanges changes={approval.changes} cwd={approval.cwd} />
      </div>
      <ol className="flex shrink-0 flex-col gap-1.5 pointer-coarse:gap-2">
        {approval.choices.map((choice, index) => (
          <li key={choice.id}>
            <Row
              carry={carriesFocus(approval)}
              index={index}
              pick={pick}
              picked={picked}
              tight
            >
              <span className="text-[15px]">{choice.label}</span>
            </Row>
          </li>
        ))}
      </ol>
      {error ? (
        <p className="text-red shrink-0 text-sm" role="alert">
          {error}
        </p>
      ) : null}
    </div>
  );
}

// A run's command, whole: what the user approves is what runs, so nothing of it is folded or scrolled away. Long
// lines wrap, spaces too; a wrapped line's rest is indented by a mark, so it doesn't read as a line of its own.
// Drawn left to right whatever its characters are: the order on the card is the order of the bytes.
function Whole({ text, docked }: { text: string; docked?: boolean }) {
  return (
    <figure aria-label="Command" className="shrink-0">
      <pre
        className={`border-stroke bg-sunk rounded-xl border px-3 font-mono text-[13px] ${docked ? "py-1.5 leading-normal" : "py-2.5 leading-relaxed"}`}
      >
        {withKeys(text.split("\n")).map(({ key, item: line }) => (
          <span
            className="block border-l-2 border-transparent pl-4 -indent-4 break-all whitespace-break-spaces [unicode-bidi:bidi-override]"
            dir="ltr"
            key={key}
          >
            {line || " "}
          </span>
        ))}
      </pre>
    </figure>
  );
}

// A command or a file's change, each line as it is (never wrapped: one line read as two is a different command),
// scrolled sideways; its first lines only (8, 4 on a phone) until "Show all".
function Folded({ title, text }: { title?: string; text: string }) {
  const [all, setAll] = useState(false);
  const lines = text.split("\n");
  const fold = matchMedia("(max-width: 767px)").matches ? 4 : 8;
  // A line running past the box fades at its edge until scrolled to its end: what's cut off is still to read.
  const code = useRef<HTMLPreElement | null>(null);
  const [more, setMore] = useState(false);
  const measure = useCallback(() => {
    const el = code.current;
    if (el) {
      setMore(cutRight(el));
    }
  }, []);
  const toggle = useCallback(() => setAll((a) => !a), []);
  // Measured again as what's shown in it changes (the words, or all of them): the box's own size may not.
  useLayoutEffect(() => {
    const el = code.current;
    if (!el) {
      return;
    }
    const again = () => setMore(cutRight(el));
    again();
    return onContent(el, again);
  }, []);
  return (
    <div className="border-stroke bg-sunk flex min-h-0 flex-col gap-1.5 rounded-xl border py-2.5">
      {title ? (
        <p
          className="shrink-0 truncate px-3 text-[13px] font-medium"
          title={title}
        >
          {title}
        </p>
      ) : null}
      <pre
        className="min-h-0 overflow-auto overscroll-contain px-3 font-mono text-[13px] leading-relaxed whitespace-pre data-more:[mask-image:linear-gradient(to_left,transparent,black_48px)]"
        data-more={more || undefined}
        onScroll={measure}
        ref={code}
        // biome-ignore lint/a11y/noNoninteractiveTabindex: a scrolling output box takes keyboard focus so keys can scroll it (WCAG 2.1.1; Safari won't focus it alone); allowed by the user, 2026-12-04
        tabIndex={0}
      >
        {all || lines.length <= fold ? text : lines.slice(0, fold).join("\n")}
      </pre>
      {lines.length > fold && (
        <button
          className="text-muted hover:text-ink relative mx-3 shrink-0 self-start text-xs font-medium transition-colors duration-150 before:absolute before:-inset-x-2 before:-inset-y-2 pointer-coarse:before:-inset-y-3.5"
          onClick={toggle}
          type="button"
        >
          {all ? "Show less" : `Show all ${lines.length} lines`}
        </button>
      )}
    </div>
  );
}

// A numbered row, as the question card's options; `keyed` false, one no digit picks, it draws none (nor past 9).
// `tight`: docked, a row is a line: what picking it means follows its words, and falls under them where it can't.
function Row({
  index,
  keyed = true,
  picked,
  off,
  tight: dense,
  carry,
  pick,
  children,
}: {
  index: number;
  keyed?: boolean;
  picked: number | null;
  off?: boolean;
  tight?: boolean;
  carry?: boolean;
  pick: (index: number) => void;
  children: ReactNode;
}) {
  const ref = useCarried<HTMLButtonElement>(carry);
  const number = index + 1;
  const choose = useCallback(() => pick(index), [pick, index]);
  return (
    <button
      className={`bg-selected flex w-full items-start gap-3 rounded-xl px-3 ${dense ? "py-1.5 pointer-coarse:py-2.5" : "py-2.5"} text-left transition-[background-color,scale] duration-150 ease-out hover:bg-[color-mix(in_oklch,var(--selected),var(--ink)_5%)] active:scale-[0.99] disabled:cursor-default ${off ? "opacity-50" : ""}`}
      disabled={picked !== null || off}
      onClick={choose}
      ref={number === 1 ? ref : undefined}
      type="button"
    >
      {keyed && number <= 9 && (
        <Key chosen={picked === number - 1} number={number} />
      )}
      <span
        className={`flex min-w-0 flex-1 ${dense ? "flex-wrap items-baseline gap-x-2" : "flex-col gap-0.5"}`}
      >
        {children}
      </span>
      {picked === number - 1 && (
        <Icon
          className="text-muted mt-0.5 size-4 shrink-0 animate-spin"
          label="Sending"
          name="loader"
        />
      )}
    </button>
  );
}

// An ask answered in place: its question, what it would run (and a run's output so far), its options or a reply box.
// In the inbox, `task` names the task it came from.
// `docked`: above a task's composer, with the pager of the asks beside it.
export function One({
  ask,
  task,
  said,
  docked,
  pager,
}: {
  ask: Ask;
  task?: string;
  said?: string;
  docked?: boolean;
  pager?: ReactNode;
}) {
  const { picked, error, act } = usePick(ask.id);
  const [typing, setTyping] = useState<number | null>(null);
  // An account change asked for through the relay, and an agent's MCP server, are answered on zerod's own machine
  // or in a browser paired with it before they were asked: read-only elsewhere.
  const relayed = useZero((s) => s.relayed) ?? false;
  const pairedAt = useZero((s) => s.pairedAt);
  const here =
    !(ask.onThisMachine || ask.mcp) || answersHere(ask, { relayed, pairedAt });
  // Closed by its time: its rows go off until zerod takes it away, so a live Allow never shows after it ended.
  // A run waits as long as any ask: no clock on it.
  const left = useLeft(
    ask.onThisMachine && ask.kind !== "run" && ask.state === "waiting"
      ? ask.expiresAt
      : undefined
  );
  const ended = left === 0;
  // zerod's body ends with the sentence the card says in its place (below).
  const body = ask.onThisMachine
    ? ask.body.replace(ANSWER_IT_IN_ZERO, "")
    : ask.body;

  const pick = useCallback(
    (index: number) => {
      if (picked !== null || ended) {
        return;
      }
      if (wantsWords(ask.options[index])) {
        return setTyping(index);
      }
      act(index, () => zero.choose(ask.id, index));
    },
    [picked, ended, ask, act]
  );

  // A run is picked where its options are, under its whole command: a number key would approve one scrolled away. Its
  // rows draw no digit then (C-14).
  const keyed = here && !ended && ask.kind !== "run";
  useNumberKeys(keyed ? ask.options.length : 0, pick);

  const title = useCarriedHeading(ask);

  // A run picked: about to start, or running. Ended, its card is gone.
  const live = ask.kind === "run" && ask.state !== "waiting";

  return (
    <div
      className={`flex min-h-0 flex-col overflow-y-auto overscroll-contain ${docked ? tight : "gap-4 p-4 md:p-5"}`}
      data-ask
    >
      <Head
        about={<About ask={ask} docked={docked} said={said} />}
        ask={ask}
        body={body}
        docked={docked}
        live={live}
        pager={pager}
        state={<AskState ask={ask} left={left} live={live} />}
        task={task}
        title={title}
      />
      {live ? (
        <Run ask={ask} docked={docked} />
      ) : (
        <Asked ask={ask} docked={docked} />
      )}
      <Foot
        act={act}
        ask={ask}
        docked={docked}
        ended={ended}
        here={here}
        keyed={keyed}
        pick={pick}
        picked={picked}
        typing={typing}
      />
      {error ? (
        <p className="text-red text-sm" role="alert">
          {error}
        </p>
      ) : null}
    </div>
  );
}

type Act = ReturnType<typeof usePick>["act"];

// What an ask's options say under them: what picking one does, and why the first is the one recommended.
const notes = (ask: Ask, index: number) =>
  [
    ask.consequences?.[index],
    index === 0 && ask.why ? `Recommended: ${ask.why}` : null,
  ].filter((n): n is string => !!n);

const onlyThere = (ask: Ask) =>
  ask.mcp
    ? "Answer this in Zero on the machine itself, or in a browser paired with it before this was asked: an MCP server is added only there."
    : "Answer this in Zero on the machine itself, or in a browser paired with it before this was asked.";

// A run's pill and an ask's clock, beside its title.
function AskState({
  ask,
  left,
  live,
}: {
  ask: Ask;
  left: number | null;
  live: boolean;
}) {
  return (
    <>
      {live ? <RunPill ask={ask} /> : null}
      {left !== null && (
        <span
          className="text-muted w-[86px] shrink-0 pt-0.5 text-right text-[13px] tabular-nums"
          role="timer"
        >
          {left === 0
            ? "Ended"
            : `Ends in ${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}`}
        </span>
      )}
    </>
  );
}

// What it's about, as on the Mac: a link to those words in its conversation, unless they're just above.
function About({
  ask,
  said,
  docked,
}: {
  ask: Ask;
  said?: string;
  docked?: boolean;
}) {
  if (!ask.about || ask.about.item === said) {
    return null;
  }
  return (
    <p
      className={`text-muted flex min-w-0 items-baseline gap-1.5 text-[13px] ${docked ? "flex-[1_1_8rem]" : ""}`}
    >
      About
      <Link
        className="text-ink decoration-muted hover:decoration-ink truncate font-medium underline decoration-dashed underline-offset-[3px] transition-colors duration-150"
        hash={ask.about.item}
        params={{ id: askTask(ask) }}
        // The ask it came from, for the conversation's way back to it ("Back to the ask").
        state={{ ask: ask.id } as never}
        to="/t/$id"
      >
        {ask.about.title}
      </Link>
    </p>
  );
}

function Head({
  ask,
  task,
  body,
  docked,
  live,
  pager,
  title,
  about,
  state,
}: {
  ask: Ask;
  task?: string;
  body: string;
  docked?: boolean;
  live: boolean;
  pager?: ReactNode;
  title: ReturnType<typeof useCarriedHeading>;
  about: ReactNode;
  state: ReactNode;
}) {
  if (docked && live) {
    const command = ask.command ?? ask.title;
    return (
      // Under way, a docked run is two rows: that it runs, its command's first line and Stop; then the last of what
      // it printed. Smaller than the card that asked, so starting it moves nothing up.
      <div className="flex items-center gap-2">
        <h2 className="sr-only">{ask.title}</h2>
        <RunPill ask={ask} />
        <span
          className="min-w-0 flex-1 truncate font-mono text-[13px]"
          title={command}
        >
          {command.split("\n")[0]}
        </span>
        <Stop ask={ask} quiet />
        {pager}
      </div>
    );
  }
  if (docked) {
    return (
      <div className="flex flex-col gap-0.5">
        {/* The title wraps whole; "About" takes what's left of its line, or the next where under 8rem is left. */}
        <div className="flex flex-wrap items-baseline gap-x-2">
          <h2 className={heading} ref={title} tabIndex={-1}>
            {ask.title}
          </h2>
          {about}
          <span className="ml-auto flex shrink-0 items-center gap-2 self-center empty:hidden">
            {state}
            {pager}
          </span>
        </div>
        {body ? <Why text={body} /> : null}
      </div>
    );
  }
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-start justify-between gap-3">
        <h2 className={heading} ref={title} tabIndex={-1}>
          {ask.title}
        </h2>
        {state}
      </div>
      {task ? <p className="text-muted truncate text-sm">{task}</p> : null}
      {about}
      {body ? (
        <p className="text-muted text-sm leading-relaxed text-pretty wrap-anywhere whitespace-pre-wrap">
          <Linked text={body} />
        </p>
      ) : null}
    </div>
  );
}

// What it asks to run or change, a run's terms on a card, and what it printed: all before it starts.
function Asked({ ask, docked }: { ask: Ask; docked?: boolean }) {
  let command: ReactNode = null;
  if (ask.command) {
    command =
      ask.kind === "run" ? (
        <Whole docked={docked} text={ask.command} />
      ) : (
        <Folded text={ask.command} />
      );
  }
  return (
    <>
      {command}
      {!docked && ask.kind === "run" && ask.terms && (
        <p className="bg-well flex items-start gap-3 rounded-xl px-3 py-2.5 text-sm leading-relaxed text-pretty wrap-anywhere">
          <span
            aria-hidden
            className="mt-px flex size-5 shrink-0 items-center justify-center"
          >
            <Icon className="size-4" name="lock" />
          </span>
          {ask.terms}
        </p>
      )}
      {ask.output ? <Folded text={ask.output} title="Output" /> : null}
    </>
  );
}

interface FootProps {
  act: Act;
  ask: Ask;
  docked?: boolean;
  ended: boolean;
  here: boolean;
  keyed: boolean;
  pick: (index: number) => void;
  picked: number | null;
  typing: number | null;
}

// How a waiting ask is answered: its options or a reply box, or where to answer it when not here.
function Foot(props: FootProps) {
  const { ask, docked, here } = props;
  if (ask.state !== "waiting") {
    return null;
  }
  if (docked && (ask.kind === "run" || !here)) {
    return <DockedFoot {...props} />;
  }
  if (here) {
    return <Options {...props} />;
  }
  return (
    <p className="bg-well text-muted flex items-start gap-3 rounded-xl px-3 py-2.5 text-[15px]">
      <span
        aria-hidden
        className="mt-px flex size-5 shrink-0 items-center justify-center"
      >
        <Icon className="size-4" name="lock" />
      </span>
      {onlyThere(ask)}
    </p>
  );
}

// One foot: zerod's own words on what approving means, whole and apart from the task's why, with the answer
// beside them (under them where the card is narrow). After the command, in the same scroll: Run is reached
// past the whole of it.
function DockedFoot({ ask, here, typing, picked, act, pick }: FootProps) {
  const sendTyped = useTyped(ask.id, typing, act);
  const terms = ask.kind === "run" && ask.terms;
  const lock = <Icon className="mt-px size-3.5 shrink-0" name="lock" />;
  return (
    <div className="flex flex-wrap items-end justify-end gap-x-4 gap-y-2">
      {terms ? (
        <p className="text-muted flex min-w-[min(100%,18rem)] flex-1 items-start gap-1.5 text-xs text-pretty wrap-anywhere">
          {lock}
          {ask.terms}
        </p>
      ) : null}
      {here ? (
        <>
          {/* The option that asks for words opens into its box, the others still there to pick. */}
          {typing !== null && (
            <div className="basis-full">
              <Words
                busy={picked === typing}
                onSend={sendTyped}
                placeholder={ask.options[typing]}
              />
            </div>
          )}
          <Answers
            open={typing}
            options={ask.options}
            pick={pick}
            picked={picked}
          />
        </>
      ) : (
        <p
          className={`text-muted flex items-start gap-1.5 text-xs text-pretty ${terms ? "max-w-64" : "flex-1"}`}
        >
          {!terms && lock}
          {onlyThere(ask)}
        </p>
      )}
    </div>
  );
}

// The words for the option that asks for them, sent as its answer.
function useTyped(id: string, typing: number | null, act: Act) {
  return useCallback(
    (text: string) =>
      typing !== null && act(typing, () => zero.answer(id, typing, text)),
    [id, typing, act]
  );
}

// An ask's options as rows, the one that asks for words open into its box; none, a reply box.
function Options({
  ask,
  docked,
  typing,
  picked,
  act,
  pick,
  keyed,
  ended,
}: FootProps) {
  const { id } = ask;
  const sendTyped = useTyped(id, typing, act);
  const reply = useCallback(
    (text: string) => act(null, () => zero.reply(id, text)),
    [id, act]
  );
  if (ask.options.length === 0) {
    return <Words busy={picked !== null} onSend={reply} placeholder="Reply" />;
  }
  return (
    <ol
      className={`flex flex-col ${docked ? "gap-1.5 pointer-coarse:gap-2" : "gap-2"}`}
    >
      {ask.options.map((option, index) =>
        typing === index ? (
          <li key={option}>
            <Words
              busy={picked === index}
              number={keyed ? index + 1 : undefined}
              onSend={sendTyped}
              placeholder={option}
            />
          </li>
        ) : (
          <li key={option}>
            <Row
              carry={carriesFocus(ask)}
              index={index}
              keyed={keyed}
              off={ended}
              pick={pick}
              picked={picked}
              tight={docked}
            >
              <span
                className={`text-[15px] ${wantsWords(option) ? "text-muted" : ""}`}
              >
                {option}
              </span>
              {notes(ask, index).map((note) => (
                <span className="text-muted text-[13px]" key={note}>
                  {note}
                </span>
              ))}
            </Row>
          </li>
        )
      )}
    </ol>
  );
}

// The task's own words on a docked card: one line, the rest on "More". The card grows upward, so no row under it
// moves. "More" shows only where words are cut.
function Why({ text }: { text: string }) {
  const [all, setAll] = useState(false);
  const [cut, setCut] = useState(false);
  const words = useRef<HTMLParagraphElement | null>(null);
  useLayoutEffect(() => {
    const el = words.current;
    if (!el) {
      return;
    }
    const measure = () => setCut(el.scrollHeight > el.clientHeight + 1);
    measure();
    // Opened or closed, it changes size; new words in its one line don't.
    const seen = new ResizeObserver(measure);
    seen.observe(el);
    const stop = onContent(el, measure);
    return () => {
      seen.disconnect();
      stop();
    };
  }, []);
  const toggle = useCallback(() => setAll((a) => !a), []);
  return (
    <div className="flex items-baseline gap-2">
      <p
        className={`text-muted min-w-0 flex-1 text-sm wrap-anywhere ${all ? "text-pretty whitespace-pre-wrap" : "line-clamp-1"}`}
        ref={words}
      >
        <Linked text={text} />
      </p>
      {cut || all ? (
        <button
          aria-expanded={all}
          className="text-muted hover:text-ink relative shrink-0 text-[13px] font-medium transition-colors duration-150 before:absolute before:-inset-x-3 before:-top-px before:-bottom-2"
          onClick={toggle}
          type="button"
        >
          {all ? "Less" : "More"}
        </button>
      ) : null}
    </div>
  );
}

// A docked run's answers, as buttons on one line: Run last, where the hand ends; the option that asks for words
// named without its "…". No numbers: no key picks a run.
// `open`: the option whose words box is open above them, left out here.
function Answers({
  options,
  open,
  picked,
  pick,
}: {
  options: string[];
  open: number | null;
  picked: number | null;
  pick: (index: number) => void;
}) {
  const button = (index: number) => (
    <Answer
      index={index}
      key={options[index]}
      label={options[index]}
      pick={pick}
      picked={picked}
    />
  );
  return (
    <div className="flex max-w-full flex-wrap justify-end gap-1">
      {options
        .slice(1)
        .map((_, index) => index + 1 !== open && button(index + 1))}
      {options.length > 0 && button(0)}
    </div>
  );
}

function Answer({
  index,
  label,
  picked,
  pick,
}: {
  index: number;
  label: string;
  picked: number | null;
  pick: (index: number) => void;
}) {
  const choose = useCallback(() => pick(index), [pick, index]);
  return (
    <button
      className={`relative h-8 rounded-lg px-3 text-sm font-medium transition-[scale,background-color,opacity] duration-150 ease-out active:scale-[0.96] disabled:cursor-default pointer-coarse:h-11 pointer-coarse:px-4 ${
        index === 0 ? "bg-knob text-on-knob" : "hover:bg-hover"
      } ${picked !== null && picked !== index ? "opacity-40" : ""}`}
      disabled={picked !== null}
      onClick={choose}
      type="button"
    >
      {label.replace(TRAILING_ELLIPSIS, "")}
    </button>
  );
}

// The seconds an ask that closes on its own has left, each second; null for one that doesn't.
function useLeft(at: string | undefined) {
  const until = at ? Date.parse(at) : Number.NaN;
  const [left, setLeft] = useState(() => secondsTo(until));
  useEffect(() => {
    setLeft(secondsTo(until));
    if (Number.isNaN(until)) {
      return;
    }
    const every = setInterval(() => setLeft(secondsTo(until)), 1000);
    return () => clearInterval(every);
  }, [until]);
  return left;
}
const secondsTo = (until: number) =>
  Number.isNaN(until)
    ? null
    : Math.max(0, Math.round((until - Date.now()) / 1000));

// A box's content changed (words in it, a line added), told before the frame is drawn: a box held to its size by its
// styles doesn't resize as they change, so a ResizeObserver isn't told. Gives back what stops it.
function onContent(el: Element, changed: () => void) {
  const watch = new MutationObserver(changed);
  watch.observe(el, { childList: true, characterData: true, subtree: true });
  return () => watch.disconnect();
}
const cutRight = (el: Element) =>
  el.scrollLeft + el.clientWidth < el.scrollWidth - 1;

// Once it runs, the command's box becomes a small terminal of one height: the command on the first line, the output
// beneath it following the newest line. Docked, the command is on the card's first row and the box holds three lines.
// Ended, the card is gone (showsRun): how it ended is the conversation's line.
function Run({ ask, docked }: { ask: Ask; docked?: boolean }) {
  const box = useRef<HTMLPreElement | null>(null);
  // Kept at its newest line as lines come.
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) {
      return;
    }
    const end = () => {
      el.scrollTop = el.scrollHeight;
    };
    end();
    return onContent(el, end);
  }, []);
  const output = ask.output?.replace(TRAILING_NEWLINE, "") ?? "";
  return (
    <>
      <figure aria-label="Output" className="shrink-0">
        <pre
          // Docked, long lines wrap, as the Mac's terminal: a sideways scrollbar would take one of its three lines.
          className={`${docked ? "h-[4.5rem] overflow-x-hidden py-1.5 leading-normal break-all whitespace-pre-wrap" : "h-40 py-2.5 leading-relaxed whitespace-pre"} border-stroke bg-sunk shrink-0 overflow-auto overscroll-contain rounded-xl border px-3 font-mono text-[13px]`}
          ref={box}
          // biome-ignore lint/a11y/noNoninteractiveTabindex: a scrolling output box takes keyboard focus so keys can scroll it (WCAG 2.1.1; Safari won't focus it alone); allowed by the user, 2026-12-04
          tabIndex={0}
        >
          {docked ? (
            output || <span className="text-faint">No output yet</span>
          ) : (
            <>
              <span className="text-muted">$ {ask.command}</span>
              {output ? `\n${output}` : ""}
            </>
          )}
        </pre>
      </figure>
      {!docked && <Stop ask={ask} />}
    </>
  );
}

// Stops a run under way. `quiet`: on a docked card's first row, as the Mac's (its word in red, no box).
function Stop({ ask, quiet }: { ask: Ask; quiet?: boolean }) {
  const [stopping, setStopping] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const carry = useCarried<HTMLButtonElement>();
  const { id } = ask;
  const stop = useCallback(() => {
    if (stopping) {
      return;
    }
    setStopping(true);
    setError(null);
    zero.cancelRun(id).catch((e) => {
      setStopping(false);
      setError(e instanceof Error ? e.message : String(e));
    });
  }, [stopping, id]);
  if (ask.state !== "running") {
    return null;
  }
  return (
    <>
      {error ? (
        <p
          className={`text-red text-[13px] ${quiet ? "shrink-0" : "-mt-2"}`}
          role="alert"
        >
          Zero couldn't stop it: {error}
        </p>
      ) : null}
      <button
        // aria-disabled, not disabled: a disabled button drops the focus.
        aria-disabled={stopping || undefined}
        className={
          quiet
            ? "text-red hover:bg-hover relative h-6 shrink-0 rounded-md px-2 text-[13px] font-medium transition-[scale,background-color,opacity] duration-150 ease-out before:absolute before:-inset-x-1 before:-inset-y-2.5 active:scale-[0.96] aria-disabled:opacity-50"
            : "hover:bg-hover h-11 self-end rounded-lg px-4 text-sm font-medium transition-[scale,background-color,opacity] duration-150 ease-out active:scale-[0.96] aria-disabled:opacity-50 aria-disabled:hover:bg-transparent md:h-8"
        }
        onClick={stop}
        ref={carry}
        type="button"
      >
        Stop
      </button>
    </>
  );
}

// Where a run under way is: about to start (the moment its pick can still be taken back), or running.
function RunPill({ ask }: { ask: Ask }) {
  return (
    <span className="bg-selected text-muted inline-flex h-[22px] shrink-0 items-center gap-1 rounded-full px-2 text-[12px] font-medium">
      <Icon className="size-3 animate-spin" name="loader" />
      {ask.state === "running" ? "Running" : "Starting"}
    </span>
  );
}

function Key({ number, chosen }: { number: number; chosen: boolean }) {
  return (
    <span
      aria-hidden
      className={`mt-px flex size-5 shrink-0 items-center justify-center rounded-md text-xs font-semibold tabular-nums ${
        chosen ? "bg-knob text-on-knob" : "bg-key text-ink"
      }`}
    >
      {chosen ? <Icon className="size-3" name="check" /> : String(number)}
    </span>
  );
}

function Words({
  number,
  placeholder,
  busy,
  onSend,
}: {
  number?: number;
  placeholder: string;
  busy: boolean;
  onSend: (text: string) => void;
}) {
  const [text, setText] = useState("");
  const submit = useCallback(
    (e: FormEvent) => {
      e.preventDefault();
      if (text.trim() && !busy) {
        onSend(text.trim());
      }
    },
    [text, busy, onSend]
  );
  const typed = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setText(e.target.value),
    []
  );
  return (
    <form
      className="bg-selected flex items-center gap-3 rounded-xl py-1.5 pr-1.5 pl-3"
      onSubmit={submit}
    >
      {number ? <Key chosen={false} number={number} /> : null}
      <input
        aria-label={placeholder.replace(ELLIPSIS_END, "")}
        // Picked ("Something else…"), it takes the words at once; a reply box that only showed waits on touch, where
        // the keyboard would rise over the card.
        autoFocus={
          number !== undefined || !matchMedia("(pointer: coarse)").matches
        }
        className="placeholder:text-faint h-9 min-w-0 flex-1 bg-transparent text-base outline-none focus-visible:outline-none md:text-[15px] pointer-coarse:text-base"
        data-1p-ignore
        onChange={typed}
        placeholder={placeholder}
        value={text}
      />
      <button
        className="bg-knob text-on-knob relative h-9 rounded-lg px-4 text-sm font-medium transition-[scale,opacity] duration-150 ease-out after:absolute after:inset-x-0 after:-inset-y-1 active:scale-[0.96] disabled:opacity-30 md:after:hidden"
        disabled={!text.trim() || busy}
        type="submit"
      >
        {busy ? "Sending…" : "Send"}
      </button>
    </form>
  );
}

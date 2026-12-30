import { Link } from "@tanstack/react-router";
import {
  type ChangeEvent,
  type ClipboardEvent,
  type FormEvent,
  type KeyboardEvent as KeyEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { ApprovalChanges } from "../files/change-step";
import { haptic } from "../lib/app-shell";
import { dockOrder } from "../lib/dock";
import { pageKey } from "../lib/keyboard";
import { carriesFocus, pickedDigit } from "../lib/keys";
import { linearCall } from "../lib/linear-call";
import { coarsePointer, narrow, reducedMotion } from "../lib/media";
import { firstWords } from "../lib/run-rules";
import { taskTo } from "../lib/task-url";
import { FILES, withFiles } from "../lib/tokens";
import { withKeys } from "../lib/with-keys";
import {
  type Approval,
  type Ask,
  askTask,
  knownSpace,
  type UploadWatch,
  useZero,
  zero,
} from "../lib/zero";
import {
  type Attached,
  Attachments,
  DropCover,
  keepFailure,
  openPreview,
  pastedFiles,
  takeFiles,
  type Upload,
  uploading,
  useFileDrop,
} from "./attachments";
import { LinearCall, LinearChange, LinearTitle } from "./linear-write";
import { Linked, RefsFor, Ticked } from "./prose";
import { Icon } from "./ui/icon";
import { button, field, primary, wordLink } from "./ui/look";
import { Spinner } from "./ui/spinner";

const TRAILING_ELLIPSIS = /(?<ellipsis>…|\.\.\.)$/u;
const TRAILING_NEWLINE = /\n$/u;

// An option that asks for words ("Something else…"): picked, it opens into a box with the same wording.
const wantsWords = (option: string) =>
  option.endsWith("…") || option.endsWith("...");
// An option as its row says it: no "…" on what is clicked.
const plain = (option: string) => option.replace(TRAILING_ELLIPSIS, "");

// What the task waits on, one at a time ("1 of 3"), answered in place: the provider's approvals first (the agent is
// held on them), then its asks: an option, the words an option asks for, or a reply where there are no options.
// `said`: the conversation's last words from the agent, which an ask about them needn't link back to.
// `onRoom`: told the height it takes over the page's end (0 with no card), for the conversation to keep under its last row.
export function AskCard({
  asks,
  approvals,
  session,
  said,
  onRoom,
}: {
  asks: Ask[];
  approvals: Approval[];
  session: string;
  said?: string;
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
      reducedMotion()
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
    // On the page at once, as its state takes a frame: the browser's strip over the card (placed by --dock) and the way
    // down move in the same frame as the card.
    const page = el.closest<HTMLElement>(".group\\/page");
    const foot = el.closest<HTMLElement>(".group\\/foot");
    let typing = false;
    const tell = () => {
      const px = el.offsetHeight + GAP;
      page?.style.setProperty("--dock", `${px}px`);
      // How far it slides down to fold (below): all of its card but the title line. A transform, so its room
      // above stays the same and nothing on the page moves as it folds.
      const card = el.querySelector("section > div");
      // Its title whole, however many lines it wraps to: what shows runs to the title's foot and its padding under.
      const heading = card?.querySelector("h2:not(.sr-only)");
      const shows = heading
        ? heading.getBoundingClientRect().bottom -
          (card as HTMLElement).getBoundingClientRect().top +
          UNDER
        : FOLDED;
      const fold =
        card instanceof HTMLElement
          ? Math.max(0, card.offsetHeight - Math.max(FOLDED, shows))
          : 0;
      // On the page, so what sits over the card slides with it (styles.css).
      page?.style.setProperty("--fold", `${fold}px`);
      room.current?.(typing ? px - fold : px);
    };
    // Typing in the composer on a touch screen folds it to its title: the keyboard leaves no room for both.
    const typed = () => {
      const at = document.activeElement;
      typing =
        coarsePointer() &&
        !!at?.matches("textarea") &&
        !!foot?.contains(at) &&
        !el.contains(at);
      foot?.toggleAttribute("data-typing", typing);
      tell();
    };
    // focusout comes before the focus has moved on: read in the next frame.
    const left = () => requestAnimationFrame(typed);
    typed();
    foot?.addEventListener("focusin", typed);
    foot?.addEventListener("focusout", left);
    const seen = new ResizeObserver(tell);
    seen.observe(el);
    return () => {
      seen.disconnect();
      foot?.removeEventListener("focusin", typed);
      foot?.removeEventListener("focusout", left);
      foot?.removeAttribute("data-typing");
      room.current?.(0);
      page?.style.removeProperty("--dock");
      page?.style.removeProperty("--fold");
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
    // Over the composer, never in its place (the user, 2026-12-23: an ask or a run mustn't keep them from typing), out
    // of the flow: the page keeps room for it (`onRoom`). Scrolled up from the end, it folds to its title line. As it
    // comes, it rises from the composer's top: what is still under that edge is cut.
    // Its most height, the Mac's AskDock.most: 45% of the page (146 px at least); past it, it scrolls inside.
    // ponytail: 45% of the window, not of the conversation's pane (a top bar taller).
    <div
      className="pointer-events-none absolute inset-x-0 bottom-[calc(100%+8px)] z-10 [clip-path:inset(-200px_-200px_0_-200px)]"
      ref={docked}
    >
      <section
        aria-label="Ask"
        className="ask-tab pointer-events-auto flex max-h-[max(146px,45dvh)] flex-col"
      >
        {/* Paper AskTray: one surface, radius 20, a 1 px border, the composer's shadow. Scrolled up from the end, it
            folds to its title line (styles.css, .ask-tab). */}
        <div className="ask-card border-border bg-elevated shadow-composer flex min-h-0 flex-col overflow-hidden rounded-[20px] border dark:shadow-none">
          {"ask" in card ? (
            <One
              ask={card.ask}
              docked
              key={card.id}
              pager={pager}
              said={said}
            />
          ) : (
            <Allow
              approval={card.approval}
              key={card.id}
              pager={pager}
              session={session}
            />
          )}
        </div>
      </section>
    </div>
  );
}

// Between the card and the composer (its `bottom`).
const GAP = 8;
// What shows of a folded card: at least its title line (23 px) with 12 px above and under it, and the card's edge;
// a title on two lines shows whole, with the same room under it.
const FOLDED = 48;
const UNDER = 13;

// Docked, a card is as short as what must be read lets it be: its rows closer, its title, "About" and the pager on
// one line. The inbox's card keeps its room.
const tight = "ask-body gap-2 p-2 pt-3 *:first:px-2.5";
// "1 of 3" at the end of the title's line. Its buttons are 24 px to see; their tap area reaches up into the card's
// padding, not down onto the line under them.
const turn =
  "relative flex size-6 items-center justify-center rounded-md before:absolute before:-inset-x-2 before:-top-3 before:-bottom-1 hover:bg-hover disabled:opacity-30";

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
  "rounded-sm text-base leading-6 font-semibold text-balance outline-offset-2";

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
        haptic("success");
      } catch (e) {
        setPicked(null);
        setError(e instanceof Error ? e.message : String(e));
        haptic("error");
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
    <RefsFor task={session} words={[approval.title, approval.reason]}>
      <div className={`flex min-h-0 flex-col ${tight}`} data-ask>
        <div className="flex shrink-0 flex-col gap-0.5">
          <div className="flex items-start justify-between gap-2">
            <h2 className={heading} ref={title} tabIndex={-1}>
              <Linked text={question} />
            </h2>
            {pager}
          </div>
          {reason ? <Why text={reason} /> : null}
        </div>
        <div className="flex min-h-0 flex-col gap-2 empty:hidden">
          {approval.command ? <Folded text={approval.command} /> : null}
          <ApprovalChanges changes={approval.changes} cwd={approval.cwd} />
        </div>
        <ol className={`${rows} shrink-0`}>
          {approval.choices.map((choice, index) => (
            <li key={choice.id}>
              <Row
                carry={carriesFocus(approval)}
                index={index}
                pick={pick}
                picked={picked}
              >
                {choice.label}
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
    </RefsFor>
  );
}

// A run's command, whole: what the user approves is what runs, so nothing of it is folded or scrolled away. Long
// lines wrap, spaces too; a wrapped line's rest is indented by a mark, so it doesn't read as a line of its own.
// Drawn left to right whatever its characters are: the order on the card is the order of the bytes.
function Whole({ text, docked }: { text: string; docked?: boolean }) {
  return (
    <figure aria-label="Command" className="shrink-0">
      <pre
        className={`border-border-subtle bg-code rounded-xl border px-3.5 font-mono text-[12px] leading-5 ${docked ? "py-1.5" : "py-2.5"}`}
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
  const fold = narrow() ? 4 : 8;
  // A line running past the box fades at its edge until scrolled to its end: what's cut off is still to read.
  const code = useRef<HTMLPreElement | null>(null);
  const [more, setMore] = useState(false);
  // Every line in view: it scrolls sideways alone. WebKit leaves the sideways scrollbar out of its height (as codeText,
  // prose.tsx), so the bar takes the room under the lines, and would bring a vertical one.
  const [fits, setFits] = useState(false);
  const measure = useCallback(() => {
    const el = code.current;
    if (el) {
      setMore(cutRight(el));
      setFits(el.scrollHeight <= el.offsetHeight);
    }
  }, []);
  const toggle = useCallback(() => setAll((a) => !a), []);
  // Measured again as what's shown in it changes (the words, or all of them: the box's own size may not), and as the
  // card squeezes it.
  useLayoutEffect(() => {
    const el = code.current;
    if (!el) {
      return;
    }
    measure();
    const stop = onContent(el, measure);
    const sized = new ResizeObserver(measure);
    sized.observe(el);
    return () => {
      stop();
      sized.disconnect();
    };
  }, [measure]);
  return (
    // However much else the card holds, one line and its scrollbar stay in view (34 px), and the button's room.
    <div
      className={`border-border-subtle bg-code flex flex-col rounded-xl border pt-2.5 ${lines.length > fold ? "min-h-[72px]" : "min-h-[46px]"}`}
    >
      {title ? (
        <p
          className="mb-1.5 shrink-0 truncate px-3.5 text-sm font-medium"
          title={title}
        >
          {title}
        </p>
      ) : null}
      <pre
        className="min-h-[34px] overflow-auto overscroll-contain px-3.5 pb-3.5 font-mono text-[12px] leading-5 whitespace-pre data-fits:overflow-y-hidden data-more:[mask-image:linear-gradient(to_left,transparent,black_48px)]"
        data-fits={fits || undefined}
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
          className="text-muted hover:text-ink relative mx-3.5 mb-2.5 shrink-0 self-start text-xs font-medium before:absolute before:-inset-x-2 before:-inset-y-2 pointer-coarse:before:-inset-y-3.5"
          onClick={toggle}
          type="button"
        >
          {all ? "Show less" : `Show all ${lines.length} lines`}
        </button>
      )}
    </div>
  );
}

// The rows of a card's answers. Bled into the card's padding by their own inset, so their words line up with the
// title's and their corners are the card's less that inset (16 - 8).
const rows = "flex flex-col gap-1";
// One row for every answer a card gives: an option, a run's Run or Don't run, an approval's choice, and the box an
// option that asks for words opens into (Words). Paper AskTray's option: 36 px at least (44 on touch), radius 12,
// filled under the pointer or the focus and when picked.
const row =
  "flex min-h-9 w-full items-start gap-2.5 rounded-xl border border-transparent px-2.5 py-2 text-left text-sm leading-5 pointer-coarse:min-h-11 pointer-coarse:py-2.5 pointer-coarse:text-base";
// An option that asks for words ("Something else…"): the reply field, a hairline round it.
const open = "!border-border-subtle mt-1 min-h-11 items-center";

// An answer's row; `keyed` false (no digit picks it), its key's room isn't kept, as no row on the card has one.
function Row({
  index,
  keyed = true,
  picked,
  carry,
  pick,
  words,
  children,
}: {
  index: number;
  keyed?: boolean;
  picked: number | null;
  carry?: boolean;
  pick: (index: number) => void;
  // It opens a box to type in ("Something else"): outlined.
  words?: boolean;
  children: ReactNode;
}) {
  const ref = useCarried<HTMLButtonElement>(carry);
  const chosen = picked === index;
  const choose = useCallback(() => pick(index), [pick, index]);
  return (
    <button
      className={`${row} ${words ? open : ""} enabled:hover:bg-hover focus-visible:bg-hover transition-opacity duration-150 ease-out disabled:cursor-default ${chosen ? "!bg-hover" : ""} ${picked !== null && !chosen ? "opacity-50" : ""}`}
      disabled={picked !== null}
      onClick={choose}
      ref={index === 0 ? ref : undefined}
      type="button"
    >
      {keyed ? <Key chosen={chosen} number={index + 1} /> : null}
      {/* The note after the label on one line (cut) on a desktop, under it on a phone (Paper AskTray). */}
      <span className="flex min-w-0 flex-1 flex-col gap-px md:flex-row md:items-baseline md:gap-2.5 md:*:last:truncate">
        {children}
      </span>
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
  digits = true,
}: {
  ask: Ask;
  task?: string;
  said?: string;
  docked?: boolean;
  pager?: ReactNode;
  // False where another card has the number keys (an issue's worker's ask, under the dock's).
  digits?: boolean;
}) {
  const { picked, error, act } = usePick(ask.id);
  const [typing, setTyping] = useState<number | null>(null);
  // A Linear write says itself (LinearChange): zerod's sentence would say it twice.
  const body = ask.linear ? "" : ask.body;

  const always = useAlways(ask);
  const pick = useCallback(
    (index: number) => {
      if (picked !== null) {
        return;
      }
      if (always && index === ask.options.length) {
        return act(index, () => zero.alwaysRun(ask.id, always));
      }
      if (wantsWords(ask.options[index])) {
        return setTyping(index);
      }
      act(index, () => zero.choose(ask.id, index));
    },
    [picked, ask, act, always]
  );

  // A run is picked where its options are, under its whole command: a number key would approve one scrolled away. Its
  // rows draw no digit then (C-14).
  const keyed = digits && ask.kind !== "run";
  useNumberKeys(keyed ? ask.options.length : 0, pick);

  const title = useCarriedHeading(ask);
  const fold = useCallback(() => setTyping(null), []);

  // A run picked: about to start, or running. Ended, its card is gone.
  const live = ask.kind === "run" && ask.state !== "waiting";

  return (
    <RefsFor task={askTask(ask)} words={[ask.title, ask.body]}>
      <div
        className={`flex min-h-0 flex-col overflow-y-auto overscroll-contain ${docked ? tight : "gap-4 p-4 md:p-5"}`}
        data-ask
      >
        <Head
          // A Linear write names its issue on the card: an "About" line would say it twice.
          about={ask.linear ? null : <About ask={ask} said={said} />}
          ask={ask}
          body={body}
          docked={docked}
          live={live}
          pager={pager}
          state={live ? <RunPill ask={ask} /> : null}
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
          always={always?.words}
          ask={ask}
          docked={docked}
          fold={fold}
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
    </RefsFor>
  );
}

type Act = ReturnType<typeof usePick>["act"];

// What an option's row says under its words: what picking it does, and why the first is the one recommended (that one
// also marked Recommended beside its words).
const notes = (ask: Ask, index: number) =>
  [ask.consequences?.[index], index === 0 ? ask.why : null]
    .filter(Boolean)
    .join(" · ");
const recommended = (ask: Ask, index: number) => index === 0 && !!ask.why;

// What it's about, as on the Mac: a link to those words in its conversation, unless they're just above.
// A line of its own under the title, its link whole: cut, it read as a sentence broken off.
function About({ ask, said }: { ask: Ask; said?: string }) {
  if (!ask.about || ask.about.item === said) {
    return null;
  }
  return (
    <p className="text-muted text-[13px] text-pretty wrap-anywhere">
      About{" "}
      <Link
        className={wordLink}
        hash={ask.about.item}
        // The ask it came from, for the conversation's way back to it ("Back to the ask").
        state={{ ask: ask.id } as never}
        {...taskTo(askTask(ask))}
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
  const named = ask.linear ? (
    <LinearTitle write={ask.linear} />
  ) : (
    <Linked text={ask.title} />
  );
  if (docked && live) {
    const command = ask.command ?? ask.title;
    return (
      // Under way, a docked run is two rows: that it runs, its command's first line and Stop; then the last of what
      // it printed. Smaller than the card that asked, so starting it moves nothing up.
      <div className="flex h-8 items-center gap-2.5 pr-0.5 pl-1.5">
        <h2 className="sr-only">{ask.title}</h2>
        <RunPill ask={ask} />
        <span
          className="min-w-0 flex-1 truncate font-mono text-[12px] leading-5"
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
        <div className="flex items-start gap-2">
          <h2 className={`${heading} min-w-0 flex-1`} ref={title} tabIndex={-1}>
            {named}
          </h2>
          <span className="flex h-6 shrink-0 items-center gap-2 empty:hidden">
            {state}
            {pager}
          </span>
        </div>
        {about}
        {body ? <Why text={body} /> : null}
      </div>
    );
  }
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-start justify-between gap-3">
        <h2 className={heading} ref={title} tabIndex={-1}>
          {named}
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
  if (ask.linear) {
    return (
      <>
        <LinearChange write={ask.linear} />
        {ask.command ? <Call text={ask.command} /> : null}
      </>
    );
  }
  // A Linear call zerod couldn't say in words: read back here, the call itself folded under it.
  const changes = ask.command ? linearCall(ask.command) : null;
  if (changes && ask.command) {
    return (
      <>
        <LinearCall changes={changes} />
        <Call text={ask.command} />
      </>
    );
  }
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
      {!docked && ask.kind === "run" && (ask.terms || ask.review) && (
        <p className="bg-well flex items-start gap-3 rounded-xl px-3 py-2.5 text-sm leading-relaxed text-pretty wrap-anywhere">
          <span
            aria-hidden
            className="mt-px flex size-5 shrink-0 items-center justify-center"
          >
            <Icon className="size-4" name="lock" />
          </span>
          <span className="flex flex-col gap-1">
            {ask.terms ? <span>{ask.terms}</span> : null}
            {ask.review ? (
              <span className="text-muted">
                <Review text={ask.review} />
              </span>
            ) : null}
          </span>
        </p>
      )}
      {ask.output ? <Folded text={ask.output} title="Output" /> : null}
    </>
  );
}

// The call a write makes, as the user approves it, folded under the card's words until "Show the call".
function Call({ text }: { text: string }) {
  const [shown, setShown] = useState(false);
  const toggle = useCallback(() => setShown((o) => !o), []);
  return (
    <>
      <button
        aria-expanded={shown}
        className="text-muted hover:text-ink relative flex shrink-0 items-center gap-1 self-start text-xs font-medium before:absolute before:-inset-x-2 before:-inset-y-2 pointer-coarse:before:-inset-y-3.5"
        onClick={toggle}
        type="button"
      >
        <Icon
          className={`size-3 transition-transform duration-150 ${shown ? "rotate-90" : ""}`}
          name="chevron-right"
        />
        Show the call
      </button>
      {/* Its own height in the card, which scrolls past its most: never squeezed to a line. */}
      {shown ? (
        <div className="flex shrink-0 flex-col">
          <Folded text={text} />
        </div>
      ) : null}
    </>
  );
}

interface FootProps {
  act: Act;
  // A plain run's first words: "Always run commands starting with" them, a row after Run.
  always?: string;
  ask: Ask;
  docked?: boolean;
  // The box for words folded back to its row.
  fold: () => void;
  keyed: boolean;
  pick: (index: number) => void;
  picked: number | null;
  typing: number | null;
}

// How a waiting ask is answered: its options or a reply box.
function Foot(props: FootProps) {
  const { ask, docked } = props;
  if (ask.state !== "waiting") {
    return null;
  }
  if (docked && ask.kind === "run") {
    return <DockedFoot {...props} />;
  }
  return <Options {...props} />;
}

// Docked, a run's foot: zerod's own words on what approving means, whole and apart from the task's why, then its
// answers as the rows every card has. After the command, in the same scroll: Run is reached past the whole of it.
function DockedFoot(props: FootProps) {
  const { ask } = props;
  const lock = <Icon className="mt-px size-3.5 shrink-0" name="lock" />;
  return (
    <>
      {ask.kind === "run" && (ask.terms || ask.review) ? (
        <p className="text-muted flex items-start gap-1.5 text-xs text-pretty wrap-anywhere">
          {lock}
          <span className="flex flex-col gap-0.5">
            {ask.terms ? <span>{ask.terms}</span> : null}
            {ask.review ? (
              <span>
                <Review text={ask.review} />
              </span>
            ) : null}
          </span>
        </p>
      ) : null}
      <Options {...props} />
    </>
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
  typing,
  picked,
  act,
  pick,
  keyed,
  fold,
  always,
}: FootProps) {
  const { id, device } = ask;
  // Its files kept on the machine the ask's task runs on.
  const upload = useCallback(
    (file: File, sending?: UploadWatch) => zero.upload(file, device, sending),
    [device]
  );
  const sendTyped = useTyped(id, typing, act);
  const reply = useCallback(
    (text: string) => act(null, () => zero.reply(id, text)),
    [id, act]
  );
  if (ask.options.length === 0) {
    return (
      <div className={rows}>
        <Words
          busy={picked !== null}
          onSend={reply}
          placeholder="Reply"
          upload={upload}
        />
      </div>
    );
  }
  const items = ask.options.map((option, index) =>
    typing === index ? (
      <li key={option}>
        <Words
          busy={picked === index}
          fold={fold}
          number={keyed ? index + 1 : undefined}
          onSend={sendTyped}
          opened
          placeholder={plain(option)}
          upload={upload}
        />
      </li>
    ) : (
      <li key={option}>
        <Row
          carry={carriesFocus(ask)}
          index={index}
          keyed={keyed}
          pick={pick}
          picked={picked}
          words={wantsWords(option)}
        >
          {/* An option that asks for words reads as its box's placeholder: picked, the box takes its place. */}
          <span
            className={
              wantsWords(option)
                ? "text-faint"
                : "flex shrink-0 items-center gap-1.5"
            }
          >
            {plain(option)}
            {recommended(ask, index) ? (
              <span className="text-muted text-[12px]">Recommended</span>
            ) : null}
          </span>
          {notes(ask, index) ? (
            <span className="text-faint">{notes(ask, index)}</span>
          ) : null}
        </Row>
      </li>
    )
  );
  // After Run, the run with its rule.
  if (always) {
    items.splice(
      1,
      0,
      <li key="always">
        <Row
          index={ask.options.length}
          keyed={false}
          pick={pick}
          picked={picked}
        >
          <span className="shrink-0">
            Always run commands starting with{" "}
            <code className="font-mono text-[13px]">{always}</code>
          </span>
          <span className="text-faint">
            In this task's workspace, from now on
          </span>
        </Row>
      </li>
    );
  }
  return <ol className={rows}>{items}</ol>;
}

// Why Zero asks about this run, said as a sentence: zerod's reason ("`bash` runs other programs: …") ends with none.
const END = /[.!?]$/u;
function Review({ text }: { text: string }) {
  const said = text.trim();
  return <Ticked text={END.test(said) ? said : `${said}.`} />;
}

// The run rule a plain run's card offers: its first words, in its task's workspace. None for another Mac's run (its
// rules are that Mac's) or a command that always asks.
function useAlways(ask: Ask) {
  const workspace = useZero((s) =>
    knownSpace(
      s.tasks.find((t) => t.id === askTask(ask))?.workspace,
      s.workspaces
    )
  );
  const words =
    ask.kind === "run" && !ask.device && ask.command
      ? firstWords(ask.command)
      : null;
  return useMemo(
    () => (words ? { words, workspace } : null),
    [words, workspace]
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
        className={`text-muted min-w-0 flex-1 text-[13px] wrap-anywhere ${all ? "text-pretty whitespace-pre-wrap" : "line-clamp-1"}`}
        ref={words}
      >
        <Linked text={text} />
      </p>
      {cut || all ? (
        <button
          aria-expanded={all}
          className="text-muted hover:text-ink relative shrink-0 text-[13px] font-medium before:absolute before:-inset-x-3 before:-top-px before:-bottom-2"
          onClick={toggle}
          type="button"
        >
          {all ? "Less" : "More"}
        </button>
      ) : null}
    </div>
  );
}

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
          className={`${docked ? "text-muted h-20 overflow-x-hidden break-all whitespace-pre-wrap" : "border-border-subtle h-40 border whitespace-pre"} bg-code shrink-0 overflow-auto overscroll-contain rounded-xl px-3.5 py-2.5 font-mono text-[12px] leading-5`}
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
      {ask.askpass ? <Password ask={ask} /> : null}
      {!docked && <Stop ask={ask} />}
    </>
  );
}

// The run's sudo asking for the user's password: zerod's words over a password field. The password goes to that sudo
// alone (zerod's askpass); Cancel fails it. A wrong one, and sudo asks again.
function Password({ ask }: { ask: Ask }) {
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { id } = ask;
  const give = useCallback(
    (password?: string) => {
      setBusy(true);
      setError(null);
      zero
        .runPassword(id, password)
        .then(
          () => setText(""),
          (e) => setError(e instanceof Error ? e.message : String(e))
        )
        .finally(() => setBusy(false));
    },
    [id]
  );
  const typed = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setText(e.target.value),
    []
  );
  const cancel = useCallback(() => give(), [give]);
  const submit = useCallback(
    (e: FormEvent) => {
      e.preventDefault();
      if (text && !busy) {
        give(text);
      }
    },
    [text, busy, give]
  );
  return (
    <form className="flex shrink-0 flex-col gap-2" onSubmit={submit}>
      <label className="flex flex-col gap-1.5 text-sm">
        <span className="text-muted">{ask.askpass}</span>
        <input
          // Not "off", which password managers ignore: the Mac's password isn't saved under the console's site.
          autoComplete="new-password"
          // On touch it waits for a tap: the keyboard would rise over the card.
          autoFocus={!coarsePointer()}
          className={`${field} font-mono`}
          onChange={typed}
          spellCheck={false}
          type="password"
          value={text}
        />
      </label>
      {error ? (
        <p className="text-red text-[13px]" role="alert">
          {error}
        </p>
      ) : null}
      <div className="flex justify-end gap-2">
        <button
          className={button}
          disabled={busy}
          onClick={cancel}
          type="button"
        >
          Cancel
        </button>
        <button className={primary} disabled={busy || !text} type="submit">
          Send
        </button>
      </div>
    </form>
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
            ? "text-danger hover:bg-hover relative h-8 shrink-0 rounded-full px-3 text-sm font-medium transition-opacity duration-150 ease-out before:absolute before:-inset-x-1 before:-inset-y-1.5 aria-disabled:opacity-50"
            : "hover:bg-hover h-11 self-end rounded-lg px-4 text-sm font-medium transition-opacity duration-150 ease-out aria-disabled:opacity-50 aria-disabled:hover:bg-transparent md:h-8"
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
    <span className="bg-chip text-muted inline-flex h-6 shrink-0 items-center gap-1.5 rounded-full pr-2.5 pl-2 text-[12px] font-medium">
      <Spinner />
      {ask.state === "running" ? "Running" : "Starting"}
    </span>
  );
}

// The digit that picks a row, quiet beside its words (the Mac shows its keys the same size on every row); past 9 none
// picks, and its room stays so the words line up. Picked, a tick in its place.
function Key({ number, chosen }: { number: number; chosen: boolean }) {
  let mark: ReactNode = number <= 9 ? number : null;
  if (chosen) {
    mark = <Icon className="text-ink size-3.5" name="check" />;
  }
  return (
    <span
      aria-hidden
      className="bg-chip text-muted flex h-5 min-w-5 shrink-0 items-center justify-center rounded-md px-1.5 text-[12px] leading-4 tabular-nums pointer-coarse:h-6 pointer-coarse:min-w-6"
    >
      {mark}
    </span>
  );
}

// The box for words: an option that asks for them, opened in its own row's place, the same row with a caret; or a
// reply where there are no options. Files come in by paste, drop or the paperclip, as the composer takes them, their
// tiles in the box under the words; sent, they go as their paths after the words (lib/tokens withFiles). Send shows
// once there are words or files, and waits for every file to be kept. Enter sends, Shift+Enter is a new line (on touch
// the return key is a new line and Send sends); Esc folds an empty box back to its row, and leaves a full one.
function Words({
  number,
  opened,
  placeholder,
  busy,
  onSend,
  fold,
  upload,
}: {
  number?: number;
  opened?: boolean;
  placeholder: string;
  busy: boolean;
  onSend: (text: string) => void;
  fold?: () => void;
  upload: Upload;
}) {
  const [text, setText] = useState("");
  const [files, setFiles] = useState<Attached[]>([]);
  // Why the last attach left a file out: too large, or not a kind taken.
  const [refused, setRefused] = useState<string | null>(null);
  // Send pressed while files still upload: it goes once they're kept.
  const [waiting, setWaiting] = useState(false);
  const box = useRef<HTMLTextAreaElement | null>(null);
  const picker = useRef<HTMLInputElement | null>(null);
  const words = text.trim();
  const settle = useCallback(
    (id: string, change: Partial<Attached>) =>
      setFiles((all) =>
        all.map((a) => (a.id === id ? { ...a, ...change } : a))
      ),
    []
  );
  // A failed upload's Retry: the same file again, from the parts not yet kept.
  const retry = useCallback(
    (id: string) => {
      const failed = files.find((a) => a.id === id);
      if (failed) {
        settle(id, uploading(failed.file, id, upload, settle));
      }
    },
    [files, upload, settle]
  );
  const attach = useCallback(
    (list: Iterable<File>) => {
      const { added, refused: why } = takeFiles(list, upload, settle);
      setRefused(why);
      setFiles((all) => [...all, ...added]);
      box.current?.focus();
      return added.length > 0;
    },
    [upload, settle]
  );
  const remove = useCallback((id: string) => {
    setFiles((all) =>
      all.filter((a) => {
        if (a.id === id) {
          a.stop?.abort();
          if (a.preview) {
            URL.revokeObjectURL(a.preview);
          }
        }
        return a.id !== id;
      })
    );
    setRefused(null);
    box.current?.focus();
  }, []);
  const tileClick = useCallback(
    (id: string) => {
      const preview = files.find((a) => a.id === id)?.preview;
      if (preview) {
        openPreview(preview);
      }
    },
    [files]
  );
  const { dropping, handlers } = useFileDrop(true, attach);
  const send = useCallback(async () => {
    if (!(words || files.length) || busy || waiting) {
      return;
    }
    setWaiting(true);
    try {
      const paths = await Promise.all(files.map((a) => a.kept));
      onSend(withFiles(words, paths));
    } catch {
      // A file not kept: its tile and the line under the box say why; removed, Send goes on.
    } finally {
      setWaiting(false);
    }
  }, [words, files, busy, waiting, onSend]);
  const submit = useCallback(
    (e: FormEvent) => {
      e.preventDefault();
      send();
    },
    [send]
  );
  const typed = useCallback(
    (e: ChangeEvent<HTMLTextAreaElement>) => setText(e.target.value),
    []
  );
  const key = useCallback(
    (e: KeyEvent<HTMLTextAreaElement>) => {
      if (e.nativeEvent.isComposing) {
        return;
      }
      if (e.key === "Enter" && !e.shiftKey && !coarsePointer()) {
        e.preventDefault();
        send();
      } else if (e.key === "Escape") {
        e.stopPropagation();
        if (!(text || files.length) && fold) {
          // The focus back on the row it folds into (its list item stays; its child changes).
          const item = e.currentTarget.closest("li");
          fold();
          requestAnimationFrame(() => item?.querySelector("button")?.focus());
        } else {
          e.currentTarget.blur();
        }
      }
    },
    [send, text, files, fold]
  );
  const paste = useCallback(
    (e: ClipboardEvent<HTMLTextAreaElement>) => {
      if (attach(pastedFiles(e.clipboardData))) {
        e.preventDefault();
      }
    },
    [attach]
  );
  const picked = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => {
      attach(e.target.files ?? []);
      e.target.value = "";
    },
    [attach]
  );
  const choose = useCallback(() => picker.current?.click(), []);
  // One line to start, growing with the words up to eight, then scrolling inside. Fit again only when its words
  // changed: the card draws again with each line a run prints.
  const fitTo = useRef<string | null>(null);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el || el.value === fitTo.current) {
      return;
    }
    fitTo.current = el.value;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
  });
  const problem = refused ?? keepFailure(files);
  return (
    <form
      // Its edge as the outlined row it opens from, solid now (a box to type in): the same height, nothing moves.
      className={`${row} ${open} relative`}
      onSubmit={submit}
      {...handlers}
    >
      {number ? <Key chosen={false} number={number} /> : null}
      <div className="flex min-w-0 flex-1 flex-col gap-2">
        <textarea
          aria-label={placeholder}
          // Picked ("Something else…"), it takes the words at once; a reply box that only showed waits on touch, where
          // the keyboard would rise over the card.
          autoFocus={opened || !coarsePointer()}
          className="placeholder:text-faint block max-h-[8lh] min-h-5 w-full resize-none bg-transparent leading-5 outline-none focus-visible:outline-none pointer-coarse:min-h-6 pointer-coarse:leading-6"
          data-1p-ignore
          onChange={typed}
          onKeyDown={key}
          onPaste={paste}
          placeholder={placeholder}
          readOnly={waiting}
          ref={box}
          rows={1}
          value={text}
        />
        <Attachments
          click={tileClick}
          remove={remove}
          retry={retry}
          shown={files}
        />
        {problem ? (
          <p className="text-red text-[13px]" role="alert">
            {problem}
          </p>
        ) : null}
      </div>
      <button
        aria-label="Attach files"
        className="text-muted hover:text-ink hover:bg-hover relative -my-0.5 flex size-6 shrink-0 items-center justify-center rounded-md before:absolute before:-inset-x-1 before:-inset-y-[5px] pointer-coarse:-my-1 pointer-coarse:size-8"
        onClick={choose}
        title="Attach files"
        type="button"
      >
        <Icon className="size-[15px]" name="paperclip" />
      </button>
      <input
        accept={FILES ? undefined : "image/*,video/*"}
        hidden
        multiple
        onChange={picked}
        ref={picker}
        type="file"
      />
      {/* Paper AskTray's Send: 32 px round, quiet until there's something to send. */}
      <button
        aria-label="Send"
        className="bg-primary text-on-primary disabled:bg-chip disabled:text-faint relative -my-1.5 -mr-1.5 flex size-8 shrink-0 items-center justify-center rounded-full transition-colors duration-150 ease-out before:absolute before:-inset-1 active:brightness-90"
        disabled={!(words || files.length) || busy || waiting}
        title={waiting ? "Waiting for the files to upload" : "Send"}
        type="submit"
      >
        <Icon className="size-[18px]" name="arrow-up" />
      </button>
      {dropping ? <DropCover round="rounded-xl" /> : null}
    </form>
  );
}

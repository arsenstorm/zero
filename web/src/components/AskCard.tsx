import { Link } from "@tanstack/react-router";
import { Icon } from "./ui/icon";
import { type FormEvent, type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import { type Approval, type Ask, askTask, useZero, zero } from "../lib/zero";
import { ApprovalChanges } from "../files/ChangeStep";
import { pickedDigit } from "../lib/keys";
import { Linked } from "./Prose";

// An option that asks for words ("Something else…"): picked, it opens into a box with the same wording.
const wantsWords = (option: string) => option.endsWith("…") || option.endsWith("...");

// What the task waits on, one at a time ("1 of 3"), answered in place: the provider's approvals first (the agent is
// held on them), then its asks: an option, the words an option asks for, or a reply where there are no options.
// `said`: the conversation's last words from the agent, which an ask about them needn't link back to. `strip`: the
// queue's strip sits between it and the composer.
export function AskCard({ asks, approvals, session, said, strip }: { asks: Ask[]; approvals: Approval[]; session: string; said?: string; strip?: boolean }) {
  const [index, setIndex] = useState(0);
  const cards = [...approvals.map((a) => ({ id: a.id, approval: a })), ...asks.map((a) => ({ id: a.id, ask: a }))];
  const at = Math.min(index, cards.length - 1);
  const card = cards[at];
  if (!card) return null;
  return (
    // Docked under the composer, as on the Mac: inset from its sides, its foot tucked behind it. Over the queue's strip,
    // inset within the strip's sides, so none of its foot shows beside the strip's.
    <section aria-label="Ask" className={`${strip ? "mx-6 md:mx-7" : "mx-3"} relative -mb-9 flex max-h-[70dvh] flex-col overflow-hidden rounded-2xl border border-stroke bg-sidebar pb-9`}>
      {cards.length > 1 && (
        <div className="flex shrink-0 items-center justify-end gap-1 border-b border-stroke px-2 py-1 text-[13px] text-muted tabular-nums">
          <button type="button" aria-label="Previous ask" disabled={at === 0} onClick={() => setIndex(at - 1)} className="relative flex size-8 items-center justify-center rounded-md transition-colors duration-150 before:absolute before:-inset-1.5 hover:bg-hover disabled:opacity-30">
            <Icon name="chevron-right" className="rotate-180 size-4" />
          </button>
          {at + 1} of {cards.length}
          <button type="button" aria-label="Next ask" disabled={at === cards.length - 1} onClick={() => setIndex(at + 1)} className="relative flex size-8 items-center justify-center rounded-md transition-colors duration-150 before:absolute before:-inset-1.5 hover:bg-hover disabled:opacity-30">
            <Icon name="chevron-right" className="size-4" />
          </button>
        </div>
      )}
      {"ask" in card ? <One key={card.id} ask={card.ask} said={said} /> : <Allow key={card.id} approval={card.approval} session={session} />}
    </section>
  );
}

// An answer given from inside a card (its row focused): the next ask's first row takes the focus as it comes, so the
// next answer doesn't start again from the top of the page. When: a card that comes later has nothing to do with it.
let carried = 0;
// Only from the keyboard (a visible focus): a click focuses a row in Chrome too, and a stray Enter would then answer.
const remember = () => (carried = document.activeElement?.matches("[data-ask] :focus-visible") ? Date.now() : 0);

// The control that comes in its place takes the focus: an ask's first row, or a run's Stop. Checked on each render: a
// run's button shows only once it starts.
function useCarried<T extends HTMLButtonElement>() {
  const ref = useRef<T>(null);
  useEffect(() => {
    const lost = !document.activeElement || document.activeElement === document.body;
    if (ref.current && !ref.current.disabled && lost && Date.now() - carried < 3000) {
      carried = 0;
      ref.current.focus();
    }
  });
  return ref;
}

// A pick in flight: its row shows a spinner; refused, the error shows and the rows come back.
// `id`: the ask's or approval's. Answered, its card goes at once (zero.guess); refused, it comes back, and the store
// keeps why for it.
function usePick(id: string) {
  const [picked, setPicked] = useState<number | null>(null);
  const [failed, setError] = useState<string | null>(null);
  const kept = useZero((s) => s.answerRefused?.[id]);
  const error = failed || kept || null;
  async function act(index: number | null, run: () => Promise<unknown>) {
    setPicked(index ?? -1);
    setError(null);
    remember();
    try {
      await run();
    } catch (e) {
      setPicked(null);
      setError(e instanceof Error ? e.message : String(e));
    }
  }
  return { picked, error, act };
}

// 1 to 9 pick a row, as on the Mac, unless the user is typing somewhere.
function useNumberKeys(count: number, pick: (index: number) => void) {
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement;
      const n = pickedDigit(e);
      if (!n || target.closest("input, textarea, [contenteditable]")) return;
      if (n <= count) pick(n - 1);
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  });
}

// The Mac's ApprovalCard: "Allow this command?", the agent's reason, the command, and the provider's choices.
function Allow({ approval, session }: { approval: Approval; session: string }) {
  const { picked, error, act } = usePick(approval.id);
  const pick = (index: number) => {
    if (picked === null) act(index, () => zero.decide(session, approval.id, approval.choices[index].id));
  };
  useNumberKeys(approval.choices.length, pick);
  const question = approval.command
    ? "Allow this command?"
    : approval.changes.length
      ? approval.changes.length === 1 ? "Allow this change?" : "Allow these changes?"
      : approval.title.endsWith("?") ? approval.title : `${approval.title}?`;
  const reason = approval.reason?.trim() && !approval.title.toLowerCase().includes(approval.reason.trim().toLowerCase()) ? approval.reason.trim() : null;
  // Its question and choices always in view: only the lines of what it would run give way, folded, and scroll in their
  // box.
  return (
    <div data-ask className="flex min-h-0 flex-col gap-4 p-4 md:p-5">
      <div className="flex shrink-0 flex-col gap-1">
        <h2 className="text-[15px] font-semibold text-balance">{question}</h2>
        {reason && <p className="line-clamp-2 text-sm text-muted">{reason}</p>}
      </div>
      <div className="flex min-h-0 flex-col gap-2 empty:hidden">
        {approval.command && <Folded text={approval.command} />}
        <ApprovalChanges changes={approval.changes} cwd={approval.cwd} />
      </div>
      <ol className="flex shrink-0 flex-col gap-2">
        {approval.choices.map((choice, index) => (
          <li key={choice.id}>
            <Row number={index + 1} picked={picked} onClick={() => pick(index)}>
              <span className="text-[15px]">{choice.label}</span>
            </Row>
          </li>
        ))}
      </ol>
      {error && (
        <p role="alert" className="shrink-0 text-sm text-red">
          {error}
        </p>
      )}
    </div>
  );
}

// A run's command, whole: what the user approves is what runs, so nothing of it is folded or scrolled away. Long
// lines wrap, spaces too; a wrapped line's rest is indented by a mark, so it doesn't read as a line of its own.
// Drawn left to right whatever its characters are: the order on the card is the order of the bytes.
function Whole({ text }: { text: string }) {
  return (
    <pre aria-label="Command" className="shrink-0 rounded-xl border border-stroke bg-sunk px-3 py-2.5 font-mono text-[13px] leading-relaxed">
      {text.split("\n").map((line, index) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: lines of a text that never changes
        <span key={index} dir="ltr" className="block border-l-2 border-transparent pl-4 -indent-4 whitespace-break-spaces break-all [unicode-bidi:bidi-override]">
          {line || " "}
        </span>
      ))}
    </pre>
  );
}

// A command or a file's change, each line as it is (never wrapped: one line read as two is a different command),
// scrolled sideways; its first lines only (8, 4 on a phone) until "Show all".
function Folded({ title, text }: { title?: string; text: string }) {
  const [all, setAll] = useState(false);
  const lines = text.split("\n");
  const fold = matchMedia("(max-width: 767px)").matches ? 4 : 8;
  // A line running past the box fades at its edge until scrolled to its end: what's cut off is still to read.
  const code = useRef<HTMLPreElement>(null);
  const [more, setMore] = useState(false);
  const measure = () => {
    const el = code.current;
    if (el) setMore(el.scrollLeft + el.clientWidth < el.scrollWidth - 1);
  };
  useLayoutEffect(measure, [text, all]);
  return (
    <div className="flex min-h-0 flex-col gap-1.5 rounded-xl border border-stroke bg-sunk py-2.5">
      {title && (
        <p className="shrink-0 truncate px-3 text-[13px] font-medium" title={title}>
          {title}
        </p>
      )}
      <pre
        ref={code}
        // Focusable, so a keyboard scrolls it too (Safari doesn't make scrolling boxes focusable on its own).
        tabIndex={0}
        onScroll={measure}
        data-more={more || undefined}
        className="min-h-0 overflow-auto overscroll-contain px-3 font-mono text-[13px] leading-relaxed whitespace-pre data-more:[mask-image:linear-gradient(to_left,transparent,black_48px)]"
      >
        {all || lines.length <= fold ? text : lines.slice(0, fold).join("\n")}
      </pre>
      {lines.length > fold && (
        <button
          type="button"
          onClick={() => setAll(!all)}
          className="relative mx-3 shrink-0 self-start text-xs font-medium text-muted transition-colors duration-150 before:absolute before:-inset-x-2 before:-inset-y-2 pointer-coarse:before:-inset-y-3.5 hover:text-ink"
        >
          {all ? "Show less" : `Show all ${lines.length} lines`}
        </button>
      )}
    </div>
  );
}

// A numbered row, as the question card's options.
function Row({ number, picked, off, onClick, children }: { number: number; picked: number | null; off?: boolean; onClick: () => void; children: ReactNode }) {
  const ref = useCarried<HTMLButtonElement>();
  return (
    <button
      ref={number === 1 ? ref : undefined}
      type="button"
      onClick={onClick}
      disabled={picked !== null || off}
      className={`flex w-full items-start gap-3 rounded-xl bg-selected px-3 py-2.5 text-left transition-[background-color,scale] duration-150 ease-out hover:bg-[color-mix(in_oklch,var(--selected),var(--ink)_5%)] active:scale-[0.99] disabled:cursor-default ${off ? "opacity-50" : ""}`}
    >
      <Key number={number} chosen={picked === number - 1} />
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">{children}</span>
      {picked === number - 1 && <Icon name="loader" label="Sending" className="mt-0.5 size-4 shrink-0 animate-spin text-muted" />}
    </button>
  );
}

// An ask answered in place: its question, what it would run (and a run's output so far), its options or a reply box.
// In the inbox, `task` names the task it came from.
export function One({ ask, task, said }: { ask: Ask; task?: string; said?: string }) {
  const { picked, error, act } = usePick(ask.id);
  const [typing, setTyping] = useState<number | null>(null);
  // An account change asked for through the relay, and an agent's MCP server, are answered only on zero-beta's own
  // machine: read-only elsewhere.
  const relayed = useZero((s) => s.relayed) ?? false;
  const here = !(ask.onThisMachine || ask.mcp) || !relayed;
  // Closed by its time: its rows go off until zerod takes it away, so a live Allow never shows after it ended.
  // A run waits as long as any ask: no clock on it.
  const left = useLeft(ask.onThisMachine && ask.kind !== "run" && ask.state === "waiting" ? ask.expiresAt : undefined);
  const ended = left === 0;
  // zerod's body ends with the sentence the card says in its place (below).
  const body = ask.onThisMachine ? ask.body.replace(/\s*Answer it in (?:Zero|zero-beta)'s page on its own machine\.?\s*$/, "") : ask.body;

  const pick = (index: number) => {
    if (picked !== null || ended) return;
    if (wantsWords(ask.options[index])) return setTyping(index);
    act(index, () => zero.choose(ask.id, index));
  };

  // A run is picked where its options are, under its whole command: a number key would approve one scrolled away.
  useNumberKeys(here && !ended && ask.kind !== "run" ? ask.options.length : 0, pick);

  const notes = (index: number) =>
    [ask.consequences?.[index], index === 0 && ask.why ? `Recommended: ${ask.why}` : null].filter((n): n is string => !!n);

  return (
    <div data-ask className="flex min-h-0 flex-col gap-4 overflow-y-auto overscroll-contain p-4 md:p-5">
      <div className="flex flex-col gap-1.5">
        <div className="flex items-start justify-between gap-3">
          <h2 className="text-[15px] font-semibold text-balance">{ask.title}</h2>
          {ask.kind === "run" && ask.state !== "waiting" && <RunPill ask={ask} />}
          {left !== null && (
            <span role="timer" className="w-[86px] shrink-0 pt-0.5 text-right text-[13px] text-muted tabular-nums">
              {ended ? "Ended" : `Ends in ${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}`}
            </span>
          )}
        </div>
        {task && <p className="truncate text-sm text-muted">{task}</p>}
        {/* What it's about, as on the Mac: a link to those words in its conversation, unless they're just above. */}
        {ask.about && ask.about.item !== said && (
          <p className="flex min-w-0 items-baseline gap-1.5 text-[13px] text-muted">
            About
            <Link
              to="/t/$id"
              params={{ id: askTask(ask) }}
              hash={ask.about.item}
              className="truncate font-medium text-ink underline decoration-muted decoration-dashed underline-offset-[3px] transition-colors duration-150 hover:decoration-ink"
            >
              {ask.about.title}
            </Link>
          </p>
        )}
        {body && <p className="text-sm leading-relaxed text-muted text-pretty wrap-anywhere whitespace-pre-wrap"><Linked text={body} /></p>}
      </div>
      {ask.kind === "run" && ask.state !== "waiting" ? (
        <Run ask={ask} />
      ) : (
        <>
          {ask.command && (ask.kind === "run" ? <Whole text={ask.command} /> : <Folded text={ask.command} />)}
          {ask.kind === "run" && ask.terms && (
            <p className="flex items-start gap-3 rounded-xl bg-well px-3 py-2.5 text-sm leading-relaxed text-pretty wrap-anywhere">
              <span aria-hidden className="mt-px flex size-5 shrink-0 items-center justify-center">
                <Icon name="lock" className="size-4" />
              </span>
              {ask.terms}
            </p>
          )}
          {ask.output && <Folded title="Output" text={ask.output} />}
        </>
      )}
      {ask.state !== "waiting" ? null : !here ? (
        <p className="flex items-start gap-3 rounded-xl bg-well px-3 py-2.5 text-[15px] text-muted">
          <span aria-hidden className="mt-px flex size-5 shrink-0 items-center justify-center">
            <Icon name="lock" className="size-4" />
          </span>
          {ask.mcp
            ? "Answer this in Zero on the machine itself: an MCP server is added only there."
            : ask.kind === "run"
              ? "Answer this in Zero on the machine itself: a command is approved only there."
              : "Answer this in Zero on the machine itself."}
        </p>
      ) : ask.options.length > 0 ? (
        <ol className="flex flex-col gap-2">
          {ask.options.map((option, index) =>
            typing === index ? (
              <li key={option}>
                <Words
                  number={index + 1}
                  placeholder={option}
                  busy={picked === index}
                  onSend={(text) => act(index, () => zero.answer(ask.id, index, text))}
                />
              </li>
            ) : (
              <li key={option}>
                <Row number={index + 1} picked={picked} off={ended} onClick={() => pick(index)}>
                  <span className={`text-[15px] ${wantsWords(option) ? "text-muted" : ""}`}>{option}</span>
                  {notes(index).map((note) => (
                    <span key={note} className="text-[13px] text-muted">
                      {note}
                    </span>
                  ))}
                </Row>
              </li>
            ),
          )}
        </ol>
      ) : (
        <Words placeholder="Reply" busy={picked !== null} onSend={(text) => act(null, () => zero.reply(ask.id, text))} />
      )}
      {error && (
        <p role="alert" className="text-sm text-red">
          {error}
        </p>
      )}
    </div>
  );
}

// The seconds an ask that closes on its own has left, each second; null for one that doesn't.
function useLeft(at: string | undefined) {
  const until = at ? Date.parse(at) : Number.NaN;
  const count = () => (Number.isNaN(until) ? null : Math.max(0, Math.round((until - Date.now()) / 1000)));
  const [left, setLeft] = useState(count);
  useEffect(() => {
    setLeft(count());
    if (Number.isNaN(until)) return;
    const every = setInterval(() => setLeft(count()), 1000);
    return () => clearInterval(every);
  }, [until]);
  return left;
}

// Once it runs, the command's box becomes a small terminal of one height, running and ran: the command on the first
// line, the output beneath it following the newest line. How it ended under it; put away once it has.
function Run({ ask }: { ask: Ask }) {
  const box = useRef<HTMLPreElement>(null);
  useLayoutEffect(() => {
    const el = box.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [ask.output]);
  const [stopping, setStopping] = useState(false);
  const carry = useCarried<HTMLButtonElement>();
  const [stopError, setStopError] = useState<string | null>(null);
  const lost = ask.status === "lost";
  // Stopped by the user, or by Zero at its time limit: its exit code, if any, is the signal's, not a failure.
  const failed = !lost && ask.status !== "stopped" && ask.status !== "timeout" && ask.state === "answered" && (ask.exitCode ?? 0) !== 0;
  return (
    <>
      <pre
        ref={box}
        aria-label="Output"
        // Focusable, so a keyboard scrolls it too.
        tabIndex={0}
        className="h-40 shrink-0 overflow-auto overscroll-contain rounded-xl border border-stroke bg-sunk px-3 py-2.5 font-mono text-[13px] leading-relaxed whitespace-pre"
      >
        <span className="text-muted">$ {ask.command}</span>
        {ask.output ? `\n${ask.output.replace(/\n$/, "")}` : ""}
      </pre>
      {(lost || failed) && (
        <p className={`-mt-2 text-[13px] ${lost ? "text-orange" : "text-red"}`}>{lost ? "Check what it did before running it again" : `Exited ${ask.exitCode}`}</p>
      )}
      {stopError && (
        <p role="alert" className="-mt-2 text-[13px] text-red">
          Zero couldn't stop it: {stopError}
        </p>
      )}
      {/* One button, Stop and then Close: the focus stays on it as the run ends. */}
      {(ask.state === "running" || ask.state === "answered") && (
        <button
          ref={carry}
          type="button"
          // aria-disabled, not disabled: a disabled button drops the focus.
          aria-disabled={(ask.state === "running" && stopping) || undefined}
          onClick={() => {
            if (ask.state !== "running") return (remember(), zero.putAway(ask.id));
            if (stopping) return;
            setStopping(true);
            setStopError(null);
            zero.cancelRun(ask.id).catch((e) => {
              setStopping(false);
              setStopError(e instanceof Error ? e.message : String(e));
            });
          }}
          className="h-11 self-end rounded-lg px-4 text-sm font-medium transition-[scale,background-color,opacity] duration-150 ease-out hover:bg-hover active:scale-[0.96] aria-disabled:opacity-50 aria-disabled:hover:bg-transparent md:h-8"
        >
          {ask.state === "running" ? "Stop" : "Close"}
        </button>
      )}
    </>
  );
}

// Where a run is: about to start (the moment its pick can still be taken back), running, ran, stopped by the user or
// at its time limit, or lost.
function RunPill({ ask }: { ask: Ask }) {
  const lost = ask.status === "lost";
  const words = lost
    ? "Lost"
    : ask.status === "stopped"
      ? "Stopped"
      : ask.status === "timeout"
        ? "Timed out"
        : ask.state === "answered"
        ? "Ran"
        : ask.state === "running"
          ? "Running"
          : "Starting";
  return (
    <span className={`inline-flex h-[22px] shrink-0 items-center gap-1 rounded-full px-2 text-[12px] font-medium ${lost ? "bg-orange/12 text-orange" : "bg-selected text-muted"}`}>
      {(words === "Running" || words === "Starting") && <Icon name="loader" className="size-3 animate-spin" />}
      {words}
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
      {chosen ? <Icon name="check" className="size-3" /> : number}
    </span>
  );
}

function Words({ number, placeholder, busy, onSend }: { number?: number; placeholder: string; busy: boolean; onSend: (text: string) => void }) {
  const [text, setText] = useState("");
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (text.trim() && !busy) onSend(text.trim());
  };
  return (
    <form onSubmit={submit} className="flex items-center gap-3 rounded-xl bg-selected py-1.5 pr-1.5 pl-3">
      {number && <Key number={number} chosen={false} />}
      <input data-1p-ignore
        aria-label={placeholder.replace(/…|\.\.\.$/, "")}
        value={text}
        onChange={(e) => setText(e.target.value)}
        placeholder={placeholder}
        // Picked ("Something else…"), it takes the words at once; a reply box that only showed waits on touch, where
        // the keyboard would rise over the card.
        autoFocus={number !== undefined || !matchMedia("(pointer: coarse)").matches}
        className="h-9 min-w-0 flex-1 bg-transparent text-base outline-none focus-visible:outline-none placeholder:text-faint md:text-[15px] pointer-coarse:text-base"
      />
      <button
        type="submit"
        disabled={!text.trim() || busy}
        className="relative after:absolute after:-inset-y-1 after:inset-x-0 md:after:hidden h-9 rounded-lg bg-knob px-4 text-sm font-medium text-on-knob transition-[scale,opacity] duration-150 ease-out active:scale-[0.96] disabled:opacity-30"
      >
        {busy ? "Sending…" : "Send"}
      </button>
    </form>
  );
}

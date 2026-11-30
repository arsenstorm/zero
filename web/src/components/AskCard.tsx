import { Check, ChevronLeft, ChevronRight, LoaderCircle } from "lucide-react";
import { type FormEvent, useEffect, useState } from "react";
import { type Ask, zero } from "../lib/zero";

// An option that asks for words ("Something else…"): picked, it opens into a box with the same wording.
const wantsWords = (option: string) => option.endsWith("…") || option.endsWith("...");

// The task's open asks, one at a time ("1 of 3"), answered in place: an option, the words an option asks for, or a
// reply where there are no options.
export function AskCard({ asks }: { asks: Ask[] }) {
  const [index, setIndex] = useState(0);
  const at = Math.min(index, asks.length - 1);
  const ask = asks[at];
  if (!ask) return null;
  return (
    <section aria-label="Ask" className="max-h-[55dvh] overflow-y-auto overscroll-contain rounded-2xl bg-raised shadow-card">
      {asks.length > 1 && (
        <div className="flex items-center justify-end gap-1 border-b border-line px-2 py-1 text-[13px] text-muted tabular-nums">
          <button type="button" aria-label="Previous ask" disabled={at === 0} onClick={() => setIndex(at - 1)} className="relative flex size-8 items-center justify-center rounded-md before:absolute before:-inset-1.5 hover:bg-hover disabled:opacity-30">
            <ChevronLeft aria-hidden className="size-4" />
          </button>
          {at + 1} of {asks.length}
          <button type="button" aria-label="Next ask" disabled={at === asks.length - 1} onClick={() => setIndex(at + 1)} className="relative flex size-8 items-center justify-center rounded-md before:absolute before:-inset-1.5 hover:bg-hover disabled:opacity-30">
            <ChevronRight aria-hidden className="size-4" />
          </button>
        </div>
      )}
      <One key={ask.id} ask={ask} />
    </section>
  );
}

function One({ ask }: { ask: Ask }) {
  const [picked, setPicked] = useState<number | null>(null);
  const [typing, setTyping] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function act(index: number | null, run: () => Promise<unknown>) {
    setPicked(index ?? -1);
    setError(null);
    try {
      await run();
    } catch (e) {
      setPicked(null);
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  const pick = (index: number) => {
    if (picked !== null) return;
    if (wantsWords(ask.options[index])) return setTyping(index);
    act(index, () => zero.choose(ask.id, index));
  };

  // 1 to 9 pick an option, as on the Mac, unless the user is typing somewhere.
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement;
      if (e.metaKey || e.ctrlKey || e.altKey || target.closest("input, textarea, [contenteditable]")) return;
      const n = Number(e.key);
      if (n >= 1 && n <= Math.min(9, ask.options.length)) pick(n - 1);
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  });

  const notes = (index: number) =>
    [ask.consequences?.[index], index === 0 && ask.why ? `Recommended: ${ask.why}` : null].filter((n): n is string => !!n);

  return (
    <div className="flex flex-col gap-4 p-4 md:p-5">
      <div className="flex flex-col gap-1.5">
        <h2 className="text-[15px] font-semibold text-balance">{ask.title}</h2>
        {ask.body && <p className="text-sm leading-relaxed text-muted text-pretty whitespace-pre-wrap">{ask.body}</p>}
      </div>
      {ask.options.length > 0 ? (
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
                <button
                  type="button"
                  onClick={() => pick(index)}
                  disabled={picked !== null}
                  className="flex w-full items-start gap-3 rounded-xl bg-well px-3 py-2.5 text-left transition-[background-color,scale] duration-150 ease-out hover:bg-[color-mix(in_oklch,var(--well),var(--ink)_6%)] active:scale-[0.99] disabled:cursor-default"
                >
                  <Key number={index + 1} chosen={picked === index} />
                  <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                    <span className={`text-[15px] ${wantsWords(option) ? "text-muted" : ""}`}>{option}</span>
                    {notes(index).map((note) => (
                      <span key={note} className="text-[13px] text-muted">
                        {note}
                      </span>
                    ))}
                  </span>
                  {picked === index && <LoaderCircle aria-label="Sending" className="mt-0.5 size-4 shrink-0 animate-spin text-muted" />}
                </button>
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

function Key({ number, chosen }: { number: number; chosen: boolean }) {
  return (
    <span
      aria-hidden
      className={`mt-px flex size-5 shrink-0 items-center justify-center rounded-md text-xs font-semibold tabular-nums ${
        chosen ? "bg-knob text-on-knob" : "bg-page text-ink"
      }`}
    >
      {chosen ? <Check className="size-3" strokeWidth={3} /> : number}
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
    <form onSubmit={submit} className="flex items-center gap-3 rounded-xl bg-well py-1.5 pr-1.5 pl-3">
      {number && <Key number={number} chosen={false} />}
      <input
        aria-label={placeholder.replace(/…|\.\.\.$/, "")}
        value={text}
        onChange={(e) => setText(e.target.value)}
        placeholder={placeholder}
        autoFocus
        className="h-9 min-w-0 flex-1 bg-transparent text-base outline-none focus-visible:outline-none placeholder:text-faint md:text-[15px]"
      />
      <button
        type="submit"
        disabled={!text.trim() || busy}
        className="h-9 rounded-lg bg-knob px-4 text-sm font-medium text-on-knob transition-[scale,opacity] duration-150 ease-out active:scale-[0.96] disabled:opacity-30"
      >
        {busy ? "Sending…" : "Send"}
      </button>
    </form>
  );
}

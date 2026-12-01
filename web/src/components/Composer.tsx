import { Send, Square } from "lucide-react";
import { type FormEvent, type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Tooltip, TooltipContent, TooltipTrigger } from "./ui/tooltip";

// The box a message is written in: Enter sends (Shift+Enter for a new line, and on touch the return key is a
// new line, the button sends), the box emptied at once and given back if it couldn't go. While the agent works
// (`onStop`), an empty box's button stops it, as does ⌘. (Ctrl+. elsewhere); words typed are sent to steer it.
export function Composer({
  placeholder,
  onSend,
  onStop,
  autoFocus,
  children,
  label,
  draft,
}: {
  placeholder: string;
  onSend: (text: string) => Promise<unknown>;
  onStop?: () => Promise<unknown>;
  autoFocus?: boolean;
  children?: ReactNode;
  label: string;
  // Where the words are kept beyond this box: a box that replaces it starts from them, the caret at their end.
  draft?: { get: () => string; set: (text: string) => void };
}) {
  const [text, setTextHere] = useState(() => draft?.get() ?? "");
  const setText = (next: string) => {
    setTextHere(next);
    draft?.set(next);
  };
  const [error, setError] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const box = useRef<HTMLTextAreaElement>(null);
  const touch = typeof window !== "undefined" && matchMedia("(pointer: coarse)").matches;

  useLayoutEffect(() => {
    const el = box.current;
    if (el && autoFocus && !touch && el.value) el.setSelectionRange(el.value.length, el.value.length);
  }, []);

  // The Mac's height while empty, growing with the words up to the cap, then scrolling; the button's row stays below.
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, 240)}px`;
  }, [text]);

  async function stop() {
    setError(null);
    try {
      await onStop?.();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }
  const stopRef = useRef(stop);
  stopRef.current = stop;
  const stoppable = !!onStop;
  useEffect(() => {
    if (!stoppable) return;
    const key = (e: KeyboardEvent) => {
      if (e.key === "." && (e.metaKey || e.ctrlKey)) {
        e.preventDefault();
        stopRef.current();
      }
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  }, [stoppable]);

  async function submit(event?: FormEvent) {
    event?.preventDefault();
    const words = text.trim();
    if (!words || sending) return;
    setSending(true);
    setError(null);
    setText("");
    try {
      await onSend(words);
    } catch (e) {
      setText(words);
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSending(false);
      box.current?.focus();
    }
  }

  return (
    <form
      onSubmit={submit}
      onClick={(e) => e.target === e.currentTarget && box.current?.focus()}
      className="relative flex flex-col rounded-3xl bg-composer shadow-card"
    >
      <textarea
        ref={box}
        aria-label={label}
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing && !touch) {
            e.preventDefault();
            submit();
          }
        }}
        placeholder={placeholder}
        autoFocus={autoFocus && !touch}
        rows={1}
        className="min-h-14 resize-none bg-transparent px-5 pt-4 text-base leading-normal outline-none focus-visible:outline-none placeholder:text-faint md:text-[15px]"
      />
      {error && (
        <p role="alert" className="px-5 pt-1 text-sm text-red">
          {error}
        </p>
      )}
      <div className="flex items-center gap-2 px-3 pt-1 pb-3">
        <div className="flex min-w-0 flex-1 items-center gap-1">{children}</div>
        {onStop && !text.trim() ? (
          <Tooltip>
            <TooltipTrigger
              type="button"
              aria-label="Stop"
              onClick={stop}
              className="relative flex size-9 shrink-0 items-center justify-center rounded-full bg-knob text-on-knob transition-[scale] duration-150 ease-out before:absolute before:-inset-1 active:scale-[0.96] md:size-7 md:before:-inset-2"
            >
              <Square aria-hidden className="size-3 fill-current md:size-2.5" strokeWidth={0} />
            </TooltipTrigger>
            <TooltipContent>{/Mac|iPhone|iPad/.test(navigator.userAgent) ? "Stop ⌘." : "Stop Ctrl+."}</TooltipContent>
          </Tooltip>
        ) : (
          <button
            type="submit"
            aria-label="Send"
            disabled={!text.trim() || sending}
            className="relative flex size-9 shrink-0 items-center justify-center rounded-full bg-knob text-on-knob transition-[scale] duration-150 ease-out before:absolute before:-inset-1 active:scale-[0.96] disabled:bg-send-idle disabled:text-white md:size-7 md:before:-inset-2"
          >
            {/* The Mac's solid paper plane, nudged off centre: its point is up and right. */}
            <Send aria-hidden className="-ml-0.5 mt-px size-4 fill-current md:size-[13px]" strokeWidth={1.5} />
          </button>
        )}
      </div>
    </form>
  );
}

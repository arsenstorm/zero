import { ArrowUp } from "lucide-react";
import { type FormEvent, type ReactNode, useLayoutEffect, useRef, useState } from "react";

// The box a message is written in: Enter sends (Shift+Enter for a new line, and on touch the return key is a
// new line, the button sends), the box emptied at once and given back if it couldn't go.
export function Composer({
  placeholder,
  onSend,
  autoFocus,
  children,
  label,
}: {
  placeholder: string;
  onSend: (text: string) => Promise<unknown>;
  autoFocus?: boolean;
  children?: ReactNode;
  label: string;
}) {
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const box = useRef<HTMLTextAreaElement>(null);
  const touch = typeof window !== "undefined" && matchMedia("(pointer: coarse)").matches;

  // One line while empty, growing with the words up to the cap, then scrolling; the button's row stays below.
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, 240)}px`;
  }, [text]);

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
      className="flex flex-col rounded-3xl bg-page shadow-card transition-shadow duration-150 focus-within:shadow-[0_0_0_1px_var(--focus),var(--shadow)]"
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
        className="resize-none bg-transparent px-5 pt-4 text-base leading-normal outline-none focus-visible:outline-none placeholder:text-faint md:text-[15px]"
      />
      {error && (
        <p role="alert" className="px-5 pt-1 text-sm text-red">
          {error}
        </p>
      )}
      <div className="flex items-center gap-2 px-3 pt-1 pb-3">
        <div className="flex min-w-0 flex-1 items-center gap-1">{children}</div>
        <button
          type="submit"
          aria-label="Send"
          disabled={!text.trim() || sending}
          className="relative flex size-9 shrink-0 items-center justify-center rounded-full bg-knob text-on-knob transition-[scale,opacity] duration-150 ease-out before:absolute before:-inset-1 active:scale-[0.96] disabled:opacity-30"
        >
          <ArrowUp aria-hidden className="size-[18px]" strokeWidth={2.25} />
        </button>
      </div>
    </form>
  );
}

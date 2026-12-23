import {
  type ReactNode,
  useCallback,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
} from "react";
import { pressed, keys as shortcuts } from "../lib/keys";
import {
  type Choice,
  choicesOf,
  firstChoice,
  goesBack,
  type RewindPreview,
  type Rewound,
  ready,
  summary,
} from "../lib/rewind";
import { errorText, zero } from "../lib/zero";
import { Icon } from "./ui/icon";
import {
  picked,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "./ui/select";

// Under a message of yours being gone back to, as the Mac's RewindBar: what goes (the files a list that opens), how far
// on a pick, Branch from here, Cancel and Rewind. ↑↓ move to your message before or after, Return rewinds, Esc leaves.
export default function RewindBar({
  session,
  message,
  working,
  choice,
  setChoice,
  move,
  cancel,
  rewound,
  branched,
}: {
  session: string;
  message: string;
  // The task at work: a rewind waits for its turn to stop.
  working: boolean;
  // Owned by the conversation, which dims what goes by it.
  choice: Choice;
  setChoice: (choice: Choice) => void;
  move: (step: number) => void;
  cancel: () => void;
  rewound: (back: Rewound, choice: Choice) => void;
  branched: (back: Rewound) => void;
}) {
  const [preview, setPreview] = useState<RewindPreview | null>(null);
  const [open, setOpen] = useState(false);
  const toggle = useCallback(() => setOpen((was) => !was), []);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const bar = useRef<HTMLFieldSetElement | null>(null);
  const can = ready(preview, choice, busy, working);

  async function look() {
    const seen = await zero.rewindPreview(session, message).catch((e) => {
      setProblem(said(e));
      return null;
    });
    setPreview(seen);
  }
  // The bar's first choice for what the preview says; the user's own once they pick.
  const pickFirst = useEffectEvent((seen: RewindPreview | null) =>
    setChoice(firstChoice(seen))
  );
  useEffect(() => {
    let live = true;
    setPreview(null);
    setOpen(false);
    setProblem(null);
    zero.rewindPreview(session, message).then(
      (seen) => {
        if (live) {
          setPreview(seen);
          pickFirst(seen);
        }
      },
      (e) => live && setProblem(said(e))
    );
    bar.current?.scrollIntoView({ block: "nearest" });
    return () => {
      live = false;
    };
  }, [session, message]);

  async function go() {
    if (!(can && preview)) {
      return;
    }
    setBusy(true);
    setProblem(null);
    try {
      rewound(
        await zero.rewind(
          session,
          message,
          goesBack.conversation(choice),
          goesBack.files(choice),
          preview.messages
        ),
        choice
      );
    } catch (e) {
      // Refused (the conversation went on, say): what it would remove now, for the next try.
      setProblem(said(e));
      await look();
    }
    setBusy(false);
  }
  async function branch() {
    setBusy(true);
    setProblem(null);
    try {
      branched(await zero.branch(session, message));
    } catch (e) {
      setProblem(said(e));
    }
    setBusy(false);
  }

  // While it's open, the keys are its, unless a menu is open or a box has words in it.
  const keys = useRef({ go, cancel, move });
  keys.current = { go, cancel, move };
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (document.querySelector("[data-popup-open]") || e.defaultPrevented) {
        return;
      }
      const action = barKey(e, bar.current, keys.current);
      if (!action) {
        return;
      }
      action();
      e.preventDefault();
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  }, []);

  const told = preview && summary(preview, choice);
  const choices = choicesOf(preview);
  const listed = open && !!told?.list;
  // The first line: a failure, else what going back takes, else that it's still being looked at.
  let firstLine: ReactNode = (
    <span className="text-faint">Looking at what changed</span>
  );
  if (problem) {
    firstLine = (
      <span className="text-danger truncate" role="alert" title={problem}>
        {problem}
      </span>
    );
  } else if (told) {
    firstLine = (
      <>
        <span>{told.messages}</span>
        <span className="text-faint">·</span>
        {told.list ? (
          <button
            aria-expanded={open}
            className="hover:bg-hover aria-expanded:bg-hover -ml-0.5 flex h-7 items-center gap-1 rounded-full px-2 font-medium transition-colors duration-150"
            onClick={toggle}
            type="button"
          >
            {told.files}
            <Icon
              className={`text-faint size-3 transition-transform duration-150 ${open ? "rotate-180" : ""}`}
              name="chevron-down"
            />
          </button>
        ) : (
          <span>{told.files}</span>
        )}
      </>
    );
  }
  return (
    <fieldset
      aria-label="Rewind"
      className="border-border bg-elevated my-2 min-w-0 overflow-hidden rounded-[20px] border shadow-[0_0_0_1px_#0000000a,0_2px_8px_#0000000a,0_4px_80px_8px_#00000006] dark:shadow-none"
      data-rewind={goesBack.conversation(choice) ? "conversation" : "files"}
      ref={bar}
    >
      <p className="flex h-12 items-center gap-1.5 truncate px-[18px] text-sm">
        {/* A failure in the first line, which keeps its height: the buttons below never move under the pointer. */}
        {firstLine}
      </p>
      {listed ? (
        <ul
          aria-label="Files that go back"
          className="border-border-subtle max-h-[208px] overflow-y-auto border-y py-1.5"
        >
          {preview?.changes?.map((c) => (
            <li
              className="flex h-7 items-center gap-2 px-[18px] font-mono text-[12px] tabular-nums"
              key={c.path}
            >
              <span className="min-w-0 flex-1 truncate">{c.path}</span>
              {c.insertions > 0 && (
                <span className="text-green">+{c.insertions}</span>
              )}
              {c.deletions > 0 && (
                <span className="text-danger">−{c.deletions}</span>
              )}
            </li>
          ))}
        </ul>
      ) : null}
      <div
        className={`flex flex-wrap items-center gap-2 px-2.5 pb-2.5 ${listed ? "pt-2.5" : ""}`}
      >
        <Select
          disabled={busy || choices.length < 2}
          items={Object.fromEntries(choices.map((c) => [c.id, c.name]))}
          onValueChange={picked((c) => setChoice(c as Choice))}
          value={choice}
        >
          <SelectTrigger
            aria-label="How far back"
            className="bg-code border-border text-ink h-9 border px-3.5 md:h-9"
          >
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {choices.map((c) => (
              <SelectItem key={c.id} value={c.id}>
                {c.name}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <span className="flex-1" />
        <button
          className={pill}
          disabled={busy}
          onClick={branch}
          title="A new task from before this message; this one stays"
          type="button"
        >
          <Icon className="size-[18px]" name="code-branch" />
          Branch from here
        </button>
        <button
          className={`${pill} border-border border`}
          onClick={cancel}
          type="button"
        >
          Cancel
        </button>
        <button
          className={`${pill} bg-primary text-on-primary`}
          disabled={!can}
          onClick={go}
          title={working ? "Stop its turn first" : "Rewind (Return)"}
          type="button"
        >
          Rewind
        </button>
      </div>
    </fieldset>
  );
}

// The bar's buttons, as Paper's: 36 px pills, 44 px to hit on a phone.
const pill =
  "relative after:absolute after:-inset-y-1 after:inset-x-0 md:after:hidden flex h-9 shrink-0 items-center gap-1.5 rounded-full px-3.5 text-sm font-medium transition-[background-color,filter] duration-150 not-[.bg-primary]:hover:bg-hover active:brightness-90 disabled:opacity-40";

const said = (e: unknown) => `Zero couldn't do that: ${errorText(e)}`;

// What a key does to the bar: Esc leaves; ↑↓ move, and Return rewinds, unless a box has words in it. Return rewinds
// from the bar or the composer, never from a link, a menu row or a control elsewhere on the page.
function barKey(
  e: KeyboardEvent,
  bar: HTMLElement | null,
  does: { go: () => unknown; cancel: () => void; move: (step: number) => void }
) {
  const field = e.target as HTMLElement;
  const typing =
    field.matches?.("textarea, input") &&
    (field as HTMLTextAreaElement).value.trim() !== "";
  if (pressed(e, shortcuts.rewindCancel.chord)) {
    return does.cancel;
  }
  if (typing) {
    return null;
  }
  if (pressed(e, shortcuts.rewindBefore.chord)) {
    return () => does.move(-1);
  }
  if (pressed(e, shortcuts.rewindAfter.chord)) {
    return () => does.move(1);
  }
  const fromHere =
    field === document.body ||
    field.matches?.("textarea") ||
    bar?.contains(field);
  if (
    pressed(e, shortcuts.rewindGo.chord) &&
    !field.closest?.("button") &&
    fromHere
  ) {
    return does.go;
  }
  return null;
}

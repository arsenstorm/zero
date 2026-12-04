import { useEffect, useRef, useState } from "react";
import {
  type Choice,
  choicesOf,
  firstChoice,
  goesBack,
  ready,
  type RewindPreview,
  type Rewound,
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
import { button, ghost, primary } from "./ui/look";
import { keys as shortcuts, pressed } from "../lib/keys";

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
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const bar = useRef<HTMLDivElement>(null);
  const can = ready(preview, choice, busy, working);

  async function look() {
    const seen = await zero
      .rewindPreview(session, message)
      .catch((e) => (setProblem(said(e)), null));
    setPreview(seen);
  }
  useEffect(() => {
    let live = true;
    setPreview(null);
    setOpen(false);
    setProblem(null);
    zero.rewindPreview(session, message).then(
      (seen) => live && (setPreview(seen), setChoice(firstChoice(seen))),
      (e) => live && setProblem(said(e))
    );
    bar.current?.scrollIntoView({ block: "nearest" });
    return () => void (live = false);
  }, [session, message]);

  async function go() {
    if (!can || !preview) {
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
      const field = e.target as HTMLElement;
      const typing =
        field.matches?.("textarea, input") &&
        (field as HTMLTextAreaElement).value.trim() !== "";
      if (pressed(e, shortcuts.rewindCancel.chord)) {
        keys.current.cancel();
      } else if (pressed(e, shortcuts.rewindBefore.chord) && !typing) {
        keys.current.move(-1);
      } else if (pressed(e, shortcuts.rewindAfter.chord) && !typing) {
        keys.current.move(1);
      }
      // Enter rewinds from the bar or the composer, never from a link, a menu row or a control elsewhere on the page.
      else if (
        pressed(e, shortcuts.rewindGo.chord) &&
        !typing &&
        !field.closest?.("button") &&
        (field === document.body ||
          field.matches?.("textarea") ||
          bar.current?.contains(field))
      ) {
        keys.current.go();
      } else {
        return;
      }
      e.preventDefault();
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  }, []);

  const told = preview && summary(preview, choice);
  const choices = choicesOf(preview);
  const listed = open && !!told?.list;
  return (
    <div
      ref={bar}
      role="group"
      aria-label="Rewind"
      data-rewind={goesBack.conversation(choice) ? "conversation" : "files"}
      className="my-2 rounded-2xl border border-line bg-composer shadow-card"
    >
      <p className="flex h-12 items-center gap-1 truncate px-3.5 text-[13px]">
        {/* A failure in the first line, which keeps its height: the buttons below never move under the pointer. */}
        {problem ? (
          <span role="alert" title={problem} className="truncate text-red">
            {problem}
          </span>
        ) : !told ? (
          <span className="text-faint">Looking at what changed</span>
        ) : (
          <>
            <span>{told.messages}</span>
            <span className="text-faint">·</span>
            {told.list ? (
              <button
                type="button"
                aria-expanded={open}
                onClick={() => setOpen(!open)}
                className="-mx-1.5 flex h-6 items-center gap-1 rounded-full px-1.5 font-medium transition-colors duration-150 hover:bg-hover aria-expanded:bg-hover"
              >
                {told.files}
                <Icon
                  name="chevron-down"
                  className={`size-2.5 text-muted transition-transform duration-150 ${open ? "rotate-180" : ""}`}
                />
              </button>
            ) : (
              <span className="text-muted">{told.files}</span>
            )}
          </>
        )}
      </p>
      {listed && (
        <ul
          aria-label="Files that go back"
          className="max-h-[182px] overflow-y-auto border-y border-line"
        >
          {preview?.changes?.map((c) => (
            <li
              key={c.path}
              className="flex h-[26px] items-center gap-1.5 px-3.5 text-[12px] tabular-nums"
            >
              <span className="min-w-0 flex-1 truncate font-mono">
                {c.path}
              </span>
              {c.insertions > 0 && (
                <span className="text-green">+{c.insertions}</span>
              )}
              {c.deletions > 0 && (
                <span className="text-red">−{c.deletions}</span>
              )}
            </li>
          ))}
        </ul>
      )}
      <div
        className={`flex flex-wrap items-center gap-2 px-2 pb-2 ${listed ? "pt-2" : ""}`}
      >
        <Select
          items={Object.fromEntries(choices.map((c) => [c.id, c.name]))}
          value={choice}
          onValueChange={picked((c) => setChoice(c as Choice))}
          disabled={busy || choices.length < 2}
        >
          <SelectTrigger aria-label="How far back">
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
          type="button"
          onClick={branch}
          disabled={busy}
          title="A new task from before this message; this one stays"
          className={ghost}
        >
          <Icon name="code-branch" className="size-4" />
          Branch from here
        </button>
        <button type="button" onClick={cancel} className={button}>
          Cancel
        </button>
        <button
          type="button"
          onClick={go}
          disabled={!can}
          title={working ? "Stop its turn first" : "Rewind (Return)"}
          className={primary}
        >
          Rewind
        </button>
      </div>
    </div>
  );
}

const said = (e: unknown) => `Zero couldn't do that: ${errorText(e)}`;

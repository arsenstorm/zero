// A change in the conversation, drawn by the app's one diff view: a step's (folded under its line until opened) and an
// approval's (each file in a box that scrolls, so the card's question and choices stay in view).
import { createContext, useContext, useState } from "react";
import { Icon } from "../components/ui/icon";
import { Diff } from "./Diff";
import { Guarded } from "./Guarded";
import { type Change, diffInput } from "./patch";

const name = (path: string) => path.split("/").pop();

// The task's folder, which a step's paths are named from (the conversation gives it).
export const Folder = createContext<string | null>(null);

export function ChangeStep({ changes, running }: { changes: Change[]; running: boolean }) {
  const [open, setOpen] = useState(false);
  const cwd = useContext(Folder);
  return (
    <div className="flex flex-col gap-2">
      <button
        type="button"
        onClick={() => setOpen(!open)}
        aria-expanded={open}
        className="flex min-w-0 items-center gap-1 self-start text-left text-sm text-muted hover:text-ink"
      >
        {running && <Icon name="loader" label="Running" className="size-3.5 shrink-0 animate-spin" />}
        <span className="truncate">Edited {changes.map((c) => name(c.path)).join(", ")}</span>
        <Icon name="chevron-right" className={`size-4 shrink-0 transition-transform duration-200 ease-out ${open ? "rotate-90" : ""}`} />
      </button>
      {open && changes.map((c) => <Box key={c.path} change={c} cwd={cwd} />)}
    </div>
  );
}

// One scrolling box for all of them: each file's diff whole in it, the card's question and choices left in view.
export function ApprovalChanges({ changes, cwd }: { changes: Change[]; cwd?: string | null }) {
  return (
    <div className="flex min-h-0 flex-col gap-2 overflow-auto overscroll-contain">
      {changes.map((c) => (
        <Box key={c.path} change={c} cwd={cwd} />
      ))}
    </div>
  );
}

// A path in the task's folder named from it, as the Changes view names it.
const relative = (path: string, cwd?: string | null) => (cwd && path.startsWith(`${cwd.replace(/\/$/, "")}/`) ? path.slice(cwd.replace(/\/$/, "").length + 1) : path);

function Box({ change, cwd }: { change: Change; cwd?: string | null }) {
  return (
    <div className="max-h-[420px] shrink-0 overflow-auto overscroll-contain rounded-xl border border-stroke">
      <Guarded path={change.path} className="p-3">
        <Diff shown={diffInput({ ...change, path: relative(change.path, cwd) })} compact />
      </Guarded>
    </div>
  );
}

// A change in the conversation, drawn by the app's one diff view: a step's (folded under its line until opened) and an
// approval's (each file in a box that scrolls, so the card's question and choices stay in view).
import { createContext, useContext, useState } from "react";
import { Icon } from "../components/ui/icon";
import { Diff } from "./Diff";
import { Guarded } from "./Guarded";
import { type Change, counts, diffInput } from "./patch";

const name = (path: string) => path.split("/").pop();

// The task's folder, which a step's paths are named from (the conversation gives it).
export const Folder = createContext<string | null>(null);

// A row a file, as the Mac's FileChangeCard: its state's mark, what was done, the file's name with its folder after it
// and quieter, the lines added and removed; its diff under it, open from the start.
type Status = "running" | "done" | "failed" | "declined";
export function ChangeStep({
  changes,
  status,
}: {
  changes: Change[];
  status: Status;
}) {
  const cwd = useContext(Folder);
  return (
    <div className="flex flex-col gap-2">
      {changes.map((c) => (
        <FileRow key={c.path} change={c} status={status} cwd={cwd} />
      ))}
    </div>
  );
}

function FileRow({
  change,
  status,
  cwd,
}: {
  change: Change;
  status: Status;
  cwd: string | null;
}) {
  const [open, setOpen] = useState(true);
  const path = relative(change.path, cwd);
  const file = path.split("/").pop() ?? path;
  const folder = path.slice(0, Math.max(0, path.length - file.length - 1));
  const verb =
    change.kind === "add" || change.kind === "create"
      ? "Added"
      : change.kind === "delete"
        ? "Deleted"
        : "Edited";
  const { added, removed } = counts(change);
  const opens = !!change.diff;
  return (
    <div className="flex flex-col gap-2 text-[12px] leading-4 text-muted">
      <button
        type="button"
        disabled={!opens}
        onClick={() => setOpen(!open)}
        aria-expanded={opens ? open : undefined}
        className="group/step relative flex w-full min-w-0 items-center gap-2 text-left transition-colors duration-150 before:absolute before:-inset-y-1.5 before:inset-x-0 enabled:hover:text-ink"
      >
        <span className="flex h-4 w-3.5 shrink-0 items-center justify-center">
          {status === "running" ? (
            <Icon
              name="loader"
              label="Running"
              className="size-3 animate-spin"
            />
          ) : status === "failed" ? (
            <Icon
              name="circle-xmark"
              label="Failed"
              className="size-3.5 text-red"
            />
          ) : status === "declined" ? (
            <Icon
              name="ban"
              label="Declined"
              className="size-3.5 text-orange"
            />
          ) : (
            <Icon name="check" className="size-[13px] text-faint" />
          )}
        </span>
        <span className="shrink-0 font-medium">{verb}</span>
        <span className="min-w-0 truncate font-mono" title={path}>
          <span className="font-medium">{file}</span>
          {folder && <span className="text-faint"> {folder}</span>}
        </span>
        {added > 0 && (
          <span className="shrink-0 text-green tabular-nums">+{added}</span>
        )}
        {removed > 0 && (
          <span className="shrink-0 text-red tabular-nums">−{removed}</span>
        )}
        {opens && (
          <Icon
            name="chevron-down"
            className={`size-2.5 shrink-0 ${open ? "" : "-rotate-90"}`}
          />
        )}
      </button>
      {open && opens && (
        <div className="ml-[22px]">
          <Box change={change} cwd={cwd} />
        </div>
      )}
    </div>
  );
}

// One scrolling box for all of them: each file's diff whole in it, the card's question and choices left in view.
export function ApprovalChanges({
  changes,
  cwd,
}: {
  changes: Change[];
  cwd?: string | null;
}) {
  return (
    <div className="flex min-h-0 flex-col gap-2 overflow-auto overscroll-contain">
      {changes.map((c) => (
        <Box key={c.path} change={c} cwd={cwd} />
      ))}
    </div>
  );
}

// A path in the task's folder named from it, as the Changes view names it.
const relative = (path: string, cwd?: string | null) =>
  cwd && path.startsWith(`${cwd.replace(/\/$/, "")}/`)
    ? path.slice(cwd.replace(/\/$/, "").length + 1)
    : path;

function Box({ change, cwd }: { change: Change; cwd?: string | null }) {
  return (
    <div className="max-h-[420px] shrink-0 overflow-auto overscroll-contain rounded-xl border border-stroke">
      <Guarded path={change.path} className="p-3">
        <Diff
          shown={diffInput({ ...change, path: relative(change.path, cwd) })}
          compact
        />
      </Guarded>
    </div>
  );
}

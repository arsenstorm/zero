// A change in the conversation, drawn by the app's one diff view: a step's (folded under its line until opened) and an
// approval's (each file in a box that scrolls, so the card's question and choices stay in view).
import { createContext, useCallback, useContext, useState } from "react";
import { Icon } from "../components/ui/icon";
import { Spinner } from "../components/ui/spinner";
import { Diff } from "./diff";
import { Guarded } from "./guarded";
import { type Change, counts, diffInput } from "./patch";

const TRAILING_SLASH = /\/$/u;

// The task's folder, which a step's paths are named from (the conversation gives it).
export const Folder = createContext<string | null>(null);

// A row a file, as the Mac's FileChangeCard: its state's mark, what was done, the file's name with its folder after it
// and quieter, the lines added and removed; its diff under it, open from the start.
type Status = "running" | "done" | "failed" | "declined";

// A step in the conversation (a tool, a command, a change, a thought): small muted words, its line over what it opens.
export const step = "text-muted flex flex-col gap-2 text-[12px] leading-4";
// A step's line as the button that opens it; a step with nothing more to show is disabled, and doesn't light.
export const stepButton =
  "group/step enabled:hover:text-ink relative flex w-full min-w-0 items-center gap-2 text-left transition-colors duration-150 before:absolute before:inset-x-0 before:-inset-y-1.5";

// A step's mark in its 14 px column, on the line's first 16 px.
export function Mark({
  status,
  icon,
}: {
  status: Status;
  icon?: "brain" | "graduation-cap";
}) {
  return (
    <span className="flex h-4 w-3.5 shrink-0 items-center justify-center">
      <StatusMark icon={icon} status={status} />
    </span>
  );
}

// A step's state as its mark (the Mac's StatusIcon): spinning, failed, declined, else done (or the step's own icon).
export function StatusMark({
  status,
  icon,
}: {
  status: Status;
  icon?: "brain" | "graduation-cap";
}) {
  if (status === "running") {
    return <Spinner label="Running" />;
  }
  if (status === "failed") {
    return (
      <Icon className="text-red size-3.5" label="Failed" name="circle-xmark" />
    );
  }
  if (status === "declined") {
    return (
      <Icon className="text-orange size-3.5" label="Declined" name="ban" />
    );
  }
  return (
    <Icon
      className={icon ? "size-3.5" : "text-faint size-[13px]"}
      name={icon ?? "check"}
    />
  );
}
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
        <FileRow change={c} cwd={cwd} key={c.path} status={status} />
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
  const toggle = useCallback(() => setOpen((o) => !o), []);
  const path = relative(change.path, cwd);
  const file = path.split("/").pop() ?? path;
  const folder = path.slice(0, Math.max(0, path.length - file.length - 1));
  let verb = "Edited";
  if (change.kind === "add" || change.kind === "create") {
    verb = "Added";
  } else if (change.kind === "delete") {
    verb = "Deleted";
  }
  const { added, removed } = counts(change);
  const opens = !!change.diff;
  return (
    <div className={step}>
      <button
        aria-expanded={opens ? open : undefined}
        className={stepButton}
        disabled={!opens}
        onClick={toggle}
        type="button"
      >
        <Mark status={status} />
        <span className="shrink-0 font-medium">{verb}</span>
        <span className="min-w-0 truncate font-mono" title={path}>
          <span className="font-medium">{file}</span>
          {folder && <span className="text-faint"> {folder}</span>}
        </span>
        {added > 0 && (
          <span className="text-green shrink-0 tabular-nums">+{added}</span>
        )}
        {removed > 0 && (
          <span className="text-red shrink-0 tabular-nums">−{removed}</span>
        )}
        {opens && (
          <Icon
            className={`size-2.5 shrink-0 ${open ? "" : "-rotate-90"}`}
            name="chevron-down"
          />
        )}
      </button>
      {open && opens ? (
        <div className="ml-[22px]">
          <Box change={change} cwd={cwd} />
        </div>
      ) : null}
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
        <Box change={c} cwd={cwd} key={c.path} />
      ))}
    </div>
  );
}

// A path in the task's folder named from it, as the Changes view names it.
const relative = (path: string, cwd?: string | null) =>
  cwd && path.startsWith(`${cwd.replace(TRAILING_SLASH, "")}/`)
    ? path.slice(cwd.replace(TRAILING_SLASH, "").length + 1)
    : path;

// At its top or end, the wheel goes on to the page (or the approval's list) around it; sideways it stays in the box,
// so a swipe at its edge never goes back a page. In the code fill, as Paper's DiffCard: the diff mixes its washes from
// --page (diffs.css), so the box sets --page to that fill.
function Box({ change, cwd }: { change: Change; cwd?: string | null }) {
  return (
    <div className="border-border-subtle bg-code max-h-[420px] shrink-0 overflow-auto overscroll-x-contain rounded-xl border [--page:var(--code)]">
      <Guarded className="p-3" path={change.path}>
        <Diff
          compact
          shown={diffInput({ ...change, path: relative(change.path, cwd) })}
        />
      </Guarded>
    </div>
  );
}

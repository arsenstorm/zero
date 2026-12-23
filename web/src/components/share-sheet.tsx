import { useNavigate } from "@tanstack/react-router";
import { cn } from "cn";
import { useCallback, useState } from "react";
import { haptic } from "../lib/app-shell";
import { foundIn } from "../lib/board";
import { bytes } from "../lib/details";
import { middle } from "../lib/rail";
import { drop, handTo, type Item, type Share, useShare } from "../lib/share";
import { taskTo } from "../lib/task-url";
import { kindOf } from "../lib/tokens";
import { type BoardRow, useZero } from "../lib/zero";
import { StateIcon } from "./state-icon";
import { Dialog, DialogClose, DialogContent, DialogTitle } from "./ui/dialog";
import { Icon } from "./ui/icon";
import { button, primary } from "./ui/look";
import { Spinner } from "./ui/spinner";
import { SearchField, useSearchWords } from "./view";

// Share to Zero: what the iPhone app's share sheet handed the page (lib/share.ts), as tiles, then
// New task with them attached, or a task's box with them attached as a draft, not sent. Cancel drops them.
// Loaded only in the app (routes/__root.tsx).
export default function ShareSheet() {
  const share = useShare();
  // The one closing still drawn as it slides away.
  const [kept, setKept] = useState(share);
  if (share && share !== kept) {
    setKept(share);
  }
  const shown = share ?? kept;
  const openChange = useCallback(
    (open: boolean) => !open && share && drop(share.id),
    [share]
  );
  return (
    <Dialog onOpenChange={openChange} open={!!share}>
      <DialogContent className="app:h-[85dvh] h-[min(560px,calc(100dvh-2rem))] w-[min(480px,calc(100vw-2rem))] gap-3 p-5">
        {shown ? <Sheet share={shown} /> : null}
      </DialogContent>
    </Dialog>
  );
}

const reading = (items: Item[]) => items.some((i) => !(i.file || i.error));

function Sheet({ share }: { share: Share }) {
  const navigate = useNavigate();
  const rows = useZero((s) => s.rows);
  const { search, change: type, clear } = useSearchWords();
  const { id, items } = share;
  const failed = items.filter((i) => i.error);
  // Off until every file is read (or failed), with why on hover.
  let off: string | undefined;
  if (reading(items)) {
    off = "Zero is reading the files from the share";
  } else if (failed.length === items.length) {
    off = "Zero couldn't read any file from the share";
  }
  const newTask = useCallback(() => {
    haptic("light");
    handTo(id, "new");
    navigate({ to: "/new" });
  }, [id, navigate]);
  const toTask = useCallback(
    (session: string) => {
      haptic("light");
      handTo(id, session);
      navigate(taskTo(session));
    },
    [id, navigate]
  );
  // The root list's tasks, the most recent first.
  const tasks = foundIn(
    [...rows].sort((a, b) => (b.at ?? 0) - (a.at ?? 0)),
    search
  );
  return (
    <>
      <div className="flex items-center justify-between gap-3">
        <DialogTitle>Share to Zero</DialogTitle>
        <DialogClose
          className={cn(button, "border-border-strong bg-transparent")}
        >
          Cancel
        </DialogClose>
      </div>
      <ul aria-label="Shared" className="flex shrink-0 gap-2 overflow-x-auto">
        {items.map((item) => (
          <li
            className={`relative h-[72px] shrink-0 ${kindOf(item.type) === "Image" ? "w-[72px]" : "w-[184px]"}`}
            key={item.name}
            title={item.name}
          >
            <Tile item={item} />
          </li>
        ))}
      </ul>
      <button
        className={cn(
          primary,
          "disabled:bg-chip disabled:text-faint h-11 text-base disabled:opacity-100"
        )}
        disabled={!!off}
        onClick={newTask}
        title={off}
        type="button"
      >
        New task
      </button>
      <SearchField
        className="h-11 flex-none px-3.5 md:h-11"
        label="Search tasks"
        onChange={type}
        onClear={clear}
        placeholder="Or add to a task"
        value={search}
      />
      <div className="-mx-1 min-h-0 flex-1 overflow-y-auto">
        {tasks.length ? (
          <ul aria-label="Tasks">
            {tasks.map((row) => (
              <TaskRow key={row.session} off={off} pick={toTask} row={row} />
            ))}
          </ul>
        ) : (
          <p className="text-faint px-2 py-2 text-sm">
            {rows.length ? "No task's name has these words." : "No tasks yet."}
          </p>
        )}
      </div>
      {/* At the foot: a failure said once the files are read shrinks the list, and nothing above it moves. */}
      {failed.map((item) => (
        <p
          className="text-danger shrink-0 text-sm"
          key={item.name}
          role="alert"
        >
          Zero couldn't read {item.name} from the share: {item.error}
        </p>
      ))}
    </>
  );
}

function TaskRow({
  row,
  off,
  pick,
}: {
  row: BoardRow;
  off?: string;
  pick: (session: string) => void;
}) {
  const picked = useCallback(() => pick(row.session), [pick, row.session]);
  return (
    <li>
      <button
        className="hover:bg-hover active:bg-hover flex h-11 w-full items-center gap-3 rounded-xl px-3 text-left text-base transition-colors duration-150 disabled:pointer-events-none"
        disabled={!!off}
        onClick={picked}
        title={off}
        type="button"
      >
        <StateIcon state={row.state} />
        <span className="min-w-0 flex-1 truncate">{row.task}</span>
      </button>
    </li>
  );
}

// A picture, else the file's name, kind and size; a spinner while it is read, a red edge if that failed. A movie is a
// file tile: the console's CSP has no media-src for a blob: video.
function Tile({ item }: { item: Item }) {
  const edge = "border-border-subtle bg-code size-full rounded-xl border";
  const spinner =
    item.file || item.error ? null : (
      <Spinner className="text-faint shrink-0" label="Reading" size={16} />
    );
  const failed = item.error ? "ring-danger ring-2 ring-inset" : "";
  if (kindOf(item.type) === "Image") {
    return item.preview ? (
      <img
        alt={item.name}
        className={cn(edge, "object-cover")}
        height={72}
        src={item.preview}
        width={72}
      />
    ) : (
      <span
        aria-label={item.name}
        className={cn(edge, "flex items-center justify-center", failed)}
        role="img"
      >
        {spinner}
      </span>
    );
  }
  const dot = item.name.lastIndexOf(".");
  const kind =
    kindOf(item.type) === "Video"
      ? "Video"
      : dot > 0 && item.name.slice(dot + 1).toUpperCase();
  const size = item.file?.size ?? item.size;
  return (
    <span className={cn(edge, "flex items-center gap-2.5 px-3", failed)}>
      {spinner ?? (
        <Icon className="text-muted size-5 shrink-0" name="file-content" />
      )}
      <span className="flex min-w-0 flex-col">
        <span className="truncate text-sm">{middle(item.name, 18)}</span>
        <span className="text-faint truncate text-xs tabular-nums">
          {[kind, size > 0 && bytes(size)].filter(Boolean).join(" · ")}
        </span>
      </span>
    </span>
  );
}

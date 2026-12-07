import { useNavigate } from "@tanstack/react-router";
import { type ChangeEvent, useCallback, useState } from "react";
import { haptic } from "../lib/app-shell";
import { foundIn } from "../lib/board";
import { drop, handTo, type Item, type Share, useShare } from "../lib/share";
import { kindOf } from "../lib/tokens";
import { type BoardRow, useZero } from "../lib/zero";
import { AttachedTile } from "./attachments";
import { StateIcon } from "./state-icon";
import { Dialog, DialogClose, DialogContent, DialogTitle } from "./ui/dialog";
import { button, field, primary } from "./ui/look";
import { Spinner } from "./ui/spinner";

// Share to Zero: what the iPhone app's share sheet handed the page (lib/share.ts), as the composer's own tiles, then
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
      <DialogContent className="app:h-[85dvh] h-[min(560px,calc(100dvh-2rem))] w-[min(480px,calc(100vw-2rem))]">
        {shown ? <Sheet share={shown} /> : null}
      </DialogContent>
    </Dialog>
  );
}

const reading = (items: Item[]) => items.some((i) => !(i.file || i.error));

function Sheet({ share }: { share: Share }) {
  const navigate = useNavigate();
  const rows = useZero((s) => s.rows);
  const [search, setSearch] = useState("");
  const type = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setSearch(e.target.value),
    []
  );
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
      navigate({ to: "/t/$id", params: { id: session } });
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
        <DialogClose className={button}>Cancel</DialogClose>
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
        className={`${primary} shrink-0`}
        disabled={!!off}
        onClick={newTask}
        title={off}
        type="button"
      >
        New task
      </button>
      <input
        aria-label="Search tasks"
        autoComplete="off"
        className={`${field} shrink-0`}
        data-1p-ignore
        onChange={type}
        placeholder="Or add to a task"
        spellCheck={false}
        type="search"
        value={search}
      />
      <div className="-mx-1 min-h-0 flex-1 overflow-y-auto px-1">
        {tasks.length ? (
          <ul
            aria-label="Tasks"
            className="divide-stroke border-stroke divide-y overflow-hidden rounded-2xl border"
          >
            {tasks.map((row) => (
              <TaskRow key={row.session} off={off} pick={toTask} row={row} />
            ))}
          </ul>
        ) : (
          <p className="text-muted px-1 py-2 text-[13px]">
            {rows.length ? "No task's name has these words." : "No tasks yet."}
          </p>
        )}
      </div>
      {/* At the foot: a failure said once the files are read shrinks the list, and nothing above it moves. */}
      {failed.map((item) => (
        <p
          className="text-red shrink-0 text-[13px]"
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
        className="hover:bg-hover active:bg-hover flex h-11 w-full items-center gap-2.5 px-4 text-left text-[15px] transition-colors duration-150 disabled:opacity-40 md:h-9 md:text-sm"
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

// The composer's own tile: a picture, else the file's name and size; one still being read under a spinner, one that
// failed edged in red. A movie is a file tile: the console's CSP has no media-src for a blob: video.
const none = Promise.resolve("");
function Tile({ item }: { item: Item }) {
  const image = kindOf(item.type) === "Image";
  // Not an image: its bytes as a file of no kind, which the tile draws by its name and size.
  const file =
    image && item.file
      ? item.file
      : new File(item.file ? [item.file] : [], item.name, {
          type: image ? item.type : "",
        });
  return (
    <>
      <AttachedTile
        attached={{
          id: item.name,
          file,
          kept: none,
          preview: item.preview ?? "",
        }}
      />
      {item.file || item.error ? null : (
        <span className="absolute inset-0 flex items-center justify-center rounded-[10px] bg-black/30">
          <Spinner className="text-white" label="Reading" size={16} />
        </span>
      )}
      {item.error ? (
        <span className="ring-red absolute inset-0 rounded-[10px] ring-2 ring-inset" />
      ) : null}
    </>
  );
}

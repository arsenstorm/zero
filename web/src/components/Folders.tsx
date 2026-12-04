import { Icon } from "./ui/icon";
import { type RefObject, useEffect, useRef, useState } from "react";
import { errorText, useZero, zero } from "../lib/zero";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "./ui/dialog";
import {
  picked,
  Select,
  SelectContent,
  SelectItem,
  SelectSeparator,
  SelectTrigger,
  SelectValue,
} from "./ui/select";

// New task's folder, as the Mac's chip: the project folders zerod keeps, a new folder in ~/Zero, then Add folder…
// under a line. Neither of the last two is a full path, so no folder can take their place.
const NEW = "new";
const ADD = "add";

export function ProjectPick({
  value,
  onChange,
  className,
}: {
  value: string | null;
  onChange: (path: string | null) => void;
  className?: string;
}) {
  const listed = useZero((s) => s.projects);
  // Until zerod's list is read, the project kept from last time by its folder's name: a task sent then starts in it.
  const projects =
    listed ??
    (value
      ? [
          {
            path: value,
            name: value.slice(value.lastIndexOf("/") + 1) || value,
          },
        ]
      : []);
  const ready = useZero((s) => s.status === "ready");
  const [adding, setAdding] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  // An older zerod has no project folders: the pick then offers a new folder, and Add folder… says why it can't.
  useEffect(() => {
    if (ready) {
      zero.projectFolders().catch(() => {});
    }
  }, [ready]);
  const chosen = projects.find((p) => p.path === value);
  const items = {
    ...Object.fromEntries(projects.map((p) => [p.path, p.name])),
    [NEW]: "Project",
    [ADD]: "Add folder",
  };
  return (
    <>
      <Select
        items={items}
        value={chosen?.path ?? NEW}
        onValueChange={picked((v) =>
          v === ADD ? setAdding(true) : onChange(v === NEW ? null : v)
        )}
      >
        <SelectTrigger
          ref={trigger}
          aria-label="Project"
          title={chosen?.path}
          className={className}
        >
          <Icon name="folder" className="size-3.5 shrink-0" />
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {projects.map((p) => (
            <SelectItem key={p.path} value={p.path} title={p.path}>
              {p.name}
            </SelectItem>
          ))}
          <SelectItem value={NEW}>New folder in ~/Zero</SelectItem>
          <SelectSeparator />
          <SelectItem value={ADD}>
            <span className="flex items-center gap-2">
              <Icon name="plus" className="size-4" />
              Add folder
            </span>
          </SelectItem>
        </SelectContent>
      </Select>
      <AddFolder
        open={adding}
        onOpenChange={setAdding}
        finalFocus={trigger}
        onAdded={onChange}
      />
    </>
  );
}

type Listing = { path: string; folders: string[] };

// Finder's panel, as a phone can have it: the folders under the user's home, a level at a time, the one open added.
function AddFolder({
  open,
  onOpenChange,
  finalFocus,
  onAdded,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  finalFocus: RefObject<HTMLButtonElement | null>;
  onAdded: (path: string) => void;
}) {
  const [home, setHome] = useState<string | null>(null);
  const [at, setAt] = useState<Listing | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // The folder asked for last: an answer for one the user has already left is dropped.
  const wanted = useRef<string | undefined>(undefined);
  // Gone in or up, the row pressed is gone: the focus goes to the new listing's first row (else the list).
  const list = useRef<HTMLUListElement>(null);
  const moved = useRef(false);
  useEffect(() => {
    if (!moved.current || !at) {
      return;
    }
    moved.current = false;
    (list.current?.querySelector("button") ?? list.current)?.focus();
  }, [at]);
  const go = (path?: string) => {
    moved.current = path !== undefined;
    wanted.current = path;
    setError(null);
    zero.browseFolders(path).then(
      (got) => {
        if (wanted.current !== path) {
          return;
        }
        setHome((h) => h ?? got.path);
        setAt(got);
      },
      (e) =>
        wanted.current === path &&
        setError(`Zero couldn't open it: ${errorText(e)}`)
    );
  };
  useEffect(() => {
    if (!open) {
      return;
    }
    setAt(null);
    setHome(null);
    go();
  }, [open]);

  const name =
    at &&
    (at.path === home ? "~" : at.path.slice(at.path.lastIndexOf("/") + 1));
  const shown =
    at && home && (at.path === home ? "~" : `~${at.path.slice(home.length)}`);
  async function add() {
    if (!at) {
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await zero.addProjectFolder(at.path);
      onAdded(at.path);
      onOpenChange(false);
    } catch (e) {
      setError(`Zero couldn't add it: ${errorText(e)}`);
    } finally {
      setBusy(false);
    }
  }
  return (
    <Dialog open={open} onOpenChange={(open) => !busy && onOpenChange(open)}>
      <DialogContent
        finalFocus={finalFocus}
        className="w-[min(400px,calc(100vw-2rem))]"
      >
        <div className="flex flex-col gap-1.5">
          <DialogTitle>Add a folder</DialogTitle>
          <DialogDescription>
            New tasks can start in it from now on.
          </DialogDescription>
        </div>
        <div className="flex flex-col gap-1">
          <div className="flex h-11 items-center gap-1 md:h-9">
            {/* Up a level by the path itself, never "..": hidden at home, where browsing stops. */}
            {at && home && at.path !== home && (
              <button
                type="button"
                aria-label="Enclosing folder"
                onClick={() => go(at.path.slice(0, at.path.lastIndexOf("/")))}
                className="relative flex size-11 shrink-0 items-center justify-center rounded-lg text-muted transition-colors duration-150 hover:bg-hover hover:text-ink md:size-8"
              >
                <Icon name="chevron-right" className="rotate-180 size-4" />
              </button>
            )}
            <span
              className="truncate px-1 text-sm font-medium"
              title={at?.path}
            >
              {shown}
            </span>
          </div>
          <ul
            ref={list}
            tabIndex={-1}
            aria-label="Folders"
            className="h-64 overflow-y-auto overscroll-contain rounded-xl border border-menu-stroke p-1"
          >
            {at?.folders.map((folder) => (
              <li key={folder}>
                <button
                  type="button"
                  onClick={() => go(`${at.path}/${folder}`)}
                  className="flex h-8 w-full items-center gap-2 rounded-lg px-2 text-left text-[13px] transition-colors duration-150 hover:bg-hover pointer-coarse:h-11 pointer-coarse:text-[15px]"
                >
                  <Icon name="folder" className="size-4 shrink-0 text-muted" />
                  <span className="flex-1 truncate">{folder}</span>
                  <Icon
                    name="chevron-right"
                    className="size-3.5 shrink-0 text-muted"
                  />
                </button>
              </li>
            ))}
            {at?.folders.length === 0 && (
              <li className="flex h-full items-center justify-center text-sm text-muted">
                No folders in here
              </li>
            )}
          </ul>
        </div>
        {error && (
          <p role="alert" className="text-sm text-red">
            {error}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <DialogClose
            disabled={busy}
            className="relative after:absolute after:-inset-y-1 after:inset-x-0 md:after:hidden h-9 rounded-lg px-3.5 text-sm font-medium transition-colors duration-150 hover:bg-hover md:h-8"
          >
            Cancel
          </DialogClose>
          <button
            type="button"
            disabled={busy || !at}
            onClick={add}
            className="relative after:absolute after:-inset-y-1 after:inset-x-0 md:after:hidden h-9 max-w-[60%] rounded-lg bg-knob px-3.5 text-sm font-medium text-on-knob transition-[scale] duration-150 active:scale-[0.96] disabled:opacity-60 md:h-8"
          >
            {/* The words clipped in a span: clipped on the button, its 44 px to hit on a phone went with them. */}
            <span className="block truncate">
              Add {name ? `“${name}”` : "folder"}
            </span>
          </button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

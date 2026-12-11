import {
  type RefObject,
  useCallback,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
} from "react";
import type { StartOn } from "../lib/network";
import { errorText, type Project, useZero, zero } from "../lib/zero";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogTitle,
} from "./ui/dialog";
import { Icon } from "./ui/icon";
import { button, iconButton, primary } from "./ui/look";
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

// On another machine (`machine`), its folders as its zerod lists them (useTheirProjects); none to add from here (its
// folders aren't browsed from this one). One that can't list them yet: the chip off, the task in a new folder in its ~/Zero.
export function ProjectPick({
  value,
  onChange,
  className,
  machine,
}: {
  value: string | null;
  onChange: (path: string | null) => void;
  className?: string;
  machine?: StartOn & { projects: Project[] | null | undefined };
}) {
  const here = useZero((s) => s.projects);
  const listed = machine ? machine.projects : here;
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
  const trigger = useRef<HTMLButtonElement | null>(null);
  // An older zerod has no project folders: the pick then offers a new folder, and Add folder… says why it can't.
  useEffect(() => {
    if (ready) {
      zero.projectFolders().catch(() => undefined);
    }
  }, [ready]);
  const chosen = projects.find((p) => p.path === value);
  const items = {
    ...Object.fromEntries(projects.map((p) => [p.path, p.name])),
    [NEW]: "Project",
    [ADD]: "Add folder",
  };
  const unlisted = machine?.projects === null;
  return (
    <>
      <Select
        disabled={unlisted}
        items={items}
        onValueChange={picked((v) =>
          v === ADD ? setAdding(true) : onChange(v === NEW ? null : v)
        )}
        value={chosen?.path ?? NEW}
      >
        <SelectTrigger
          aria-label="Project"
          className={className}
          ref={trigger}
          title={
            unlisted
              ? `${machine?.name}'s folders can't be listed from here yet: the task starts in a new folder in ~/Zero there`
              : chosen?.path
          }
        >
          <Icon className="size-3.5 shrink-0" name="folder" />
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {projects.map((p) => (
            <SelectItem key={p.path} title={p.path} value={p.path}>
              {p.name}
            </SelectItem>
          ))}
          <SelectItem value={NEW}>New folder in ~/Zero</SelectItem>
          {machine ? null : (
            <>
              <SelectSeparator />
              <SelectItem value={ADD}>
                <span className="flex items-center gap-2">
                  <Icon className="size-4" name="plus" />
                  Add folder
                </span>
              </SelectItem>
            </>
          )}
        </SelectContent>
      </Select>
      <FolderBrowser
        action="Add"
        detail="New tasks can start in it from now on."
        finalFocus={trigger}
        onOpenChange={setAdding}
        open={adding}
        pick={addFolder(onChange)}
        title="Add a folder"
      />
    </>
  );
}

// Another machine's project folders, as its zerod lists them: undefined while asked, null if it can't list them here.
export function useTheirProjects(key: string | null) {
  const [listed, setListed] = useState<{
    key: string;
    projects: Project[] | null;
  } | null>(null);
  useEffect(() => {
    if (!key) {
      return;
    }
    let mine = true;
    zero.call("projectFolders", { device: key }).then(
      (got) =>
        mine && setListed({ key, projects: (got as Project[] | null) ?? [] }),
      () => mine && setListed({ key, projects: null })
    );
    return () => {
      mine = false;
    };
  }, [key]);
  return listed?.key === key ? listed.projects : undefined;
}

interface Listing {
  folders: string[];
  path: string;
}

// Add folder: the folder kept as a project, then picked.
const addFolder = (then: (path: string) => void) => async (path: string) => {
  await zero.addProjectFolder(path).catch((e) => {
    throw new Error(`Zero couldn't add it: ${errorText(e)}`);
  });
  then(path);
};

// Finder's panel, as a phone can have it: the folders under the user's home on a machine (this one, else `device`), a
// level at a time, the one open picked (`action` and its name on the button). A refused pick says why and stays open.
export function FolderBrowser({
  open,
  onOpenChange,
  finalFocus,
  pick,
  title,
  detail,
  action,
  device,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  finalFocus: RefObject<HTMLElement | null>;
  pick: (path: string) => unknown;
  title: string;
  detail: string;
  action: string;
  device?: string;
}) {
  const [home, setHome] = useState<string | null>(null);
  const [at, setAt] = useState<Listing | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // The folder asked for last: an answer for one the user has already left is dropped.
  const wanted = useRef<string | undefined>(undefined);
  // Gone in or up, the row pressed is gone: the focus goes to the new listing's first row (else the list).
  const list = useRef<HTMLUListElement | null>(null);
  const moved = useRef<boolean>(false);
  useEffect(() => {
    if (!(moved.current && at)) {
      return;
    }
    moved.current = false;
    (list.current?.querySelector("button") ?? list.current)?.focus();
  }, [at]);
  const go = useCallback(
    (path?: string) => {
      moved.current = path !== undefined;
      wanted.current = path;
      setError(null);
      zero.browseFolders(path, device).then(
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
    },
    [device]
  );
  // Opened: from the start again, at its home.
  const opened = useEffectEvent(() => {
    setAt(null);
    setHome(null);
    go();
  });
  useEffect(() => {
    if (open) {
      opened();
    }
  }, [open]);

  const name =
    at &&
    (at.path === home ? "~" : at.path.slice(at.path.lastIndexOf("/") + 1));
  const shown =
    at && home && (at.path === home ? "~" : `~${at.path.slice(home.length)}`);
  const add = useCallback(async () => {
    if (!at) {
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await pick(at.path);
      onOpenChange(false);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }, [at, pick, onOpenChange]);
  const openChange = useCallback(
    (opening: boolean) => !busy && onOpenChange(opening),
    [busy, onOpenChange]
  );
  const up = useCallback(
    () => at && go(at.path.slice(0, at.path.lastIndexOf("/"))),
    [at, go]
  );
  return (
    <Dialog onOpenChange={openChange} open={open}>
      <DialogContent
        className="w-[min(400px,calc(100vw-2rem))]"
        finalFocus={finalFocus}
      >
        <div className="flex flex-col gap-1.5">
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>{detail}</DialogDescription>
        </div>
        <div className="flex flex-col gap-1">
          <div className="flex h-11 items-center gap-1 md:h-9">
            {/* Up a level by the path itself, never "..": hidden at home, where browsing stops. */}
            {at && home && at.path !== home && (
              <button
                aria-label="Enclosing folder"
                className={iconButton}
                onClick={up}
                type="button"
              >
                <Icon className="size-4 rotate-180" name="chevron-right" />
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
            aria-label="Folders"
            className="border-menu-stroke h-64 overflow-y-auto overscroll-contain rounded-xl border p-1"
            ref={list}
            tabIndex={-1}
          >
            {at?.folders.map((folder) => (
              <FolderRow folder={folder} go={go} key={folder} path={at.path} />
            ))}
            {at?.folders.length === 0 && (
              <li className="text-muted flex h-full items-center justify-center text-sm">
                No folders in here
              </li>
            )}
          </ul>
        </div>
        {error ? (
          <p className="text-red text-sm" role="alert">
            {error}
          </p>
        ) : null}
        <DialogFooter>
          <DialogClose className={button} disabled={busy}>
            Cancel
          </DialogClose>
          <button
            className={`${primary} max-w-[60%]`}
            disabled={busy || !at}
            onClick={add}
            type="button"
          >
            {/* The words clipped in a span: clipped on the button, its 44 px to hit on a phone went with them. */}
            <span className="block truncate">
              {action} {name ? `“${name}”` : "folder"}
            </span>
          </button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function FolderRow({
  path,
  folder,
  go,
}: {
  path: string;
  folder: string;
  go: (path: string) => void;
}) {
  const open = useCallback(() => go(`${path}/${folder}`), [go, path, folder]);
  return (
    <li>
      <button
        className="hover:bg-hover flex h-8 w-full items-center gap-2 rounded-lg px-2 text-left text-[13px] transition-colors duration-150 pointer-coarse:h-11 pointer-coarse:text-[15px]"
        onClick={open}
        type="button"
      >
        <Icon className="text-muted size-4 shrink-0" name="folder" />
        <span className="flex-1 truncate">{folder}</span>
        <Icon className="text-muted size-3.5 shrink-0" name="chevron-right" />
      </button>
    </li>
  );
}

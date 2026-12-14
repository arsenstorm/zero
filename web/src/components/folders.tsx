import { lazy, Suspense, useEffect, useRef, useState } from "react";
import type { StartOn } from "../lib/network";
import { errorText, type Project, useZero, zero } from "../lib/zero";
import { Icon } from "./ui/icon";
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
// Read when Add folder is first picked, so the first load doesn't carry it.
const FolderBrowser = lazy(() =>
  import("./folder-browser").then((m) => ({ default: m.FolderBrowser }))
);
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
      {adding ? (
        <Suspense>
          <FolderBrowser
            action="Add"
            detail="New tasks can start in it from now on."
            finalFocus={trigger}
            onOpenChange={setAdding}
            open
            pick={addFolder(onChange)}
            title="Add a folder"
          />
        </Suspense>
      ) : null}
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

// Add folder: the folder kept as a project, then picked.
const addFolder = (then: (path: string) => void) => async (path: string) => {
  await zero.addProjectFolder(path).catch((e) => {
    throw new Error(`Zero couldn't add it: ${errorText(e)}`);
  });
  then(path);
};

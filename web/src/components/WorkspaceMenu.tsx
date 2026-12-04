import { type FormEvent, useState } from "react";
import { useZero, type Workspace, zero } from "../lib/zero";
import { Confirm } from "./Confirm";
import { Dialog, DialogClose, DialogContent, DialogTitle } from "./ui/dialog";
import { DropdownMenuItem, DropdownMenuSeparator } from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { button, field, primary } from "./ui/look";
import {
  WorkspaceGlyph,
  workspaceColors,
  workspaceIcons,
} from "./WorkspaceMark";

// Apart from Settings so the rail's tile menu doesn't bring all of Settings into the first load.
/** A workspace's menu in Settings: Edit…, Move up, Move down, Delete…; `edit` alone for the rail's tile. `fail` says
 *  a refusal (null once one goes through). */
export function useWorkspaceMenu(fail: (said: string | null) => void) {
  const workspaces = useZero((s) => s.workspaces);
  const [editing, setEditing] = useState<Workspace | null>(null);
  const [deleting, setDeleting] = useState<Workspace | null>(null);
  const run = (what: string, work: Promise<unknown>) =>
    work.then(
      () => fail(null),
      (e: Error) => fail(`Zero couldn't ${what}: ${e.message}`)
    );
  const move = (at: number, by: number) => {
    const order = workspaces.map((w) => w.id);
    [order[at], order[at + by]] = [order[at + by], order[at]];
    run("move it", zero.reorderWorkspaces(order));
  };
  const items = (w: Workspace) => {
    const at = workspaces.findIndex((o) => o.id === w.id);
    return (
      <>
        <DropdownMenuItem onClick={() => setEditing(w)}>
          <Icon name="pen" />
          Edit
        </DropdownMenuItem>
        <DropdownMenuItem disabled={at <= 0} onClick={() => move(at, -1)}>
          <Icon name="arrow-up" />
          Move up
        </DropdownMenuItem>
        <DropdownMenuItem
          disabled={at < 0 || at === workspaces.length - 1}
          onClick={() => move(at, 1)}
        >
          <Icon className="rotate-180" name="arrow-up" />
          Move down
        </DropdownMenuItem>
        {w.id !== "zero" && (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuItem onClick={() => setDeleting(w)}>
              <Icon name="trash" />
              Delete
            </DropdownMenuItem>
          </>
        )}
      </>
    );
  };
  const dialogs = (
    <>
      {editing ? (
        <EditWorkspace
          onClose={() => setEditing(null)}
          save={(w) => run("save it", zero.saveWorkspace(w))}
          workspace={editing}
        />
      ) : null}
      {deleting ? (
        <Confirm
          action="Delete"
          detail="Its tasks are Zero's again."
          onClose={() => setDeleting(null)}
          // Closes at once: the workspace goes from the lists (zero.guess); refused, it comes back and `fail` says why.
          run={async () => {
            run("delete it", zero.deleteWorkspace(deleting.id));
          }}
          title={`Delete ${deleting.name}?`}
        />
      ) : null}
    </>
  );
  return { items, edit: setEditing, dialogs };
}

// A workspace's name, icon and colour, as New workspace picks them: shown at once, a refusal in the page's error line.
function EditWorkspace({
  workspace,
  onClose,
  save: saved,
}: {
  workspace: Workspace;
  onClose: () => void;
  save: (workspace: Workspace) => void;
}) {
  const [name, setName] = useState(workspace.name);
  const [glyph, setGlyph] = useState(workspace.glyph);
  const [color, setColor] = useState(workspace.color);
  const cell =
    "flex size-11 items-center justify-center rounded-lg transition-colors duration-150 hover:bg-hover aria-pressed:bg-page aria-pressed:shadow-float md:size-9";
  function save(e: FormEvent) {
    e.preventDefault();
    saved({ ...workspace, name: name.trim(), glyph, color });
    onClose();
  }
  return (
    <Dialog onOpenChange={(open) => !open && onClose()} open>
      <DialogContent>
        <form className="flex flex-col gap-4" onSubmit={save}>
          <DialogTitle className="line-clamp-2 wrap-anywhere">
            Edit {workspace.name}
          </DialogTitle>
          <label className="flex flex-col gap-1.5 text-sm font-medium">
            Name
            <input
              autoFocus
              className={field}
              data-1p-ignore
              disabled={workspace.id === "zero"}
              onChange={(e) => setName(e.target.value)}
              value={name}
            />
          </label>
          {workspace.id !== "zero" && (
            <>
              <div
                aria-label="Icon"
                className="bg-well flex flex-wrap gap-1 rounded-xl p-1.5"
                role="group"
              >
                {workspaceIcons.map((icon) => (
                  <button
                    aria-label={icon}
                    aria-pressed={glyph === icon}
                    className={cell}
                    key={icon}
                    onClick={() => setGlyph(icon)}
                    type="button"
                  >
                    <WorkspaceGlyph
                      className="size-4"
                      fill="outline"
                      glyph={icon}
                    />
                  </button>
                ))}
              </div>
              <div
                aria-label="Colour"
                className="bg-well flex flex-wrap gap-1 rounded-xl p-1.5"
                role="group"
              >
                {["", ...Object.keys(workspaceColors)].map((c) => (
                  <button
                    aria-label={c || "No colour"}
                    aria-pressed={color === c}
                    className={cell}
                    key={c || "none"}
                    onClick={() => setColor(c)}
                    type="button"
                  >
                    <span
                      className="border-stroke size-4 rounded-full border"
                      style={{ background: workspaceColors[c] }}
                    />
                  </button>
                ))}
              </div>
            </>
          )}

          <div className="flex justify-end gap-2">
            <DialogClose className={button} type="button">
              Cancel
            </DialogClose>
            <button className={primary} disabled={!name.trim()} type="submit">
              Save
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

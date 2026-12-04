import { type FormEvent, useState } from "react";
import { type Workspace, useZero, zero } from "../lib/zero";
import { Confirm } from "./Confirm";
import { Dialog, DialogClose, DialogContent, DialogTitle } from "./ui/dialog";
import { DropdownMenuItem, DropdownMenuSeparator } from "./ui/dropdown-menu";
import { button, field, primary } from "./ui/look";
import {
  WorkspaceGlyph,
  workspaceColors,
  workspaceIcons,
} from "./WorkspaceMark";
import { Icon } from "./ui/icon";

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
          <Icon name="arrow-up" className="rotate-180" />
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
      {editing && (
        <EditWorkspace
          workspace={editing}
          onClose={() => setEditing(null)}
          save={(w) => run("save it", zero.saveWorkspace(w))}
        />
      )}
      {deleting && (
        <Confirm
          title={`Delete ${deleting.name}?`}
          detail="Its tasks are Zero's again."
          action="Delete"
          onClose={() => setDeleting(null)}
          // Closes at once: the workspace goes from the lists (zero.guess); refused, it comes back and `fail` says why.
          run={async () =>
            void run("delete it", zero.deleteWorkspace(deleting.id))
          }
        />
      )}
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
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent>
        <form onSubmit={save} className="flex flex-col gap-4">
          <DialogTitle className="line-clamp-2 wrap-anywhere">
            Edit {workspace.name}
          </DialogTitle>
          <label className="flex flex-col gap-1.5 text-sm font-medium">
            Name
            <input
              data-1p-ignore
              value={name}
              onChange={(e) => setName(e.target.value)}
              autoFocus
              disabled={workspace.id === "zero"}
              className={field}
            />
          </label>
          {workspace.id !== "zero" && (
            <>
              <div
                role="group"
                aria-label="Icon"
                className="flex flex-wrap gap-1 rounded-xl bg-well p-1.5"
              >
                {workspaceIcons.map((icon) => (
                  <button
                    key={icon}
                    type="button"
                    aria-label={icon}
                    aria-pressed={glyph === icon}
                    onClick={() => setGlyph(icon)}
                    className={cell}
                  >
                    <WorkspaceGlyph
                      glyph={icon}
                      fill="outline"
                      className="size-4"
                    />
                  </button>
                ))}
              </div>
              <div
                role="group"
                aria-label="Colour"
                className="flex flex-wrap gap-1 rounded-xl bg-well p-1.5"
              >
                {["", ...Object.keys(workspaceColors)].map((c) => (
                  <button
                    key={c || "none"}
                    type="button"
                    aria-label={c || "No colour"}
                    aria-pressed={color === c}
                    onClick={() => setColor(c)}
                    className={cell}
                  >
                    <span
                      className="size-4 rounded-full border border-stroke"
                      style={{ background: workspaceColors[c] }}
                    />
                  </button>
                ))}
              </div>
            </>
          )}

          <div className="flex justify-end gap-2">
            <DialogClose type="button" className={button}>
              Cancel
            </DialogClose>
            <button type="submit" disabled={!name.trim()} className={primary}>
              Save
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

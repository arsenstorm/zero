import { type ChangeEvent, type FormEvent, useCallback, useState } from "react";
import { useZero, type Workspace, zero } from "../lib/zero";
import { Confirm } from "./confirm";
import { Dialog, DialogClose, DialogContent, DialogTitle } from "./ui/dialog";
import { DropdownMenuItem, DropdownMenuSeparator } from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { button, field, primary } from "./ui/look";
import {
  WorkspaceGlyph,
  workspaceColors,
  workspaceIcons,
} from "./workspace-mark";

// Apart from Settings so the rail's tile menu doesn't bring all of Settings into the first load.
/** A workspace's menu in Settings: Edit…, Move up, Move down, Delete…; `edit` alone for the rail's tile. `fail` says
 *  a refusal (null once one goes through). */
export function useWorkspaceMenu(fail: (said: string | null) => void) {
  const workspaces = useZero((s) => s.workspaces);
  const [editing, setEditing] = useState<Workspace | null>(null);
  const [deleting, setDeleting] = useState<Workspace | null>(null);
  const run = useCallback(
    (what: string, work: Promise<unknown>) =>
      work.then(
        () => fail(null),
        (e: Error) => fail(`Zero couldn't ${what}: ${e.message}`)
      ),
    [fail]
  );
  const move = useCallback(
    (at: number, by: number) => {
      const order = workspaces.map((w) => w.id);
      [order[at], order[at + by]] = [order[at + by], order[at]];
      run("move it", zero.reorderWorkspaces(order));
    },
    [workspaces, run]
  );
  const items = (w: Workspace) => (
    <WorkspaceItems
      at={workspaces.findIndex((o) => o.id === w.id)}
      count={workspaces.length}
      edit={setEditing}
      move={move}
      remove={setDeleting}
      workspace={w}
    />
  );
  const stopEditing = useCallback(() => setEditing(null), []);
  const save = useCallback(
    (w: Workspace) => run("save it", zero.saveWorkspace(w)),
    [run]
  );
  const stopDeleting = useCallback(() => setDeleting(null), []);
  const deletingId = deleting?.id;
  // Closes at once: the workspace goes from the lists (zero.guess); refused, it comes back and `fail` says why.
  const remove = useCallback(() => {
    if (deletingId) {
      run("delete it", zero.deleteWorkspace(deletingId));
    }
  }, [deletingId, run]);
  const dialogs = (
    <>
      {editing ? (
        <EditWorkspace onClose={stopEditing} save={save} workspace={editing} />
      ) : null}
      {deleting ? (
        <Confirm
          action="Delete"
          detail="Its tasks are Zero's again."
          onClose={stopDeleting}
          run={remove}
          title={`Delete ${deleting.name}?`}
        />
      ) : null}
    </>
  );
  return { items, edit: setEditing, dialogs };
}

function WorkspaceItems({
  workspace: w,
  at,
  count,
  edit,
  move,
  remove,
}: {
  workspace: Workspace;
  at: number;
  count: number;
  edit: (w: Workspace) => void;
  move: (at: number, by: number) => void;
  remove: (w: Workspace) => void;
}) {
  const editIt = useCallback(() => edit(w), [edit, w]);
  const up = useCallback(() => move(at, -1), [move, at]);
  const down = useCallback(() => move(at, 1), [move, at]);
  const removeIt = useCallback(() => remove(w), [remove, w]);
  return (
    <>
      <DropdownMenuItem onClick={editIt}>
        <Icon name="pen" />
        Edit
      </DropdownMenuItem>
      <DropdownMenuItem disabled={at <= 0} onClick={up}>
        <Icon name="arrow-up" />
        Move up
      </DropdownMenuItem>
      <DropdownMenuItem disabled={at < 0 || at === count - 1} onClick={down}>
        <Icon className="rotate-180" name="arrow-up" />
        Move down
      </DropdownMenuItem>
      {w.id !== "zero" && (
        <>
          <DropdownMenuSeparator />
          <DropdownMenuItem onClick={removeIt}>
            <Icon name="trash" />
            Delete
          </DropdownMenuItem>
        </>
      )}
    </>
  );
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
  const save = useCallback(
    (e: FormEvent) => {
      e.preventDefault();
      saved({ ...workspace, name: name.trim(), glyph, color });
      onClose();
    },
    [saved, workspace, name, glyph, color, onClose]
  );
  const openChange = useCallback(
    (open: boolean) => !open && onClose(),
    [onClose]
  );
  const type = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setName(e.target.value),
    []
  );
  return (
    <Dialog onOpenChange={openChange} open>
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
              onChange={type}
              value={name}
            />
          </label>
          {workspace.id !== "zero" && (
            <>
              <fieldset
                aria-label="Icon"
                className="bg-well flex min-w-0 flex-wrap gap-1 rounded-xl p-1.5"
              >
                {workspaceIcons.map((icon) => (
                  <GlyphCell
                    chosen={glyph === icon}
                    icon={icon}
                    key={icon}
                    pick={setGlyph}
                  />
                ))}
              </fieldset>
              <fieldset
                aria-label="Colour"
                className="bg-well flex min-w-0 flex-wrap gap-1 rounded-xl p-1.5"
              >
                {["", ...Object.keys(workspaceColors)].map((c) => (
                  <ColorCell
                    chosen={color === c}
                    color={c}
                    key={c || "none"}
                    pick={setColor}
                  />
                ))}
              </fieldset>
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

const cell =
  "flex size-11 items-center justify-center rounded-lg transition-colors duration-150 hover:bg-hover aria-pressed:bg-page aria-pressed:shadow-float md:size-9";

function GlyphCell({
  icon,
  chosen,
  pick,
}: {
  icon: string;
  chosen: boolean;
  pick: (icon: string) => void;
}) {
  const click = useCallback(() => pick(icon), [pick, icon]);
  return (
    <button
      aria-label={icon}
      aria-pressed={chosen}
      className={cell}
      onClick={click}
      type="button"
    >
      <WorkspaceGlyph className="size-4" fill="outline" glyph={icon} />
    </button>
  );
}

function ColorCell({
  color,
  chosen,
  pick,
}: {
  color: string;
  chosen: boolean;
  pick: (color: string) => void;
}) {
  const click = useCallback(() => pick(color), [pick, color]);
  return (
    <button
      aria-label={color || "No colour"}
      aria-pressed={chosen}
      className={cell}
      onClick={click}
      type="button"
    >
      <span
        className="border-stroke size-4 rounded-full border"
        style={{ background: workspaceColors[color] }}
      />
    </button>
  );
}

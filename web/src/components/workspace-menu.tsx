import { lazy, Suspense, useCallback, useState } from "react";
import { useZero, type Workspace, zero } from "../lib/zero";
import { DropdownMenuItem, DropdownMenuSeparator } from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";

// What opens on a click loads on that click: out of the rail's first load.
const EditWorkspace = lazy(() => import("./edit-workspace"));
const Confirm = lazy(() =>
  import("./confirm").then((m) => ({ default: m.Confirm }))
);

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
    <Suspense>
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
    </Suspense>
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

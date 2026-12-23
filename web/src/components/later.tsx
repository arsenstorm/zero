import { useNavigate } from "@tanstack/react-router";
import {
  type ChangeEvent,
  type KeyboardEvent,
  type ReactNode,
  useCallback,
  useState,
} from "react";
import { copy } from "../lib/copy";
import { keys, pressed } from "../lib/keys";
import { taskIn } from "../lib/task-path";
import { taskTo } from "../lib/task-url";
import { errorText, type LaterItem, zero } from "../lib/zero";
import { startFrom } from "./new-task";
import { Failed } from "./task-menu";
import { BarMenu } from "./top-bar";
import { RowMenu } from "./ui/context-menu";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogTitle,
} from "./ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
  ShareItem,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { area, button, danger, field, fieldLabel, primary } from "./ui/look";
import { views } from "./view";

// A note the user writes: what's to be done in a sentence, and what's behind it in Markdown, as the Mac's New note.
export function NewNote({
  open,
  onOpenChange,
  onSaved,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSaved: (id: string) => void;
}) {
  const [note, setNote] = useState("");
  const [artifact, setArtifact] = useState("");
  // Its page at once; refused, it goes from the list and the Rail says why.
  const create = useCallback(
    (e: React.FormEvent) => {
      e.preventDefault();
      if (!note.trim()) {
        return;
      }
      const { id, made } = zero.saveNote(note, artifact);
      // Refused: the words are back in the box for the next New note.
      const [said, details] = [note, artifact];
      made.catch((error) => {
        zero.fail(`Zero couldn't save it: ${errorText(error)}`);
        setNote(said);
        setArtifact(details);
      });
      setNote("");
      setArtifact("");
      onOpenChange(false);
      onSaved(id);
    },
    [note, artifact, onOpenChange, onSaved]
  );
  const typeNote = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setNote(e.target.value),
    []
  );
  const typeDetails = useCallback(
    (e: ChangeEvent<HTMLTextAreaElement>) => setArtifact(e.target.value),
    []
  );
  const key = useCallback(
    (e: KeyboardEvent<HTMLTextAreaElement>) =>
      pressed(e, keys.saveLater.chord) &&
      note.trim() &&
      e.currentTarget.form?.requestSubmit(),
    [note]
  );
  return (
    <Dialog onOpenChange={onOpenChange} open={open}>
      <DialogContent>
        <form className="flex flex-col gap-4" onSubmit={create}>
          <DialogTitle>New note</DialogTitle>
          <label className={fieldLabel}>
            Note
            <input
              className={field}
              data-1p-ignore
              onChange={typeNote}
              placeholder="Rework the invoices export"
              value={note}
            />
          </label>
          <label className={fieldLabel}>
            Details
            <textarea
              className={`${area} resize-none font-normal`}
              onChange={typeDetails}
              onKeyDown={key}
              placeholder="In Markdown (optional)"
              rows={6}
              value={artifact}
            />
          </label>
          <DialogFooter>
            <DialogClose className={button} type="button">
              Cancel
            </DialogClose>
            <button className={primary} disabled={!note.trim()} type="submit">
              Create
            </button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

// Delete, asked first: a note goes with what's behind it, and Later has no trash.
export function DeleteNote({
  item,
  open,
  onOpenChange,
  onDeleted,
}: {
  item: LaterItem;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onDeleted: () => void;
}) {
  // Gone from the list at once (zero.guess); refused, it comes back and the Rail says why, as this dialog has gone.
  const remove = useCallback(() => {
    zero
      .later("delete", { item: item.id })
      .catch((e) => zero.fail(`Zero couldn't delete it: ${errorText(e)}`));
    onOpenChange(false);
    onDeleted();
  }, [item.id, onOpenChange, onDeleted]);
  return (
    <Dialog onOpenChange={onOpenChange} open={open}>
      <DialogContent className="w-[min(340px,calc(100vw-2rem))]">
        <div className="flex flex-col gap-1.5">
          <DialogTitle className="line-clamp-2 wrap-anywhere">
            Delete “{item.note}”?
          </DialogTitle>
          <DialogDescription>
            It goes at once: Later has no trash.
          </DialogDescription>
        </div>
        <DialogFooter>
          <DialogClose className={button}>Cancel</DialogClose>
          <button className={danger} onClick={remove} type="button">
            Delete
          </button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** What a task started from an item is told: its link and note, and how to read it and mark it done. */
// A task saved whole opens at once, under the id it had (the item's `resume`); refused, back to the item if its page
// still shows, and the Rail says why.
export function resume(
  item: LaterItem,
  navigate: ReturnType<typeof useNavigate>
) {
  const id = item.resume as string;
  zero.resumeLater(item.id, id).catch((e) => {
    zero.fail(`Zero couldn't resume it: ${errorText(e)}`);
    if (taskIn(location.pathname) === id) {
      navigate({ to: "/later/$id", params: { id: item.id }, replace: true });
    }
  });
  navigate(taskTo(id));
}

export const pickUp = (item: LaterItem) =>
  `Pick up ${item.link}: ${item.note}\n\nRead it in full first with \`zero later view ${item.id}\`, and mark it done with \`zero later done ${item.id}\` once it is.`;

/** A Later row: its words (`children`), its ⋯ and its right-click: Resume or Start a task, Keep, Done, Copy link, then
 *  Dismiss, Put back or Delete…. A refusal said in a dialog, as the list has no line for it. `bare`: a loading row's,
 *  without its ⋯. */
export function LaterRowMenu({
  item,
  bare,
  children,
}: {
  item: LaterItem;
  bare?: boolean;
  children: ReactNode;
}) {
  const menu = useLaterMenu(item);
  return (
    <>
      <RowMenu items={menu.items}>
        <li className={views.list.item}>
          {children}
          {bare ? null : (
            <DropdownMenu>
              <DropdownMenuTrigger
                aria-label={`More for ${item.note}`}
                className={views.list.dots}
              >
                <Icon name="dots" />
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                {menu.items}
              </DropdownMenuContent>
            </DropdownMenu>
          )}
        </li>
      </RowMenu>
      {menu.dialogs}
    </>
  );
}

/** The same items as the ⋯ after an item's name on its page: gone from Later, it goes back to the list. */
export function LaterMenu({ item }: { item: LaterItem }) {
  const navigate = useNavigate();
  const menu = useLaterMenu(item, () => navigate({ to: "/later" }));
  return (
    <>
      <BarMenu items={menu.items} />
      {menu.dialogs}
    </>
  );
}

function useLaterMenu(
  item: LaterItem,
  gone?: () => void
): { items: ReactNode; dialogs: ReactNode } {
  const navigate = useNavigate();
  const [deleting, setDeleting] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const act = (what: string, run: () => Promise<unknown>) => () =>
    run().catch((e) => setFailed(`Zero couldn't ${what}: ${errorText(e)}`));
  const edit = (what: string, fields: Record<string, unknown>) =>
    act(what, () => zero.later("edit", { item: item.id, ...fields }));
  // From its page, back to the list at once; refused, it comes back there and the Rail says why (as the page did).
  const remove = (what: string) =>
    gone
      ? () => {
          zero
            .later("delete", { item: item.id })
            .catch((e) => zero.fail(`Zero couldn't ${what}: ${errorText(e)}`));
          return gone();
        }
      : act(what, () => zero.later("delete", { item: item.id }));
  const waiting = !!item.resume && !item.done;
  const startDeleting = useCallback(() => setDeleting(true), []);
  const resumeIt = useCallback(() => resume(item, navigate), [item, navigate]);
  const start = useCallback(() => {
    startFrom(pickUp(item));
    navigate({ to: "/new" });
  }, [item, navigate]);
  const copyLink = useCallback(
    () => copy(`${location.origin}/later/${item.id}`),
    [item.id]
  );
  const deleted = useCallback(() => gone?.(), [gone]);
  const closeFailed = useCallback(() => setFailed(null), []);
  // The last item: a suggestion dismissed, a saved task put back, else a note deleted.
  let lastItem = (
    <DropdownMenuItem onClick={startDeleting}>
      <Icon name="trash" />
      Delete
    </DropdownMenuItem>
  );
  if (item.suggested) {
    lastItem = (
      <DropdownMenuItem onClick={remove("dismiss it")}>
        <Icon name="xmark" />
        Dismiss
      </DropdownMenuItem>
    );
  } else if (waiting) {
    lastItem = (
      <DropdownMenuItem onClick={remove("put it back")}>
        <Icon name="undo" />
        Put back
      </DropdownMenuItem>
    );
  }
  const items = (
    <>
      {waiting ? (
        <DropdownMenuItem onClick={resumeIt}>
          <Icon name="media-play" />
          Resume task
        </DropdownMenuItem>
      ) : (
        <DropdownMenuItem onClick={start}>
          <Icon name="media-play" />
          Start a task from this
        </DropdownMenuItem>
      )}
      {item.suggested ? (
        <DropdownMenuItem onClick={edit("keep it", { keep: true })}>
          <Icon name="bookmark" />
          Keep
        </DropdownMenuItem>
      ) : null}
      {!(waiting || item.suggested) && (
        <DropdownMenuItem onClick={edit("mark it", { done: !item.done })}>
          <Icon name="circle-check" />
          {item.done ? "Not done" : "Done"}
        </DropdownMenuItem>
      )}
      <DropdownMenuItem onClick={copyLink}>
        <Icon name="link" />
        Copy link
      </DropdownMenuItem>
      <ShareItem text={item.note} url={`${location.origin}/later/${item.id}`} />
      <DropdownMenuSeparator />
      {lastItem}
    </>
  );
  const dialogs = (
    <>
      <DeleteNote
        item={item}
        onDeleted={deleted}
        onOpenChange={setDeleting}
        open={deleting}
      />
      <Failed onClose={closeFailed} said={failed} />
    </>
  );
  return { items, dialogs };
}

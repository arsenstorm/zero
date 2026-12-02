import { useNavigate } from "@tanstack/react-router";
import { type ReactElement, useState } from "react";
import { errorText, type LaterItem, zero } from "../lib/zero";
import { startFrom } from "./NewTask";
import { Failed } from "./TaskMenu";
import { RowMenu } from "./ui/context-menu";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle } from "./ui/dialog";
import { DropdownMenuItem, DropdownMenuSeparator } from "./ui/dropdown-menu";
import { area, button, danger, field, primary } from "./ui/look";
import { keys, pressed } from "../lib/keys";

// A note the user writes: what's to be done in a sentence, and what's behind it in Markdown, as the Mac's New note.
export function NewNote({ open, onOpenChange, onSaved }: { open: boolean; onOpenChange: (open: boolean) => void; onSaved: (item: LaterItem) => void }) {
  const [note, setNote] = useState("");
  const [artifact, setArtifact] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  async function create(e: React.FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      const item = (await zero.later("save", { note, artifact, asked: true })) as LaterItem;
      setNote("");
      setArtifact("");
      onOpenChange(false);
      onSaved(item);
    } catch (e) {
      setError(`Zero couldn't save it: ${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setBusy(false);
    }
  }
  return (
    <Dialog open={open} onOpenChange={(open) => !busy && onOpenChange(open)}>
      <DialogContent>
        <form onSubmit={create} className="flex flex-col gap-4">
          <DialogTitle>New note</DialogTitle>
          <label className="flex flex-col gap-1.5 text-sm font-medium">
            Note
            <input data-1p-ignore value={note} onChange={(e) => setNote(e.target.value)} placeholder="Rework the invoices export" className={field} />
          </label>
          <label className="flex flex-col gap-1.5 text-sm font-medium">
            Details
            <textarea
              value={artifact}
              onChange={(e) => setArtifact(e.target.value)}
              onKeyDown={(e) => pressed(e, keys.saveLater.chord) && note.trim() && !busy && e.currentTarget.form?.requestSubmit()}
              placeholder="In Markdown (optional)"
              rows={6}
              className={`${area} resize-none font-normal`}
            />
          </label>
          {error && (
            <p role="alert" className="text-sm text-red">
              {error}
            </p>
          )}
          <div className="flex justify-end gap-2">
            <DialogClose type="button" disabled={busy} className={button}>
              Cancel
            </DialogClose>
            <button type="submit" disabled={busy || !note.trim()} className={primary}>
              Create
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

// Delete, asked first: a note goes with what's behind it, and Later has no trash.
export function DeleteNote({ item, open, onOpenChange, onDeleted }: { item: LaterItem; open: boolean; onOpenChange: (open: boolean) => void; onDeleted: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  async function remove() {
    setBusy(true);
    setError(null);
    try {
      await zero.later("delete", { item: item.id });
      onOpenChange(false);
      onDeleted();
    } catch (e) {
      setError(`Zero couldn't delete it: ${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setBusy(false);
    }
  }
  return (
    <Dialog open={open} onOpenChange={(open) => !busy && onOpenChange(open)}>
      <DialogContent className="w-[min(340px,calc(100vw-2rem))]">
        <div className="flex flex-col gap-1.5">
          <DialogTitle className="line-clamp-2">Delete “{item.note}”?</DialogTitle>
          <DialogDescription>It goes at once: Later has no trash.</DialogDescription>
        </div>
        {error && (
          <p role="alert" className="text-sm text-red">
            {error}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <DialogClose disabled={busy} className={button}>
            Cancel
          </DialogClose>
          <button type="button" disabled={busy} onClick={remove} className={danger}>
            Delete
          </button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

/** What a task started from an item is told: its link and note, and how to read it and mark it done. */
export const pickUp = (item: LaterItem) =>
  `Pick up ${item.link}: ${item.note}\n\nRead it in full first with \`zero later view ${item.id}\`, and mark it done with \`zero later done ${item.id}\` once it is.`;

/** A Later row's right-click: its page's buttons (Resume or Start a task, Keep, Done), Copy link, then Dismiss, Put
 *  back or Delete…. A refusal said in a dialog, as the list has no line for it. */
export function LaterRowMenu({ item, children }: { item: LaterItem; children: ReactElement }) {
  const navigate = useNavigate();
  const [deleting, setDeleting] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const act = (what: string, run: () => Promise<unknown>) => () => run().catch((e) => setFailed(`Zero couldn't ${what}: ${errorText(e)}`));
  const edit = (what: string, fields: Record<string, unknown>) => act(what, () => zero.later("edit", { item: item.id, ...fields }));
  const remove = (what: string) => act(what, () => zero.later("delete", { item: item.id }));
  const waiting = !!item.resume && !item.done;
  const items = (
    <>
      {waiting ? (
        <DropdownMenuItem onClick={act("resume it", async () => navigate({ to: "/t/$id", params: { id: await zero.resumeLater(item.id) } }))}>Resume task</DropdownMenuItem>
      ) : (
        <DropdownMenuItem onClick={() => (startFrom(pickUp(item)), navigate({ to: "/new" }))}>Start a task from this</DropdownMenuItem>
      )}
      {item.suggested && <DropdownMenuItem onClick={edit("keep it", { keep: true })}>Keep</DropdownMenuItem>}
      {!waiting && !item.suggested && <DropdownMenuItem onClick={edit("mark it", { done: !item.done })}>{item.done ? "Not done" : "Done"}</DropdownMenuItem>}
      <DropdownMenuItem onClick={() => navigator.clipboard?.writeText(`${location.origin}/later/${item.id}`).catch(() => {})}>Copy link</DropdownMenuItem>
      <DropdownMenuSeparator />
      {item.suggested ? (
        <DropdownMenuItem onClick={remove("dismiss it")}>Dismiss</DropdownMenuItem>
      ) : waiting ? (
        <DropdownMenuItem onClick={remove("put it back")}>Put back</DropdownMenuItem>
      ) : (
        <DropdownMenuItem onClick={() => setDeleting(true)}>Delete…</DropdownMenuItem>
      )}
    </>
  );
  return (
    <>
      <RowMenu items={items}>{children}</RowMenu>
      <DeleteNote item={item} open={deleting} onOpenChange={setDeleting} onDeleted={() => {}} />
      <Failed said={failed} onClose={() => setFailed(null)} />
    </>
  );
}

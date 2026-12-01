import { useState } from "react";
import { type LaterItem, zero } from "../lib/zero";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle } from "./ui/dialog";

const button = "h-9 rounded-lg px-3.5 text-sm font-medium transition-colors duration-150 hover:bg-hover md:h-8";
const solid = "h-9 rounded-lg px-3.5 text-sm font-medium transition-[scale] duration-150 active:scale-[0.96] disabled:opacity-60 md:h-8";
export const primary = `${solid} bg-knob text-on-knob`;
const field = "w-full rounded-xl border border-stroke bg-composer px-3.5 py-2 text-base outline-none placeholder:text-faint focus-visible:border-muted md:text-sm";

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
            <input value={note} onChange={(e) => setNote(e.target.value)} placeholder="Rework the invoices export" className={`${field} h-11 md:h-9`} />
          </label>
          <label className="flex flex-col gap-1.5 text-sm font-medium">
            Details
            <textarea
              value={artifact}
              onChange={(e) => setArtifact(e.target.value)}
              onKeyDown={(e) => (e.metaKey || e.ctrlKey) && e.key === "Enter" && note.trim() && !busy && e.currentTarget.form?.requestSubmit()}
              placeholder="In Markdown (optional)"
              rows={6}
              className={`${field} resize-none font-normal`}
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
          <button type="button" disabled={busy} onClick={remove} className={`${solid} bg-red text-white`}>
            Delete
          </button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

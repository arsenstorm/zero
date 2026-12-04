import { type FormEvent, type RefObject, useState } from "react";
import { Dialog, DialogClose, DialogContent, DialogTitle } from "./ui/dialog";
import { button, field, primary } from "./ui/look";

// A name asked for in a dialog (a pad's, a folder's, a task's): its refusal said in it.
export function NameDialog({
  title,
  label,
  value,
  placeholder = "Name",
  finalFocus,
  onClose,
  save,
}: {
  title: string;
  label: string;
  value: string;
  placeholder?: string;
  finalFocus?: RefObject<HTMLElement | null>;
  onClose: () => void;
  save: (name: string) => Promise<unknown>;
}) {
  const [name, setName] = useState(value);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  async function submit(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    try {
      await save(name.trim());
      onClose();
    } catch (err) {
      setError((err as Error).message);
      setBusy(false);
    }
  }
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent
        finalFocus={finalFocus}
        className="w-[min(440px,calc(100vw-2rem))]"
      >
        <form onSubmit={submit} className="flex flex-col gap-4">
          <DialogTitle className="line-clamp-2 wrap-anywhere">
            {title}
          </DialogTitle>
          <input
            data-1p-ignore
            aria-label="Name"
            placeholder={placeholder}
            value={name}
            onChange={(e) => setName(e.target.value)}
            onFocus={(e) => e.target.select()}
            autoFocus
            autoComplete="off"
            className={field}
          />
          {error && (
            <p role="alert" className="text-sm text-red">
              {error}
            </p>
          )}
          <div className="flex justify-end gap-2">
            <DialogClose type="button" className={button}>
              Cancel
            </DialogClose>
            <button
              type="submit"
              disabled={busy || !name.trim() || name.trim() === value}
              className={primary}
            >
              {label}
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

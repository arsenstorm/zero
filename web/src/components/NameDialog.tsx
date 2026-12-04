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
    <Dialog onOpenChange={(open) => !open && onClose()} open>
      <DialogContent
        className="w-[min(440px,calc(100vw-2rem))]"
        finalFocus={finalFocus}
      >
        <form className="flex flex-col gap-4" onSubmit={submit}>
          <DialogTitle className="line-clamp-2 wrap-anywhere">
            {title}
          </DialogTitle>
          <input
            aria-label="Name"
            autoComplete="off"
            autoFocus
            className={field}
            data-1p-ignore
            onChange={(e) => setName(e.target.value)}
            onFocus={(e) => e.target.select()}
            placeholder={placeholder}
            value={name}
          />
          {error ? (
            <p className="text-red text-sm" role="alert">
              {error}
            </p>
          ) : null}
          <div className="flex justify-end gap-2">
            <DialogClose className={button} type="button">
              Cancel
            </DialogClose>
            <button
              className={primary}
              disabled={busy || !name.trim() || name.trim() === value}
              type="submit"
            >
              {label}
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

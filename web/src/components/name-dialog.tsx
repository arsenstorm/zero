import {
  type ChangeEvent,
  type FocusEvent,
  type FormEvent,
  type RefObject,
  useCallback,
  useState,
} from "react";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogTitle,
} from "./ui/dialog";
import { button, field, primary } from "./ui/look";

function selectAll(e: FocusEvent<HTMLInputElement>) {
  e.target.select();
}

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
  save: (name: string) => unknown;
}) {
  const [name, setName] = useState(value);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const submit = useCallback(
    async (e: FormEvent) => {
      e.preventDefault();
      setBusy(true);
      try {
        await save(name.trim());
        onClose();
      } catch (err) {
        setError((err as Error).message);
        setBusy(false);
      }
    },
    [name, save, onClose]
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
      <DialogContent
        className="w-[min(440px,calc(100vw-2rem))]"
        close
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
            onChange={type}
            onFocus={selectAll}
            placeholder={placeholder}
            value={name}
          />
          {error ? (
            <p className="text-red text-sm" role="alert">
              {error}
            </p>
          ) : null}
          <DialogFooter>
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
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

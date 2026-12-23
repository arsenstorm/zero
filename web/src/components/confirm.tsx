import { useCallback, useRef, useState } from "react";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogTitle,
} from "./ui/dialog";
import { button, danger } from "./ui/look";

// Asked first, a destructive step; its error said in the dialog.
export function Confirm({
  title,
  detail,
  action,
  run,
  onClose,
}: {
  title: string;
  detail: string;
  action: string;
  run: () => unknown;
  onClose: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Opened on Cancel, by name and not by its place in the dialog: Return never does the destructive step unread.
  const cancel = useRef<HTMLButtonElement | null>(null);
  const go = useCallback(async () => {
    setBusy(true);
    try {
      await run();
      onClose();
    } catch (e) {
      setError(`Zero couldn't: ${e instanceof Error ? e.message : String(e)}`);
      setBusy(false);
    }
  }, [run, onClose]);
  const openChange = useCallback(
    (open: boolean) => !(open || busy) && onClose(),
    [busy, onClose]
  );
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent
        className="w-[min(360px,calc(100vw-2rem))]"
        close
        initialFocus={cancel}
      >
        <div className="flex flex-col gap-1.5">
          <DialogTitle className="line-clamp-2 wrap-anywhere">
            {title}
          </DialogTitle>
          <DialogDescription>{detail}</DialogDescription>
        </div>
        {error ? (
          <p className="text-red text-sm" role="alert">
            {error}
          </p>
        ) : null}
        <DialogFooter>
          <DialogClose className={button} disabled={busy} ref={cancel}>
            Cancel
          </DialogClose>
          <button className={danger} disabled={busy} onClick={go} type="button">
            {action}
          </button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

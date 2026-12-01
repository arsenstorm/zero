import { useNavigate } from "@tanstack/react-router";
import { Archive, Ellipsis } from "lucide-react";
import { useRef, useState } from "react";
import { zero } from "../lib/zero";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle } from "./ui/dialog";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "./ui/dropdown-menu";

// A task's menu in its title bar, as its row's menu on the Mac: Archive…, asked first, its workers going with it.
export function TaskMenu({ id, name, workers }: { id: string; name: string; workers: number }) {
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const navigate = useNavigate();
  const more = useRef<HTMLButtonElement>(null);
  async function archive() {
    setBusy(true);
    setError(null);
    try {
      await zero.archive(id);
      setAsking(false);
      navigate({ to: "/" });
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger
          ref={more}
          aria-label="More"
          className="relative flex size-11 shrink-0 items-center justify-center rounded-lg text-muted transition-colors duration-150 hover:bg-hover hover:text-ink md:size-7 md:before:absolute md:before:-inset-1.5"
        >
          <Ellipsis aria-hidden className="size-[18px] md:size-4" />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          <DropdownMenuItem onClick={() => setAsking(true)}>
            <Archive aria-hidden />
            Archive…
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      <Dialog open={asking} onOpenChange={(open) => !busy && setAsking(open)}>
        {/* Closed, the focus goes back to More: the menu item that opened it is gone. */}
        <DialogContent finalFocus={more} className="w-[min(340px,calc(100vw-2rem))]">
          <div className="flex flex-col gap-1.5">
            <DialogTitle className="line-clamp-2">Archive “{name}”?</DialogTitle>
            <DialogDescription>
              {workers === 0 ? "" : workers === 1 ? "Its worker goes with it. " : `Its ${workers} workers go with it. `}
              Bring {workers ? "them" : "it"} back from Archived tasks.
            </DialogDescription>
          </div>
          {error && (
            <p role="alert" className="text-sm text-red">
              Zero couldn't archive it: {error}
            </p>
          )}
          <div className="flex justify-end gap-2">
            <DialogClose disabled={busy} className="h-9 rounded-lg px-3.5 text-sm font-medium transition-colors duration-150 hover:bg-hover md:h-8">
              Cancel
            </DialogClose>
            <button
              type="button"
              disabled={busy}
              onClick={archive}
              className="h-9 rounded-lg bg-knob px-3.5 text-sm font-medium text-on-knob transition-[scale] duration-150 active:scale-[0.96] disabled:opacity-60 md:h-8"
            >
              Archive
            </button>
          </div>
        </DialogContent>
      </Dialog>
    </>
  );
}

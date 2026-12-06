import { Dialog as DialogPrimitive } from "@base-ui/react/dialog";
import { cn } from "cn";
import { type RefObject, useEffect, useRef, useState } from "react";
import { haptic, inApp } from "../../lib/app-shell";

const Dialog = DialogPrimitive.Root;
const DialogTrigger = DialogPrimitive.Trigger;
const DialogClose = DialogPrimitive.Close;

// A sheet over a dimmed page, as the Mac's: the page's own surface, the menus' shadow, 16 px corners. In the iPhone app
// on a phone, iOS's sheet: up from the foot with its grabber, and dragged down, it closes.
function DialogContent({
  className,
  children,
  ...props
}: DialogPrimitive.Popup.Props) {
  // The popup comes and goes with the dialog: the drag is set on each one.
  const [sheet, setSheet] = useState<HTMLDivElement | null>(null);
  const close = useRef<HTMLButtonElement>(null);
  useSheetDrag(sheet, close);
  return (
    <DialogPrimitive.Portal>
      <DialogPrimitive.Backdrop className="bg-scrim app:transition-opacity app:duration-[350ms] app:data-ending-style:opacity-0 app:data-starting-style:opacity-0 fixed inset-0 z-50 motion-reduce:transition-none" />
      <DialogPrimitive.Popup
        className={cn(
          "border-menu-stroke bg-page text-ink shadow-float fixed top-1/2 left-1/2 z-50 flex max-h-[85dvh] w-[min(28rem,calc(100vw-2rem))] -translate-1/2 flex-col gap-4 overflow-y-auto overscroll-contain rounded-2xl border p-5 outline-none",
          className,
          "app:top-auto app:bottom-0 app:left-0 app:max-h-[92dvh] app:w-full app:translate-x-0 app:translate-y-0 app:rounded-b-none app:border-x-0 app:border-b-0 app:pt-2 app:pb-[calc(1.25rem+env(safe-area-inset-bottom))] app:transition-[translate] app:duration-[350ms] app:ease-[cubic-bezier(0.32,0.72,0,1)] app:data-ending-style:translate-y-full app:data-ending-style:duration-[250ms] app:data-starting-style:translate-y-full motion-reduce:transition-none"
        )}
        ref={setSheet}
        {...props}
      >
        {inApp ? (
          <DialogPrimitive.Close
            aria-label="Close"
            className="app:flex mx-auto hidden h-4 w-16 shrink-0 items-center justify-center"
            ref={close}
          >
            <span className="bg-faint/50 h-[5px] w-9 rounded-full" />
          </DialogPrimitive.Close>
        ) : null}
        {children}
      </DialogPrimitive.Popup>
    </DialogPrimitive.Portal>
  );
}

// A finger dragging the sheet down from its top (its words scrolled to their start) moves it with the finger; let go
// past a third of its height or with a flick, it closes (the grabber's own close, so the dialog's state is the one
// that closes it), else it springs back. Touch events, so the drag can stop the page's scroll.
function useSheetDrag(
  el: HTMLDivElement | null,
  close: RefObject<HTMLButtonElement | null>
) {
  useEffect(() => {
    if (!(inApp && el)) {
      return;
    }
    let start: { y: number; x: number; t: number } | null = null;
    let last = { y: 0, t: 0 };
    let speed = 0;
    let drag = false;
    const scrolledIn = (target: EventTarget | null) => {
      for (let n = target as HTMLElement | null; n && n !== el; ) {
        if (n.scrollTop > 0) {
          return true;
        }
        n = n.parentElement;
      }
      return el.scrollTop > 0;
    };
    const down = (e: TouchEvent) => {
      const [touch] = e.touches;
      start =
        e.touches.length === 1 && touch && !scrolledIn(e.target)
          ? { y: touch.clientY, x: touch.clientX, t: e.timeStamp }
          : null;
      drag = false;
      speed = 0;
    };
    const move = (e: TouchEvent) => {
      const [touch] = e.touches;
      if (!(start && touch)) {
        return;
      }
      const dy = touch.clientY - start.y;
      if (!drag) {
        if (Math.abs(touch.clientX - start.x) > Math.abs(dy) || dy < 0) {
          start = null;
          return;
        }
        if (dy < 8) {
          return;
        }
        drag = true;
        el.style.transition = "none";
      }
      e.preventDefault();
      speed = (touch.clientY - last.y) / Math.max(1, e.timeStamp - last.t);
      last = { y: touch.clientY, t: e.timeStamp };
      el.style.translate = `0 ${Math.max(0, dy)}px`;
    };
    const up = () => {
      if (!(drag && start)) {
        start = null;
        return;
      }
      const dy = last.y - start.y;
      start = null;
      drag = false;
      const shut = dy > el.offsetHeight * 0.3 || speed > 0.5;
      // On from where the finger left it: down and out (the dialog waits for it before it goes), or back up.
      el.style.transition = `translate ${shut ? 250 : 300}ms cubic-bezier(0.32, 0.72, 0, 1)`;
      el.style.translate = shut ? "0 100%" : "0 0";
      if (shut) {
        haptic("light");
        close.current?.click();
      } else {
        el.addEventListener(
          "transitionend",
          () => {
            el.style.transition = "";
            el.style.translate = "";
          },
          { once: true }
        );
      }
    };
    el.addEventListener("touchstart", down, { passive: true });
    el.addEventListener("touchmove", move, { passive: false });
    el.addEventListener("touchend", up);
    el.addEventListener("touchcancel", up);
    return () => {
      el.removeEventListener("touchstart", down);
      el.removeEventListener("touchmove", move);
      el.removeEventListener("touchend", up);
      el.removeEventListener("touchcancel", up);
    };
  }, [el, close]);
}

function DialogTitle({ className, ...props }: DialogPrimitive.Title.Props) {
  return (
    <DialogPrimitive.Title
      className={cn("text-[15px] font-semibold text-balance", className)}
      {...props}
    />
  );
}

function DialogDescription({
  className,
  ...props
}: DialogPrimitive.Description.Props) {
  return (
    <DialogPrimitive.Description
      className={cn("text-muted text-sm text-pretty", className)}
      {...props}
    />
  );
}

export {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
  DialogTrigger,
};

import { Dialog as DialogPrimitive } from "@base-ui/react/dialog";
import { cn } from "cn";
import { type RefObject, useEffect, useRef, useState } from "react";
import { inApp } from "../../lib/app-shell";
import { Icon } from "./icon";
import { hint } from "./look";

const Dialog = DialogPrimitive.Root;
const DialogClose = DialogPrimitive.Close;

// A card over a dimmed page, the redesign's dialog: the elevated fill, 16 px corners, 24 px in, a soft shadow (a 1 px
// ring in dark). `close`: a × at its top right, over the title's end. In the iPhone app on a phone, iOS's sheet: up from
// the foot with its grabber, and dragged down, it closes.
function DialogContent({
  className,
  children,
  close: closer = false,
  ...props
}: DialogPrimitive.Popup.Props & { close?: boolean }) {
  // The popup comes and goes with the dialog: the drag is set on each one.
  const [sheet, setSheet] = useState<HTMLDivElement | null>(null);
  const close = useRef<HTMLButtonElement>(null);
  useSheetDrag(sheet, close);
  return (
    <DialogPrimitive.Portal>
      <DialogPrimitive.Backdrop className="bg-scrim app:transition-opacity app:duration-[350ms] app:data-ending-style:opacity-0 app:data-starting-style:opacity-0 fixed inset-0 z-50 motion-reduce:transition-none" />
      <DialogPrimitive.Popup
        className={cn(
          "bg-elevated text-ink dark:ring-border-subtle fixed top-1/2 left-1/2 z-50 flex max-h-[85dvh] w-[min(400px,calc(100vw-2rem))] -translate-1/2 flex-col gap-4 overflow-y-auto overscroll-contain rounded-2xl p-6 shadow-[0_0_0_0.5px_rgb(0_0_0/0.1),0_4px_8px_-2px_rgb(0_0_0/0.1),0_16px_32px_-8px_rgb(0_0_0/0.12)] outline-none dark:shadow-none dark:ring-1 dark:ring-inset",
          className,
          "app:top-auto app:bottom-0 app:left-0 app:max-h-[92dvh] app:w-full app:translate-x-0 app:translate-y-0 app:rounded-b-none app:border-x-0 app:border-b-0 app:pt-2 app:pb-[calc(1.25rem+env(safe-area-inset-bottom))] app:transition-[translate] app:duration-[350ms] app:ease-[cubic-bezier(0.32,0.72,0,1)] app:data-ending-style:translate-y-full app:data-ending-style:duration-[250ms] app:data-starting-style:translate-y-full motion-reduce:transition-none"
        )}
        data-close={closer || undefined}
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
        {closer ? (
          <DialogPrimitive.Close
            aria-label="Close"
            className="text-faint hover:bg-hover hover:text-ink app:hidden absolute top-[22px] right-[18px] flex size-7 items-center justify-center rounded-full transition-colors duration-150"
          >
            <Icon className="size-[18px]" name="xmark" />
          </DialogPrimitive.Close>
        ) : null}
        {children}
      </DialogPrimitive.Popup>
    </DialogPrimitive.Portal>
  );
}

// In the app, the sheet's drag (lib/app-only.ts): loaded with the app's own code, never in a browser.
function useSheetDrag(
  el: HTMLDivElement | null,
  close: RefObject<HTMLButtonElement | null>
) {
  useEffect(() => {
    if (!(inApp && el)) {
      return;
    }
    let off: (() => void) | undefined;
    let gone = false;
    import("../../lib/app-only").then((app) => {
      if (!gone) {
        off = app.sheetDrag(el, close);
      }
    });
    return () => {
      gone = true;
      off?.();
    };
  }, [el, close]);
}

function DialogTitle({ className, ...props }: DialogPrimitive.Title.Props) {
  return (
    <DialogPrimitive.Title
      className={cn(
        "text-base leading-6 font-semibold text-balance [[data-close]_&]:pr-8",
        className
      )}
      {...props}
    />
  );
}

function DialogDescription({
  className,
  ...props
}: DialogPrimitive.Description.Props) {
  return (
    <DialogPrimitive.Description className={cn(hint, className)} {...props} />
  );
}

export { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle };

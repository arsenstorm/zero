import { cn } from "cn";
import { type ComponentProps, useSyncExternalStore } from "react";
import { must } from "../../lib/must";

// The dialogs (dialog-parts.tsx, with Base UI's) are out of the first load: none is open on a first paint. Read once
// the page is idle after its first paint, long before a click opens one; a dialog opened sooner draws as they come.
type Parts = typeof import("./dialog-parts");
let parts: Parts | null = null;
let loading: Promise<void> | null = null;
const told = new Set<() => void>();
const load = () => {
  if (!loading) {
    loading = import("./dialog-parts").then((m) => {
      parts = m;
      for (const tell of told) {
        tell();
      }
    });
  }
};
if (typeof window !== "undefined") {
  (window.requestIdleCallback ?? ((run: () => void) => setTimeout(run, 1)))(
    load
  );
}
const subscribe = (tell: () => void) => {
  told.add(tell);
  return () => told.delete(tell);
};
const loaded = () => parts !== null;
const notYet = () => false;

function Dialog(props: ComponentProps<Parts["Dialog"]>) {
  const ready = useSyncExternalStore(subscribe, loaded, notYet);
  if (!(ready && parts)) {
    if (props.open) {
      load();
    }
    return null;
  }
  return <parts.Dialog {...props} />;
}

// The rest are drawn only inside an open Dialog, so after the parts are in.
const part = () => must(parts, "The dialog's parts");
const DialogClose = (props: ComponentProps<Parts["DialogClose"]>) => {
  const { DialogClose: Close } = part();
  return <Close {...props} />;
};
const DialogContent = (props: ComponentProps<Parts["DialogContent"]>) => {
  const { DialogContent: Content } = part();
  return <Content {...props} />;
};
const DialogDescription = (
  props: ComponentProps<Parts["DialogDescription"]>
) => {
  const { DialogDescription: Description } = part();
  return <Description {...props} />;
};
const DialogTitle = (props: ComponentProps<Parts["DialogTitle"]>) => {
  const { DialogTitle: Title } = part();
  return <Title {...props} />;
};

// A dialog's buttons at its foot, 8 px under its words, at the end: Cancel, then its one main action.
const DialogFooter = ({ className, ...props }: ComponentProps<"div">) => (
  <div className={cn("flex justify-end gap-2 pt-2", className)} {...props} />
);

export {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogTitle,
};

import { Tooltip as TooltipPrimitive } from "@base-ui/react/tooltip";
import { cn } from "cn";

// Zero's one tooltip, as the Mac's Tip (ZeroApp/Tip.swift): light words on a dark pill in either theme, the control's
// shortcut on a key of its own. Here, and for a control's title= (lib/tips.ts).
export const tipLook =
  "flex max-w-80 items-center gap-2 rounded-[9px] border border-white/8 bg-[rgb(43_43_43)] px-2.5 py-1.5 text-center text-[12.5px] leading-4 text-balance text-white shadow-float has-[kbd]:py-1 has-[kbd]:pr-1";
export const tipKey =
  "rounded-[5px] bg-white/14 px-[5px] font-sans text-[11.5px] leading-[18px] font-medium text-white/75";

// One delay for the app, the Mac's; once a tooltip has shown, its neighbours open at once (Base UI's provider keeps that).
function TooltipProvider({
  delay = 600,
  ...props
}: TooltipPrimitive.Provider.Props) {
  return <TooltipPrimitive.Provider delay={delay} {...props} />;
}

const Tooltip = TooltipPrimitive.Root;
const TooltipTrigger = TooltipPrimitive.Trigger;

function TooltipContent({
  className,
  side = "top",
  sideOffset = 6,
  shortcut,
  children,
  ...props
}: TooltipPrimitive.Popup.Props &
  Pick<TooltipPrimitive.Positioner.Props, "side" | "sideOffset"> & {
    shortcut?: string;
  }) {
  return (
    <TooltipPrimitive.Portal>
      <TooltipPrimitive.Positioner
        className="z-50"
        side={side}
        sideOffset={sideOffset}
      >
        <TooltipPrimitive.Popup className={cn(tipLook, className)} {...props}>
          {children}
          {shortcut ? <kbd className={tipKey}>{shortcut}</kbd> : null}
        </TooltipPrimitive.Popup>
      </TooltipPrimitive.Positioner>
    </TooltipPrimitive.Portal>
  );
}

export { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger };

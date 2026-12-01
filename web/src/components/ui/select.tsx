import { Select as SelectPrimitive } from "@base-ui/react/select";
import { cn } from "cn";
import { Check, ChevronDown } from "lucide-react";
import type React from "react";
import { card, line, row } from "./look";

const Select = SelectPrimitive.Root;

// A quiet pill in a toolbar (the composer's row): the chosen value and a chevron.
function SelectTrigger({ className, children, ...props }: SelectPrimitive.Trigger.Props) {
  return (
    <SelectPrimitive.Trigger
      className={cn(
        "flex h-11 min-w-0 items-center gap-1 rounded-full px-3 text-sm text-muted transition-colors duration-150 select-none hover:bg-hover hover:text-ink data-popup-open:bg-hover data-popup-open:text-ink md:h-9",
        className,
      )}
      {...props}
    >
      {children}
      <ChevronDown aria-hidden className="size-3.5 shrink-0" />
    </SelectPrimitive.Trigger>
  );
}

function SelectValue({ className, ...props }: SelectPrimitive.Value.Props) {
  return <SelectPrimitive.Value className={cn("truncate", className)} {...props} />;
}

// Under its trigger, as the Mac's menus open, not over it as macOS's own pop-up buttons do.
function SelectContent({ className, children, ...props }: SelectPrimitive.Popup.Props) {
  return (
    <SelectPrimitive.Portal>
      <SelectPrimitive.Positioner side="bottom" align="start" sideOffset={6} alignItemWithTrigger={false} className="z-50">
        <SelectPrimitive.Popup className={cn(card, className)} {...props}>
          <SelectPrimitive.List>{children}</SelectPrimitive.List>
        </SelectPrimitive.Popup>
      </SelectPrimitive.Positioner>
    </SelectPrimitive.Portal>
  );
}

function SelectItem({ className, children, ...props }: SelectPrimitive.Item.Props) {
  return (
    <SelectPrimitive.Item className={cn(row, "pr-2", className)} {...props}>
      <SelectPrimitive.ItemText className="flex-1">{children}</SelectPrimitive.ItemText>
      <SelectPrimitive.ItemIndicator className="ml-6">
        <Check aria-hidden />
      </SelectPrimitive.ItemIndicator>
    </SelectPrimitive.Item>
  );
}

// A section of the list under its title, as the Mac's selector has them ("Claude Code", "Codex").
function SelectGroup({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <SelectPrimitive.Group className="[&+&]:mt-1.5">
      <SelectPrimitive.GroupLabel className="flex h-7 items-center px-2 text-[11.5px] font-medium text-muted select-none">{label}</SelectPrimitive.GroupLabel>
      {children}
    </SelectPrimitive.Group>
  );
}

function SelectSeparator({ className, ...props }: SelectPrimitive.Separator.Props) {
  return <SelectPrimitive.Separator className={cn(line, className)} {...props} />;
}

// What the user picked, alone: Base UI also reports a change with no reason (its hidden input's, as a controlled value
// moves under it), which for a task's model sent the model it had a moment before.
const picked =
  (pick: (value: string) => void) =>
  (value: string | null, details: { reason: string }) => {
    if (value !== null && details.reason !== "none") pick(value);
  };

export { picked, Select, SelectContent, SelectGroup, SelectItem, SelectSeparator, SelectTrigger, SelectValue };

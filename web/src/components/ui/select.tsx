import { Select as SelectPrimitive } from "@base-ui/react/select";
import { cn } from "cn";
import type React from "react";
import { Icon } from "./icon";
import { card, line, pill, row } from "./look";

const Select = SelectPrimitive.Root;

// A quiet pill in a toolbar (the composer's row): the chosen value and a chevron.
function SelectTrigger({
  className,
  children,
  ...props
}: SelectPrimitive.Trigger.Props) {
  return (
    <SelectPrimitive.Trigger className={cn(pill, className)} {...props}>
      {children}
      {/* None in the composer's row on a phone, as the iPhone's chips: the row fits. */}
      <Icon
        className="size-3.5 max-md:in-data-picks:hidden"
        name="chevron-down"
      />
    </SelectPrimitive.Trigger>
  );
}

function SelectValue({ className, ...props }: SelectPrimitive.Value.Props) {
  return (
    <SelectPrimitive.Value className={cn("truncate", className)} {...props} />
  );
}

// Under its trigger, as the Mac's menus open, not over it as macOS's own pop-up buttons do.
function SelectContent({
  className,
  children,
  ...props
}: SelectPrimitive.Popup.Props) {
  return (
    <SelectPrimitive.Portal>
      <SelectPrimitive.Positioner
        align="start"
        alignItemWithTrigger={false}
        className="z-50"
        side="bottom"
        sideOffset={6}
      >
        <SelectPrimitive.Popup className={cn(card, className)} {...props}>
          <SelectPrimitive.List>{children}</SelectPrimitive.List>
        </SelectPrimitive.Popup>
      </SelectPrimitive.Positioner>
    </SelectPrimitive.Portal>
  );
}

function SelectItem({
  className,
  children,
  ...props
}: SelectPrimitive.Item.Props) {
  return (
    <SelectPrimitive.Item className={cn(row, "pr-2", className)} {...props}>
      <SelectPrimitive.ItemText className="flex-1">
        {children}
      </SelectPrimitive.ItemText>
      <SelectPrimitive.ItemIndicator className="ml-6">
        <Icon className="text-menu-icon size-4" name="check" />
      </SelectPrimitive.ItemIndicator>
    </SelectPrimitive.Item>
  );
}

// A section of the list under its title, as the Mac's selector has them ("Claude Code", "Codex").
function SelectGroup({
  label,
  children,
}: {
  label: string;
  children: React.ReactNode;
}) {
  return (
    <SelectPrimitive.Group className="[&+&]:mt-1.5">
      <SelectPrimitive.GroupLabel className="text-muted flex h-7 items-center px-2 text-[12px] font-medium select-none">
        {label}
      </SelectPrimitive.GroupLabel>
      {children}
    </SelectPrimitive.Group>
  );
}

function SelectSeparator({
  className,
  ...props
}: SelectPrimitive.Separator.Props) {
  return (
    <SelectPrimitive.Separator className={cn(line, className)} {...props} />
  );
}

// What the user picked, alone: Base UI also reports a change with no reason (its hidden input's, as a controlled value
// moves under it), which for a task's model sent the model it had a moment before.
const picked =
  (pick: (value: string) => void) =>
  (value: string | null, details: { reason: string }) => {
    if (value !== null && details.reason !== "none") {
      pick(value);
    }
  };

export {
  picked,
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectSeparator,
  SelectTrigger,
  SelectValue,
};

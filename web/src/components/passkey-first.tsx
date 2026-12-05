import { cn } from "cn";
import type { ReactNode } from "react";
import { Icon } from "./ui/icon";
import { button, primary } from "./ui/look";

// The passkey first wherever this browser signs in or joins (the user, 2026-12-05: "way too complicated"): one big
// button, the other ways behind one quiet "Can't use a passkey?" line.

export function PasskeyButton({
  busy,
  children,
  disabled,
  onClick,
  title,
}: {
  busy?: string | false;
  children: ReactNode;
  disabled?: boolean;
  onClick: () => void;
  title?: string;
}) {
  return (
    <button
      className={cn(
        primary,
        "flex h-11 w-full items-center justify-center gap-2 text-[15px] md:h-10"
      )}
      disabled={!!busy || disabled}
      onClick={onClick}
      title={title}
      type="button"
    >
      <Icon className="size-4" name="key" />
      {busy || children}
    </button>
  );
}

/** The second action beside it (Make an account), as wide, outlined. Made on call: ui/look's values may not be set yet
 *  while a file in an import cycle loads (join.tsx). */
export const secondWide = () =>
  cn(
    button,
    "border-stroke flex h-11 w-full items-center justify-center border text-[15px] md:h-10"
  );

/** The other ways in, one quiet line: opens them where they are. */
export function CantUsePasskey({
  onClick,
  disabled,
}: {
  onClick: () => void;
  disabled?: boolean;
}) {
  return (
    <button
      className="text-muted hover:text-ink h-11 self-start text-sm transition-colors duration-150 disabled:opacity-40 md:h-7 md:text-[13px]"
      disabled={disabled}
      onClick={onClick}
      type="button"
    >
      Can't use a passkey?
    </button>
  );
}

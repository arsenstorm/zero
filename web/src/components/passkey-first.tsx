import { cn } from "cn";
import type { ReactNode } from "react";
import { Logo } from "./logo";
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
      className={cn(primary, "h-11 w-full gap-2 text-[15px] md:h-9 md:text-sm")}
      disabled={!!busy || disabled}
      onClick={onClick}
      title={title}
      type="button"
    >
      <Icon className="size-[18px]" name="key" />
      {busy || children}
    </button>
  );
}

// The console's screens (pairing, join, the account page signed out): a title beside Zero's mark, 24/29 regular, the
// lead under it 16/24 on a phone, 15/20 on a desk, and a part's heading (Other ways in, Pair by a link) 16/24 500.
export const screenTitle = "text-2xl leading-[29px] font-normal text-balance";
export const screenLead =
  "text-muted text-base leading-6 text-pretty md:text-[15px] md:leading-5";
export const screenHeading = "text-base leading-6 font-medium";

// Their h1: the mark, 24 px on a phone and 28 on a desk, beside the title.
export function ScreenTitle({ children }: { children: ReactNode }) {
  return (
    <h1 className="flex items-center gap-2.5 md:gap-3">
      <Logo className="size-6 shrink-0 md:size-7" />
      <span className={screenTitle}>{children}</span>
    </h1>
  );
}

/** The second action beside it (Make an account), as wide, outlined. Made on call: ui/look's values may not be set yet
 *  while a file in an import cycle loads (join.tsx). */
export const secondWide = () =>
  cn(
    button,
    "border-border-strong h-11 w-full bg-transparent text-[15px] font-medium md:h-9 md:text-sm"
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
      className="text-muted hover:text-ink min-h-11 self-start text-sm transition-colors duration-150 disabled:opacity-40 md:min-h-7"
      disabled={disabled}
      onClick={onClick}
      type="button"
    >
      Can't use a passkey?
    </button>
  );
}

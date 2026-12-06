import { type Permissions, providerName } from "../lib/models";
import { type Provider, useZero } from "../lib/zero";
import { Icon, type IconName } from "./ui/icon";
import {
  picked,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "./ui/select";

// What a task may do without asking, in the composer's row beside its model (ModelSelector): New task's and a task
// page's, one look in both.

// Auto (the agent decides what's safe and asks the rest), Unrestricted (anything, without asking), as the Mac's chip: a
// wand, or a filled orange bolt; or Full access (as the user's own terminal, no limits), a red shield, only
// ever picked here by the user.
export function PermissionsPick({
  provider,
  value,
  pending,
  busy,
  onChange,
}: {
  provider: Provider;
  value: Permissions;
  pending?: boolean;
  // A turn under way: a pick now applies from the next one.
  busy?: boolean;
  onChange: (p: Permissions) => void;
}) {
  // No sandbox on Zero's machine: only Full access starts there; the others stay in the list, off, saying why.
  const bare = useZero((s) => s.sandbox === "none");
  return (
    <Select
      items={{
        auto: "Auto",
        unrestricted: "Unrestricted",
        full: "Full access",
      }}
      onValueChange={picked((v) => onChange(v as Permissions))}
      value={value}
    >
      <SelectTrigger
        aria-label={named("Permissions", pending)}
        // First after Attach on a phone, where the rest scroll: most tasks start with it changed.
        className={`max-md:order-first max-md:min-w-11 max-md:justify-center ${tint[value]}`}
        title={tipOf(pending, busy)}
      >
        <Icon className="size-3.5" fill={fills[value]} name={glyph[value]} />
        <SelectValue className="max-md:sr-only" />
        {pending ? <Next /> : null}
      </SelectTrigger>
      <SelectContent>
        <Mode
          bare={bare}
          line={`${providerName[provider] ?? provider} decides what's safe, and asks you the rest`}
          value="auto"
        />
        <Mode
          bare={bare}
          line="Anything, without asking"
          value="unrestricted"
        />
        <Mode line="Runs as you with no limits" value="full" />
      </SelectContent>
    </Select>
  );
}

const NO_SANDBOX =
  "Zero's machine has no sandbox to hold a task in, so its tasks run at Full access";
const names: Record<Permissions, string> = {
  auto: "Auto",
  unrestricted: "Unrestricted",
  full: "Full access",
};

// A mode's row, as the Mac's: its chip's icon in its colour, its name, a line under it.
// `bare`: Zero's machine has no sandbox to hold it in (zerod refuses it there).
function Mode({
  value,
  line,
  bare,
}: {
  value: Permissions;
  line: string;
  bare?: boolean;
}) {
  return (
    <SelectItem
      className="h-auto py-1.5 pointer-coarse:h-auto"
      disabled={bare}
      title={bare ? NO_SANDBOX : undefined}
      value={value}
    >
      <span className="flex items-start gap-2">
        <Icon
          className={`mt-0.5 ${rowTint[value]}`}
          fill={fills[value]}
          name={glyph[value]}
        />
        <span className="flex flex-col">
          {names[value]}
          <span className="text-muted text-[12px]">{line}</span>
        </span>
      </span>
    </SelectItem>
  );
}

const tipOf = (pending?: boolean, busy?: boolean) => {
  if (pending) {
    return "From the next turn";
  }
  return busy
    ? "Picked now, it applies from the next turn"
    : "What the agent may do without asking";
};

// Each mode's chip: its icon and its colour (none for Auto).
const glyph: Record<Permissions, IconName> = {
  auto: "wand-sparkle",
  unrestricted: "bolt-lightning",
  full: "bolt-lightning",
};
// The Mac's wand is an outline, its bolt a glyph.
const fills: Record<Permissions, "outline" | "glyph"> = {
  auto: "outline",
  unrestricted: "glyph",
  full: "glyph",
};
const tint: Record<Permissions, string> = {
  auto: "",
  unrestricted: "text-orange hover:text-orange data-popup-open:text-orange",
  full: "text-red hover:text-red data-popup-open:text-red",
};

// The same in the menu, whose rows draw every icon in their own grey.
const rowTint: Record<Permissions, string> = {
  auto: "",
  unrestricted: "[&>svg]:text-orange!",
  full: "[&>svg]:text-red!",
};

// A pick kept for the next turn says so to a screen reader too: the clock's title is a pointer's alone.
const named = (name: string, pending?: boolean) =>
  pending ? `${name}, from the next turn` : name;

// Kept for the next turn: the Mac's clock after the pick's name, before the chevron.
const Next = () => <Icon className="size-[11px]" name="clock" />;

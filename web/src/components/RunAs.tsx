import { type Permissions, providerName } from "../lib/models";
import type { Provider } from "../lib/zero";
import { Icon } from "./ui/icon";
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

// Auto (the agent decides what's safe and asks the rest) or Unrestricted (anything, anywhere on the machine, without asking), as the Mac's chip:
// a wand, or an orange bolt.
export function PermissionsPick({
  provider,
  value,
  pending,
  onChange,
}: {
  provider: Provider;
  value: Permissions;
  pending?: boolean;
  onChange: (p: Permissions) => void;
}) {
  return (
    <Select
      items={{ auto: "Auto", unrestricted: "Unrestricted" }}
      value={value}
      onValueChange={picked((v) => onChange(v as Permissions))}
    >
      <SelectTrigger
        aria-label={named("Permissions", pending)}
        title={
          pending
            ? "From the next turn"
            : "What the agent may do without asking"
        }
        // First after Attach on a phone, where the rest scroll: most tasks start with it changed.
        className={`max-md:order-first max-md:min-w-11 max-md:justify-center ${value === "unrestricted" ? "text-orange hover:text-orange data-popup-open:text-orange" : ""}`}
      >
        {pending && <Next />}
        <Icon
          name={value === "auto" ? "wand-sparkle" : "bolt-lightning"}
          className="size-3.5"
        />
        <SelectValue className="max-md:sr-only" />
      </SelectTrigger>
      <SelectContent>
        <SelectItem value="auto" className={described}>
          <span className="flex flex-col">
            Auto
            <span className="text-[12px] text-muted">
              {providerName[provider] ?? provider} decides what's safe, and asks
              you the rest
            </span>
          </span>
        </SelectItem>
        <SelectItem value="unrestricted" className={described}>
          <span className="flex flex-col">
            Unrestricted
            <span className="text-[12px] text-muted">
              Anything, anywhere on this machine, without asking
            </span>
          </span>
        </SelectItem>
      </SelectContent>
    </Select>
  );
}

// A row with a line under its name.
const described = "h-auto py-1.5 pointer-coarse:h-auto";

// A pick kept for the next turn says so to a screen reader too: the clock's title is a pointer's alone.
const named = (name: string, pending?: boolean) =>
  pending ? `${name}, from the next turn` : name;

// Kept for the next turn: the Mac's clock beside the pick.
const Next = () => <Icon name="clock" className="size-3" />;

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
      onValueChange={picked((v) => onChange(v as Permissions))}
      value={value}
    >
      <SelectTrigger
        aria-label={named("Permissions", pending)}
        // First after Attach on a phone, where the rest scroll: most tasks start with it changed.
        className={`max-md:order-first max-md:min-w-11 max-md:justify-center ${value === "unrestricted" ? "text-orange hover:text-orange data-popup-open:text-orange" : ""}`}
        title={
          pending
            ? "From the next turn"
            : "What the agent may do without asking"
        }
      >
        {pending ? <Next /> : null}
        <Icon
          className="size-3.5"
          name={value === "auto" ? "wand-sparkle" : "bolt-lightning"}
        />
        <SelectValue className="max-md:sr-only" />
      </SelectTrigger>
      <SelectContent>
        <SelectItem className={described} value="auto">
          <span className="flex flex-col">
            Auto
            <span className="text-muted text-[12px]">
              {providerName[provider] ?? provider} decides what's safe, and asks
              you the rest
            </span>
          </span>
        </SelectItem>
        <SelectItem className={described} value="unrestricted">
          <span className="flex flex-col">
            Unrestricted
            <span className="text-muted text-[12px]">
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
const Next = () => <Icon className="size-3" name="clock" />;

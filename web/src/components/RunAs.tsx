import { CircleUser, Clock, WandSparkles, Zap } from "lucide-react";
import { useEffect } from "react";
import { levelsOf, type Model, modelName, type Permissions, providerName, rowOf } from "../lib/models";
import { type Provider, useZero, zero } from "../lib/zero";
import { picked, Select, SelectContent, SelectGroup, SelectItem, SelectTrigger, SelectValue } from "./ui/select";

// What a task runs as, in the composer's row: its model (each agent's in a section of its own), the model's effort,
// and what it may do without asking. New task's and a task page's, one look in both.

const key = (provider: Provider, model: string) => `${provider}\t${model}`;

export function ModelPick({
  providers,
  provider,
  model,
  pending,
  onChange,
}: {
  providers: Provider[];
  provider: Provider;
  model?: string | null;
  // Kept for the next turn, not yet in use.
  pending?: boolean;
  onChange: (provider: Provider, model: string | null) => void;
}) {
  const models = useZero((s) => s.models);
  const ready = useZero((s) => s.status === "ready");
  useEffect(() => {
    if (ready) for (const p of providers) zero.models(p);
  }, [providers.join(), ready]);
  const rows = (p: Provider): Model[] => models[p] ?? [];
  // An agent whose list is empty (or not in yet) is one row, its own default.
  const items = providers.flatMap((p) =>
    rows(p).length ? rows(p).map((m) => [key(p, m.id), m.name] as const) : [[key(p, ""), providerName[p] ?? p] as const],
  );
  const chosen = rowOf(rows(provider), model);
  // A model not in the list (one Claude Code reported, say) is shown by its name, and listed with the others.
  const value = key(provider, chosen?.id ?? model ?? "");
  const all = items.some(([v]) => v === value) ? items : [...items, [value, modelName(provider, rows(provider), model)] as const];
  return (
    <Select
      items={Object.fromEntries(all)}
      value={value}
      onValueChange={picked((v) => {
        const [p, m] = v.split("\t");
        onChange(p, m || null);
      })}
    >
      <SelectTrigger aria-label={named("Model", pending)} title={pending ? "From the next turn" : undefined}>
        {pending && <Next />}
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {providers.map((p) => (
          <SelectGroup key={p} label={providerName[p] ?? p}>
            {all
              .filter(([v]) => v.startsWith(`${p}\t`))
              .map(([v, name]) => (
                <SelectItem key={v} value={v}>
                  {name}
                </SelectItem>
              ))}
          </SelectGroup>
        ))}
      </SelectContent>
    </Select>
  );
}

// The model's effort levels, when it has any.
export function EffortPick({
  provider,
  model,
  effort,
  pending,
  onChange,
}: {
  provider: Provider;
  model?: string | null;
  effort?: string | null;
  pending?: boolean;
  onChange: (effort: string) => void;
}) {
  const levels = levelsOf(provider, useZero((s) => s.models[provider]) ?? [], model);
  const fallback = useZero((s) => rowOf(s.models[provider] ?? [], model)?.defaultLevel);
  if (!levels.length) return null;
  const value = levels.some((l) => l.id === effort) ? effort! : (fallback ?? null);
  return (
    <Select items={Object.fromEntries(levels.map((l) => [l.id, l.name]))} value={value} onValueChange={picked(onChange)}>
      <SelectTrigger aria-label={named("Effort", pending)} title={pending ? "From the next turn" : undefined}>
        {pending && <Next />}
        <SelectValue placeholder="Effort" />
      </SelectTrigger>
      <SelectContent>
        {levels.map((l) => (
          <SelectItem key={l.id} value={l.id}>
            {l.name}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

// Auto (the agent decides what's safe and asks the rest) or Unrestricted (anything, without asking), as the Mac's chip:
// a wand, or an orange bolt.
export function PermissionsPick({ provider, value, pending, onChange }: { provider: Provider; value: Permissions; pending?: boolean; onChange: (p: Permissions) => void }) {
  const Icon = value === "auto" ? WandSparkles : Zap;
  return (
    <Select items={{ auto: "Auto", unrestricted: "Unrestricted" }} value={value} onValueChange={picked((v) => onChange(v as Permissions))}>
      <SelectTrigger
        aria-label={named("Permissions", pending)}
        title={pending ? "From the next turn" : "What the agent may do without asking"}
        // First after Attach on a phone, where the rest scroll: most tasks start with it changed.
        className={`max-md:order-first ${value === "unrestricted" ? "text-orange hover:text-orange data-popup-open:text-orange" : ""}`}
      >
        {pending && <Next />}
        <Icon aria-hidden className="size-3.5 shrink-0" />
        <SelectValue className="max-md:sr-only" />
      </SelectTrigger>
      <SelectContent>
        <SelectItem value="auto" className={described}>
          <span className="flex flex-col">
            Auto
            <span className="text-[11.5px] text-muted">{providerName[provider] ?? provider} decides what's safe, and asks you the rest</span>
          </span>
        </SelectItem>
        <SelectItem value="unrestricted" className={described}>
          <span className="flex flex-col">
            Unrestricted
            <span className="text-[11.5px] text-muted">Anything, without asking</span>
          </span>
        </SelectItem>
      </SelectContent>
    </Select>
  );
}

// The account its agent runs as, when that agent has more than one: an icon whose title names it (Zero picks the
// account itself, so it stays quiet). Another is taken between turns only (zerod refuses mid-turn), so during one the
// pick is off and says why.
export function AccountPick({ provider, signin, busy, onChange }: { provider: Provider; signin?: string | null; busy: boolean; onChange: (id: string) => void }) {
  const accounts = useZero((s) => s.accounts);
  const ready = useZero((s) => s.status === "ready");
  useEffect(() => {
    if (ready) zero.signIns().catch(() => {});
  }, [ready]);
  const mine = accounts?.signins.filter((a) => a.cli === provider && !a.pending) ?? [];
  if (mine.length < 2) return null;
  const value = signin ?? accounts?.defaults[provider] ?? null;
  const name = mine.find((a) => a.id === value)?.label;
  return (
    <Select items={Object.fromEntries(mine.map((a) => [a.id, a.label]))} value={value} onValueChange={picked(onChange)} disabled={busy}>
      <SelectTrigger aria-label={busy ? "Account, off until its turn ends" : "Account"} title={busy ? "Stop its turn to change the account" : name ? `Runs as ${name}` : "The account it runs as"} className="disabled:opacity-50 disabled:hover:bg-transparent disabled:hover:text-muted">
        <CircleUser aria-hidden className="size-3.5 shrink-0" />
        <SelectValue placeholder="Account" className="sr-only" />
      </SelectTrigger>
      <SelectContent>
        {mine.map((a) => (
          <SelectItem key={a.id} value={a.id} className={a.plan ? described : undefined}>
            <span className="flex flex-col">
              {a.label}
              {a.plan && <span className="text-[11.5px] text-muted capitalize">{a.plan}</span>}
            </span>
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

// A row with a line under its name.
const described = "h-auto py-1.5 pointer-coarse:h-auto";

// A pick kept for the next turn says so to a screen reader too: the clock's title is a pointer's alone.
const named = (name: string, pending?: boolean) => (pending ? `${name}, from the next turn` : name);

// Kept for the next turn: the Mac's clock beside the pick.
const Next = () => <Clock aria-hidden className="size-3 shrink-0" />;

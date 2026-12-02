import { Combobox } from "@base-ui/react/combobox";
import { useEffect, useRef, useState } from "react";
import claudeMark from "../assets/claude.png";
import openaiMark from "../assets/openai.png";
import { advisorsFor, capital, levelsOf, listed, type Model, modelName, providerName, readable, rowOf, withAdded } from "../lib/models";
import { asking, type Provider, useZero, zero } from "../lib/zero";
import { Icon } from "./ui/icon";
import { Skeleton, useRead } from "./ui/skeleton";
import { card, line, pill } from "./ui/look";

// What a task runs as, in one pick: the model (each agent's under its name, searched by name or agent), and beside the
// one highlighted its details and configuration: its effort, and the account its agent runs as. As the Mac's selector:
// one card, the details following the highlighted row, a pick that opens at once.

// A model as the list shows it; `id` null is the agent's own default (an agent whose list is empty or not in yet).
type Row = { key: string; provider: Provider; id: string | null; name: string; model?: Model };
type Group = { value: string; provider: Provider; items: Row[] };

export type AccountPick = {
  signin?: string | null;
  // During a turn: shown, but off (zerod takes another account between turns only).
  busy?: boolean;
  // New task's: the account kept for another agent than the current one.
  others?: (provider: Provider) => string | null;
  // With the agent it is an account of: the highlighted model's.
  onChange: (id: string, provider: Provider) => void;
};

export function ModelSelector({
  providers,
  provider,
  model,
  effort,
  pending,
  account,
  advisor,
  onModel,
  onEffort,
  onAdvisor,
  off,
}: {
  providers: Provider[];
  provider: Provider;
  model?: string | null;
  effort?: string | null;
  // Kept for the next turn, not yet in use: the Mac's clock on the button.
  pending?: boolean;
  account?: AccountPick;
  // A model picked; with an effort when that was picked on a model not yet in use.
  onModel: (provider: Provider, model: string | null, effort?: string) => void;
  onEffort: (effort: string) => void;
  // Claude's advisor ("" none), and a new one: picked on another model than the current one, that model is picked too.
  advisor?: string | null;
  onAdvisor?: (advisor: string) => void;
  // Why an agent can't be picked (New task: none of its accounts is signed in), or null; its models show, off.
  off?: (provider: Provider) => string | null;
}) {
  const lists = useZero((s) => s.models);
  // With the models the user added in Settings › Accounts, which zerod keeps in its settings.
  const added = useZero((s) => s.settings?.models);
  const models = (p: Provider) => withAdded(p, lists[p] ?? [], added);
  const ready = useZero((s) => s.status === "ready");
  // Asked here once ready: until then, and while the list is out, the chip holds a placeholder, not the agent's name.
  const asked = useRef(false);
  const read = useRead();
  const loading = !read || lists[provider] === asking || (lists[provider] === undefined && !asked.current);
  useEffect(() => {
    if (ready) asked.current = true;
    if (ready) for (const p of providers) zero.models(p);
    if (ready && !zero.state.settings) zero.loadSettings().catch(() => {});
  }, [providers.join(), ready]);
  // The accounts, asked again each time it shows (one may have been added meanwhile).
  const accountable = !!account;
  useEffect(() => {
    if (ready && accountable) zero.signIns().catch(() => {});
  }, [ready, accountable]);

  const groups: Group[] = providers.map((p) => {
    const list = listed(models(p));
    const items: Row[] = list.length ? list.map((m) => ({ key: key(p, m.id), provider: p, id: m.id, name: m.name, model: m })) : [{ key: key(p, ""), provider: p, id: null, name: providerName[p] ?? p }];
    return { value: providerName[p] ?? p, provider: p, items };
  });
  const chosen = rowOf(listed(models(provider)), model === "default" ? null : model);
  const currentKey = key(provider, chosen?.id ?? model ?? "");
  // A model not in the list (one Claude Code reported, say) is shown by its name, and listed with the others.
  let current = groups.flatMap((g) => g.items).find((r) => r.key === currentKey);
  if (!current) {
    current = { key: currentKey, provider, id: model ?? null, name: modelName(provider, models(provider), model) };
    groups.find((g) => g.provider === provider)?.items.push(current);
  }

  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  // The row the details are for: the highlighted one, kept as the pointer leaves the list for the details.
  const [shownKey, setShownKey] = useState(currentKey);
  const shown = groups.flatMap((g) => g.items).find((r) => r.key === shownKey) ?? current;
  const coarse = typeof window !== "undefined" && matchMedia("(pointer: coarse)").matches;
  const aim = useAim();

  const pickRow = (row: Row, level?: string) => {
    if (row.key === current.key) return level && onEffort(level);
    onModel(row.provider, row.id, level);
  };
  const pickAdvisor = onAdvisor && ((row: Row, picked: string) => {
    if (row.key !== current.key) onModel(row.provider, row.id);
    onAdvisor(picked);
  });
  const advising = advisorOf(current, advisor);

  return (
    <Combobox.Root
      items={groups}
      value={current}
      isItemEqualToValue={(a: Row, b: Row) => a.key === b.key}
      itemToStringLabel={(row: Row) => row.name}
      filter={(row: Row, q: string) => `${row.name} ${providerName[row.provider] ?? row.provider}`.toLowerCase().includes(q.trim().toLowerCase())}
      inputValue={query}
      onInputValueChange={(value, details) => {
        if (details.reason === "input-change" || details.reason === "input-clear") setQuery(value);
      }}
      open={open}
      onOpenChange={(next, details) => {
        // On a phone a model tapped stays open, its effort and account under the list: a second tap away closes it.
        if (!next && coarse && details.reason === "item-press") return;
        if (next) {
          setQuery("");
          setShownKey(current.key);
        }
        setOpen(next);
      }}
      onItemHighlighted={(row: Row | undefined, details) => {
        if (!row) return;
        if (details.reason === "pointer") aim.defer(() => setShownKey(row.key));
        else setShownKey(row.key);
      }}
      onValueChange={(row: Row | null, details) => {
        if (!row || details.reason === "none") return;
        // On a phone, where nothing hovers, the details go to the model tapped.
        setShownKey(row.key);
        pickRow(row);
      }}
    >
      <Combobox.Trigger aria-label={pending ? "Model, from the next turn" : "Model"} title={pending ? "From the next turn" : undefined} className={`${pill} max-md:min-w-18 max-md:shrink! max-md:px-2`}>
        {pending && <Icon name="clock" className="size-3" />}
        <Mark provider={current.provider} />
        {loading ? (
          <Skeleton data={null} sample="Opus 5.5" label="Loading the models" className="min-w-0">
            {(name) => <span className="truncate">{name}</span>}
          </Skeleton>
        ) : (
          <span className="truncate">{chip(current) + (advising ? ` + ${capital(advising)}` : "")}</span>
        )}
        <Icon name="chevron-down" className="size-3.5 max-md:in-data-picks:hidden" />
      </Combobox.Trigger>
      <Combobox.Portal>
        <Combobox.Positioner side="bottom" align="start" sideOffset={6} collisionPadding={8} className="z-50">
          <Combobox.Popup
            initialFocus={!coarse}
            className={`${card} flex max-h-none w-[560px] beside:max-h-(--available-height) max-w-[calc(100vw-16px)] gap-0 overflow-hidden p-0 stacked:w-[calc(100vw-16px)] stacked:flex-col`}
          >
            <div className="flex min-w-0 flex-1 flex-col md:w-[256px] md:flex-none stacked:w-auto stacked:flex-1">
              <label className="flex h-10 shrink-0 items-center gap-2 border-b border-menu-line px-3 text-menu-icon pointer-coarse:h-12">
                <Icon name="magnifier" className="size-3.5" />
                <Combobox.Input
                  aria-label="Search models"
                  placeholder="Search models"
                  className="min-w-0 flex-1 bg-transparent text-base text-menu-text outline-none placeholder:text-faint md:text-[13px] pointer-coarse:text-base"
                />
              </label>
              <Combobox.Empty className="flex h-[264px] items-center justify-center px-4 text-center text-[13px] text-muted empty:hidden beside:h-auto beside:min-h-[264px] beside:grow beside:basis-0 stacked:h-[160px]">
                No model matches
              </Combobox.Empty>
              <Combobox.List
                onPointerMove={aim.move}
                onPointerLeave={aim.leave}
                className="h-[264px] overflow-y-auto overscroll-contain p-1.5 empty:hidden beside:h-auto beside:min-h-[264px] beside:grow beside:basis-0 stacked:h-[160px]"
              >
                {(group: Group) => (
                  <Combobox.Group key={group.value} items={group.items} className="[&+&]:mt-1.5">
                    <Combobox.GroupLabel className="flex h-7 items-center gap-1.5 px-2 text-[12px] font-medium text-muted select-none">
                      <Mark provider={group.provider} className="size-3" />
                      {group.value}
                    </Combobox.GroupLabel>
                    <Combobox.Collection>
                      {(row: Row) => (
                        <Combobox.Item
                          key={row.key}
                          value={row}
                          disabled={!!off?.(row.provider)}
                          title={off?.(row.provider) ?? row.name}
                          data-shown={row.key === shown.key || undefined}
                          className="relative flex h-8 w-full cursor-default items-center gap-2 rounded-lg pr-2 pl-2 text-[13px] font-[450] whitespace-nowrap outline-none select-none data-shown:bg-menu-hover data-shown:text-menu-hot data-disabled:opacity-45 pointer-coarse:h-11 pointer-coarse:text-[15px]"
                        >
                          <span className="min-w-0 flex-1 truncate">{row.name}</span>
                          {row.model?.provider && <span className="shrink-0 text-[12px] text-muted">{row.model.provider}</span>}
                          <Combobox.ItemIndicator className="ml-2 shrink-0 text-menu-icon">
                            <Icon name="check" className="size-4" />
                          </Combobox.ItemIndicator>
                        </Combobox.Item>
                      )}
                    </Combobox.Collection>
                  </Combobox.Group>
                )}
              </Combobox.List>
            </div>
            <Details row={shown} current={current} effort={effort} advisor={advising} account={account} pick={pickRow} pickAdvisor={pickAdvisor} ref={aim.pane} />
          </Combobox.Popup>
        </Combobox.Positioner>
      </Combobox.Portal>
    </Combobox.Root>
  );
}

// The highlighted model: its name, agent, what its list says of it, then its configuration. Always the same height, so
// nothing moves as the highlight does.
function Details({
  row,
  current,
  effort,
  advisor,
  account,
  pick,
  pickAdvisor,
  ref,
}: {
  row: Row;
  current: Row;
  effort?: string | null;
  advisor: string;
  account?: AccountPick;
  pick: (row: Row, level?: string) => void;
  pickAdvisor?: (row: Row, advisor: string) => void;
  ref: React.Ref<HTMLDivElement>;
}) {
  const models = useZero((s) => s.models[row.provider]) ?? [];
  const accounts = useZero((s) => s.accounts);
  const levels = row.model?.noEffort ? [] : levelsOf(row.provider, models, row.id);
  const isCurrent = row.key === current.key;
  // Its effort: the one in use on the current model, else the model's own default.
  // Claude Code names no default level; it runs at high (the Mac's choices say so too).
  const level = isCurrent && levels.some((l) => l.id === effort) ? effort : (row.model?.defaultLevel ?? (row.provider === "claude" ? "high" : undefined));
  const mine = accounts?.signins.filter((a) => a.cli === row.provider && !a.pending) ?? [];
  const showAccounts = account && mine.length > 1;
  const advisors = pickAdvisor ? advisorsOf(row) : [];
  // Its advisor: the current model's; another has none until it's picked.
  const advised = isCurrent ? advisor : "";
  const signin = (row.provider === current.provider ? account?.signin : account?.others?.(row.provider)) ?? accounts?.defaults[row.provider] ?? null;
  return (
    <div
      ref={ref}
      aria-label={`${row.name} details`}
      className="flex h-[304px] min-w-0 flex-1 flex-col gap-1 overflow-y-auto beside:h-[368px] *:shrink-0 overscroll-contain border-l border-menu-line px-4 py-3.5 stacked:h-[min(440px,52svh)] stacked:flex-none stacked:border-t stacked:border-l-0"
    >
      <p className="line-clamp-2 text-[14px] leading-5 font-medium text-menu-hot [overflow-wrap:anywhere]" title={row.name}>
        {row.name}
      </p>
      <p className="flex items-center gap-1.5 text-[12px] text-muted">
        <Mark provider={row.provider} className="size-3" />
        {providerName[row.provider] ?? row.provider}
        {row.model?.provider && (
          <>
            <span aria-hidden>·</span>
            {row.model.provider}
          </>
        )}
      </p>
      {row.model?.detail && <p className="mt-1.5 line-clamp-3 text-[13px] leading-[18px] text-menu-text text-pretty">{row.model.detail}</p>}
      {row.model?.context && <p className="text-[12px] text-muted">{row.model.context}</p>}
      {(levels.length > 0 || advisors.length > 0 || showAccounts) && (
        <>
          <div className={`${line} mx-[-16px] mt-3`} />
        </>
      )}
      {levels.length > 0 && (
        <div className="mt-1.5 flex flex-col gap-1.5">
          <span aria-hidden className="text-[13px] text-menu-text">
            Effort
          </span>
          <div role="radiogroup" aria-label="Effort" className="flex rounded-lg bg-menu-hover p-0.5">
            {levels.map((l) => (
              <button
                key={l.id}
                type="button"
                role="radio"
                aria-checked={l.id === level}
                aria-label={effortName(l.id, l.name)}
                title={l.detail}
                onClick={() => pick(row, l.id)}
                className="h-6 flex-auto rounded-md px-1.5 text-[12px] whitespace-nowrap text-muted transition-colors duration-150 hover:text-menu-hot aria-checked:bg-menu aria-checked:text-menu-hot aria-checked:shadow-[0_0_0_0.5px_var(--menu-stroke),0_1px_2px_rgb(0_0_0/0.08)] pointer-coarse:h-11 pointer-coarse:text-[14px]"
              >
                {l.id === "xhigh" ? "XHigh" : l.name}
              </button>
            ))}
          </div>
        </div>
      )}
      {advisors.length > 0 && (
        <div className="mt-2.5 flex flex-col gap-1.5">
          <span aria-hidden className="text-[13px] text-menu-text">
            Advisor
          </span>
          <div role="radiogroup" aria-label="Advisor" title="A stronger model it consults mid-turn" className="flex rounded-lg bg-menu-hover p-0.5">
            {[{ id: "", name: "None" }, ...advisors].map((a) => (
              <button
                key={a.id}
                type="button"
                role="radio"
                aria-checked={a.id === advised}
                onClick={() => a.id !== advised && pickAdvisor!(row, a.id)}
                className="h-6 flex-auto rounded-md px-1.5 text-[12px] whitespace-nowrap text-muted transition-colors duration-150 hover:text-menu-hot aria-checked:bg-menu aria-checked:text-menu-hot aria-checked:shadow-[0_0_0_0.5px_var(--menu-stroke),0_1px_2px_rgb(0_0_0/0.08)] pointer-coarse:h-11 pointer-coarse:text-[14px]"
              >
                {a.name}
              </button>
            ))}
          </div>
        </div>
      )}
      {showAccounts && (
        <div className="mt-2.5 flex flex-col gap-1">
          <span aria-hidden className="text-[13px] text-menu-text">
            Account
          </span>
          <div
            role="radiogroup"
            aria-label={account.busy ? "Account, off until its turn ends" : "Account"}
            aria-disabled={account.busy || undefined}
            title={account.busy ? "Stop its turn to change the account" : undefined}
            className="flex flex-col"
          >
            {mine.map((a) => (
              <button
                key={a.id}
                type="button"
                role="radio"
                aria-checked={a.id === signin}
                disabled={account.busy}
                onClick={() => a.id !== signin && account.onChange(a.id, row.provider)}
                className="-mx-2 flex h-8 items-center gap-2 rounded-lg px-2 text-left text-[13px] text-menu-text transition-colors duration-150 not-disabled:hover:bg-menu-hover disabled:opacity-50 pointer-coarse:h-11 pointer-coarse:text-[14px]"
              >
                <span className="min-w-0 flex-1 truncate">
                  {a.label}
                  {a.plan && <span className="text-muted capitalize"> · {a.plan}</span>}
                </span>
                {a.id === signin && <Icon name="check" className="size-3.5 text-menu-icon" />}
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}

// The agent's mark, as the Mac's chips show it: Claude's in its colour, OpenAI's knot and OpenCode's block in the text's.
export function Mark({ provider, className = "size-3.5" }: { provider: Provider; className?: string }) {
  if (provider === "claude") return <img src={claudeMark} alt="" aria-hidden className={`${className} shrink-0`} />;
  if (provider === "codex")
    return <span aria-hidden className={`${className} shrink-0 bg-current [mask-size:contain] [mask-repeat:no-repeat] [mask-position:center]`} style={{ maskImage: `url(${openaiMark})` }} />;
  if (provider === "opencode")
    return (
      <svg aria-hidden viewBox="0 0 64 80" className={`${className} shrink-0`} fill="currentColor">
        <path fillRule="evenodd" d="M0 0h64v80H0zM16 16v48h32V16z" />
        <path d="M16 32h32v32H16z" opacity={0.4} />
      </svg>
    );
  return null;
}

// A Claude model's advisors, by the model an alias runs; another agent's model has none.
const advisorsOf = (row: Row) => (row.provider === "claude" ? advisorsFor(row.model?.resolved ?? row.id) : []);
// The advisor in use: one the current model can have, else none.
const advisorOf = (row: Row, advisor?: string | null) => (advisor && advisorsOf(row).some((a) => a.id === advisor) ? advisor : "");

// The Mac's names for the levels: "xhigh" reads Extra high.
const effortName = (id: string, name: string) => (id === "xhigh" ? "Extra high" : name);

const key = (provider: Provider, model: string) => `${provider}\t${model}`;


// The button's name, as the Mac's chip: the model an alias runs ("Default (recommended)" reads "Opus 5.5").
const chip = (row: Row) => (row.model?.resolved ? readable(row.model.resolved) : row.name);

// As the Mac's selector aims (Selector.swift `aim`): a pointer heading for the details pane crosses rows on its way, and
// those don't take the details from the row it left. A highlight while it heads there waits; one where it rests, or
// heading elsewhere, shows at once.
function useAim() {
  const pane = useRef<HTMLDivElement>(null);
  const last = useRef<{ x: number; y: number } | null>(null);
  const heading = useRef(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  return {
    pane,
    move(e: React.PointerEvent) {
      const box = pane.current?.getBoundingClientRect();
      const from = last.current;
      last.current = { x: e.clientX, y: e.clientY };
      if (!box || !from) return void (heading.current = false);
      // Inside the triangle from where it was to the pane's near edge: heading for it.
      heading.current = e.clientX > from.x && inside(e.clientX, e.clientY, from, { x: box.left, y: box.top }, { x: box.left, y: box.bottom });
    },
    // Left the list (for the pane, most often): a highlight still waiting never shows.
    leave: () => clearTimeout(timer.current),
    defer(show: () => void) {
      clearTimeout(timer.current);
      if (heading.current) timer.current = setTimeout(show, 160);
      else show();
    },
  };
}

type Point = { x: number; y: number };
function inside(x: number, y: number, a: Point, b: Point, c: Point) {
  const side = (p: Point, q: Point) => (q.x - p.x) * (y - p.y) - (q.y - p.y) * (x - p.x);
  const [d1, d2, d3] = [side(a, b), side(b, c), side(c, a)];
  return !((d1 < 0 || d2 < 0 || d3 < 0) && (d1 > 0 || d2 > 0 || d3 > 0));
}

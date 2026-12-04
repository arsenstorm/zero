import { Combobox } from "@base-ui/react/combobox";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { levelsOf, providerName } from "../lib/models";
import { useZero } from "../lib/zero";
import { Mark } from "./Mark";
import {
  type AccountPick,
  advisorsOf,
  type Group,
  type Row,
} from "./ModelSelector";
import { Icon } from "./ui/icon";
import { card, line } from "./ui/look";

// ModelSelector's list, search and details pane, a chunk of its own: the button is on the first screen, the list isn't.
export function Picker({
  groups,
  current,
  currentKey,
  open,
  setOpen,
  off,
  effort,
  advising,
  account,
  pickRow,
  pickAdvisor,
  trigger,
  children,
}: {
  groups: Group[];
  current: Row;
  currentKey: string;
  open: boolean;
  setOpen: (open: boolean) => void;
  off?: (provider: Row["provider"]) => string | null;
  effort?: string | null;
  advising: string;
  account?: AccountPick;
  pickRow: (row: Row, level?: string) => void;
  pickAdvisor?: (row: Row, advisor: string) => void;
  trigger: { "aria-label": string; title?: string; className: string };
  children: ReactNode;
}) {
  const [query, setQuery] = useState("");
  // The row the details are for: the highlighted one, kept as the pointer leaves the list for the details.
  const [shownKey, setShownKey] = useState(currentKey);
  const shown =
    groups.flatMap((g) => g.items).find((r) => r.key === shownKey) ?? current;
  const coarse =
    typeof window !== "undefined" && matchMedia("(pointer: coarse)").matches;
  const aim = useAim();

  return (
    <Combobox.Root
      filter={(row: Row, q: string) =>
        `${row.name} ${providerName[row.provider] ?? row.provider}`
          .toLowerCase()
          .includes(q.trim().toLowerCase())
      }
      inputValue={query}
      isItemEqualToValue={(a: Row, b: Row) => a.key === b.key}
      items={groups}
      itemToStringLabel={(row: Row) => row.name}
      onInputValueChange={(value, details) => {
        if (
          details.reason === "input-change" ||
          details.reason === "input-clear"
        ) {
          setQuery(value);
        }
      }}
      onItemHighlighted={(row: Row | undefined, details) => {
        if (!row) {
          return;
        }
        if (details.reason === "pointer") {
          aim.defer(() => setShownKey(row.key));
        } else {
          setShownKey(row.key);
        }
      }}
      onOpenChange={(next, details) => {
        // On a phone a model tapped stays open, its effort and account under the list: a second tap away closes it.
        if (!next && coarse && details.reason === "item-press") {
          return;
        }
        if (next) {
          setQuery("");
          setShownKey(current.key);
        }
        setOpen(next);
      }}
      onValueChange={(row: Row | null, details) => {
        if (!row || details.reason === "none") {
          return;
        }
        // On a phone, where nothing hovers, the details go to the model tapped.
        setShownKey(row.key);
        pickRow(row);
      }}
      open={open}
      value={current}
    >
      <Combobox.Trigger {...trigger}>{children}</Combobox.Trigger>
      <Combobox.Portal>
        <Combobox.Positioner
          align="start"
          className="z-50"
          collisionPadding={8}
          side="bottom"
          sideOffset={6}
        >
          <Combobox.Popup
            className={`${card} flex max-h-none w-[560px] beside:max-h-(--available-height) max-w-[calc(100vw-16px)] gap-0 overflow-hidden p-0 stacked:w-[calc(100vw-16px)] stacked:flex-col`}
            initialFocus={!coarse}
          >
            <div className="flex min-w-0 flex-1 flex-col md:w-[256px] md:flex-none stacked:w-auto stacked:flex-1">
              <label className="flex h-10 shrink-0 items-center gap-2 border-b border-menu-line px-3 text-menu-icon pointer-coarse:h-12">
                <Icon className="size-3.5" name="magnifier" />
                <Combobox.Input
                  aria-label="Search models"
                  className="min-w-0 flex-1 bg-transparent text-base text-menu-text outline-none placeholder:text-faint md:text-[13px] pointer-coarse:text-base"
                  placeholder="Search models"
                />
              </label>
              <Combobox.Empty className="flex h-[264px] items-center justify-center px-4 text-center text-[13px] text-muted empty:hidden beside:h-auto beside:min-h-[264px] beside:grow beside:basis-0 stacked:h-[160px]">
                No model matches
              </Combobox.Empty>
              <Combobox.List
                className="h-[264px] overflow-y-auto overscroll-contain p-1.5 empty:hidden beside:h-auto beside:min-h-[264px] beside:grow beside:basis-0 stacked:h-[160px]"
                onPointerLeave={aim.leave}
                onPointerMove={aim.move}
              >
                {(group: Group) => (
                  <Combobox.Group
                    className="[&+&]:mt-1.5"
                    items={group.items}
                    key={group.value}
                  >
                    <Combobox.GroupLabel className="flex h-7 items-center gap-1.5 px-2 text-[12px] font-medium text-muted select-none">
                      <Mark className="size-3" provider={group.provider} />
                      {group.value}
                    </Combobox.GroupLabel>
                    <Combobox.Collection>
                      {(row: Row) => (
                        <Combobox.Item
                          className="relative flex h-8 w-full cursor-default items-center gap-2 rounded-lg pr-2 pl-2 text-[13px] font-[450] whitespace-nowrap outline-none select-none data-shown:bg-menu-hover data-shown:text-menu-hot data-disabled:opacity-45 pointer-coarse:h-11 pointer-coarse:text-[15px]"
                          data-shown={row.key === shown.key || undefined}
                          disabled={!!off?.(row.provider)}
                          key={row.key}
                          title={off?.(row.provider) ?? row.name}
                          value={row}
                        >
                          <span className="min-w-0 flex-1 truncate">
                            {row.name}
                          </span>
                          {row.model?.provider && (
                            <span className="shrink-0 text-[12px] text-muted">
                              {row.model.provider}
                            </span>
                          )}
                          <Combobox.ItemIndicator className="ml-2 shrink-0 text-menu-icon">
                            <Icon className="size-4" name="check" />
                          </Combobox.ItemIndicator>
                        </Combobox.Item>
                      )}
                    </Combobox.Collection>
                  </Combobox.Group>
                )}
              </Combobox.List>
            </div>
            <Details
              account={account}
              advisor={advising}
              current={current}
              effort={effort}
              pick={pickRow}
              pickAdvisor={pickAdvisor}
              ref={aim.pane}
              row={shown}
            />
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
  const levels = row.model?.noEffort
    ? []
    : levelsOf(row.provider, models, row.id);
  const isCurrent = row.key === current.key;
  // Its effort: the one in use on the current model, else the model's own default.
  // Claude Code names no default level; it runs at high (the Mac's choices say so too).
  const level =
    isCurrent && levels.some((l) => l.id === effort)
      ? effort
      : (row.model?.defaultLevel ??
        (row.provider === "claude" ? "high" : undefined));
  const mine =
    accounts?.signins.filter((a) => a.cli === row.provider && !a.pending) ?? [];
  // Another agent's accounts only where they can be picked for it (New task's `others`): a task changes its own agent's.
  const showAccounts =
    account &&
    mine.length > 1 &&
    (row.provider === current.provider || !!account.others);
  const advisors = pickAdvisor ? advisorsOf(row) : [];
  // Its advisor: the current model's; another has none until it's picked.
  const advised = isCurrent ? advisor : "";
  const signin =
    (row.provider === current.provider
      ? account?.signin
      : account?.others?.(row.provider)) ??
    accounts?.defaults[row.provider] ??
    null;
  return (
    <div
      aria-label={`${row.name} details`}
      className="flex h-[304px] min-w-0 flex-1 flex-col gap-1 overflow-y-auto beside:h-[368px] *:shrink-0 overscroll-contain border-l border-menu-line px-4 py-3.5 stacked:h-[min(440px,52svh)] stacked:flex-none stacked:border-t stacked:border-l-0"
      ref={ref}
    >
      <p
        className="line-clamp-2 text-[14px] leading-5 font-medium text-menu-hot [overflow-wrap:anywhere]"
        title={row.name}
      >
        {row.name}
      </p>
      <p className="flex items-center gap-1.5 text-[12px] text-muted">
        <Mark className="size-3" provider={row.provider} />
        {providerName[row.provider] ?? row.provider}
        {row.model?.provider && (
          <>
            <span aria-hidden>·</span>
            {row.model.provider}
          </>
        )}
      </p>
      {row.model?.detail && (
        <p className="mt-1.5 line-clamp-3 text-[13px] leading-[18px] text-menu-text text-pretty">
          {row.model.detail}
        </p>
      )}
      {row.model?.context && (
        <p className="text-[12px] text-muted">{row.model.context}</p>
      )}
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
          <div
            aria-label="Effort"
            className="flex rounded-lg bg-menu-hover p-0.5"
            role="radiogroup"
          >
            {levels.map((l) => (
              <button
                aria-checked={l.id === level}
                aria-label={effortName(l.id, l.name)}
                className="h-6 flex-auto rounded-md px-1.5 text-[12px] whitespace-nowrap text-muted transition-colors duration-150 hover:text-menu-hot aria-checked:bg-menu aria-checked:text-menu-hot aria-checked:shadow-[0_0_0_0.5px_var(--menu-stroke),0_1px_2px_rgb(0_0_0/0.08)] pointer-coarse:h-11 pointer-coarse:text-[14px]"
                key={l.id}
                onClick={() => pick(row, l.id)}
                role="radio"
                title={l.detail}
                type="button"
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
          <div
            aria-label="Advisor"
            className="flex rounded-lg bg-menu-hover p-0.5"
            role="radiogroup"
            title="A stronger model it consults mid-turn"
          >
            {[{ id: "", name: "None" }, ...advisors].map((a) => (
              <button
                aria-checked={a.id === advised}
                className="h-6 flex-auto rounded-md px-1.5 text-[12px] whitespace-nowrap text-muted transition-colors duration-150 hover:text-menu-hot aria-checked:bg-menu aria-checked:text-menu-hot aria-checked:shadow-[0_0_0_0.5px_var(--menu-stroke),0_1px_2px_rgb(0_0_0/0.08)] pointer-coarse:h-11 pointer-coarse:text-[14px]"
                key={a.id}
                onClick={() => a.id !== advised && pickAdvisor!(row, a.id)}
                role="radio"
                type="button"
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
            aria-disabled={account.busy || undefined}
            aria-label={
              account.busy ? "Account, off until its turn ends" : "Account"
            }
            className="flex flex-col"
            role="radiogroup"
            title={
              account.busy ? "Stop its turn to change the account" : undefined
            }
          >
            {mine.map((a) => (
              <button
                aria-checked={a.id === signin}
                className="-mx-2 flex h-8 items-center gap-2 rounded-lg px-2 text-left text-[13px] text-menu-text transition-colors duration-150 not-disabled:hover:bg-menu-hover disabled:opacity-50 pointer-coarse:h-11 pointer-coarse:text-[14px]"
                disabled={account.busy}
                key={a.id}
                onClick={() =>
                  a.id !== signin && account.onChange(a.id, row.provider)
                }
                role="radio"
                type="button"
              >
                <span className="min-w-0 flex-1 truncate">
                  {a.label}
                  {a.plan && (
                    <span className="text-muted capitalize"> · {a.plan}</span>
                  )}
                </span>
                {a.id === signin && (
                  <Icon className="size-3.5 text-menu-icon" name="check" />
                )}
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}

// The Mac's names for the levels: "xhigh" reads Extra high.
const effortName = (id: string, name: string) =>
  id === "xhigh" ? "Extra high" : name;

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
      if (!box || !from) {
        return void (heading.current = false);
      }
      // Inside the triangle from where it was to the pane's near edge: heading for it.
      heading.current =
        e.clientX > from.x &&
        inside(
          e.clientX,
          e.clientY,
          from,
          { x: box.left, y: box.top },
          { x: box.left, y: box.bottom }
        );
    },
    // Left the list (for the pane, most often): a highlight still waiting never shows.
    leave: () => clearTimeout(timer.current),
    defer(show: () => void) {
      clearTimeout(timer.current);
      if (heading.current) {
        timer.current = setTimeout(show, 160);
      } else {
        show();
      }
    },
  };
}

type Point = { x: number; y: number };
function inside(x: number, y: number, a: Point, b: Point, c: Point) {
  const side = (p: Point, q: Point) =>
    (q.x - p.x) * (y - p.y) - (q.y - p.y) * (x - p.x);
  const [d1, d2, d3] = [side(a, b), side(b, c), side(c, a)];
  return !((d1 < 0 || d2 < 0 || d3 < 0) && (d1 > 0 || d2 > 0 || d3 > 0));
}

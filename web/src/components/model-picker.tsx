import { Combobox } from "@base-ui/react/combobox";
import {
  lazy,
  type ReactNode,
  Suspense,
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  levelsOf,
  NO_OPENCODE_KEY,
  needsKey,
  providerName,
} from "../lib/models";
import type { CustomModel } from "../lib/settings";
import { asking, type SignIn, useZero } from "../lib/zero";
import { Mark } from "./mark";
import {
  type AccountPick,
  advisorsOf,
  type Group,
  type Row,
} from "./model-selector";
import { Icon } from "./ui/icon";
import { card, line, radio } from "./ui/look";

// The Agents page's Add model step, loaded as Add model is picked.
const AddModel = lazy(() =>
  import("./sign-ins").then((m) => ({ default: m.AddModel }))
);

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
  const type = useCallback(
    (value: string, details: Combobox.Root.ChangeEventDetails) => {
      if (
        details.reason === "input-change" ||
        details.reason === "input-clear"
      ) {
        setQuery(value);
      }
    },
    []
  );
  const highlight = useCallback(
    (row: Row | undefined, details: Combobox.Root.HighlightEventDetails) => {
      if (!row) {
        return;
      }
      if (details.reason === "pointer") {
        aim.defer(() => setShownKey(row.key));
      } else {
        setShownKey(row.key);
      }
    },
    [aim]
  );
  const openChange = useCallback(
    (next: boolean, details: Combobox.Root.OpenChangeEventDetails) => {
      // On a phone a model tapped stays open, its effort and account under the list: a second tap away closes it.
      if (!next && coarse && details.reason === "item-press") {
        return;
      }
      if (next) {
        setQuery("");
        setShownKey(current.key);
      }
      setOpen(next);
    },
    [coarse, current.key, setOpen]
  );
  // Add model: the list closes for the Agents page's step, and the model added is picked.
  const [adding, setAdding] = useState<Row["provider"] | null>(null);
  const opener = useRef<HTMLButtonElement | null>(null);
  const added = useZero((s) => s.settings?.models);
  const closeAdd = useCallback(() => setAdding(null), []);
  const pickAdded = useCallback(
    (m: CustomModel) =>
      pickRow({
        key: `${m.cli}\t${m.id}`,
        provider: m.cli,
        id: m.id,
        name: m.name,
      }),
    [pickRow]
  );
  const choose = useCallback(
    (row: Row | null, details: Combobox.Root.ChangeEventDetails) => {
      if (!row || details.reason === "none") {
        return;
      }
      if (row.add) {
        setOpen(false);
        setAdding(row.provider);
        return;
      }
      // On a phone, where nothing hovers, the details go to the model tapped.
      setShownKey(row.key);
      pickRow(row);
    },
    [pickRow, setOpen]
  );

  return (
    <>
      <Combobox.Root
        filter={matches}
        inputValue={query}
        isItemEqualToValue={sameRow}
        items={groups}
        itemToStringLabel={rowName}
        onInputValueChange={type}
        onItemHighlighted={highlight}
        onOpenChange={openChange}
        onValueChange={choose}
        open={open}
        value={current}
      >
        <Combobox.Trigger {...trigger} ref={opener}>
          {children}
        </Combobox.Trigger>
        <Combobox.Portal>
          {/* Its chip ends the composer's row: the list opens leftward, its right edge on the chip's. */}
          <Combobox.Positioner
            align="end"
            className="z-50"
            collisionPadding={8}
            side="bottom"
            sideOffset={6}
          >
            <Combobox.Popup
              className={`${card} beside:max-h-(--available-height) stacked:w-[calc(100vw-16px)] stacked:flex-col flex max-h-none w-[560px] max-w-[calc(100vw-16px)] gap-0 overflow-hidden p-0`}
              initialFocus={!coarse}
            >
              <div className="stacked:w-auto stacked:flex-1 flex min-w-0 flex-1 flex-col md:w-[256px] md:flex-none">
                <label className="border-menu-line text-menu-icon flex h-10 shrink-0 items-center gap-2 border-b px-3 pointer-coarse:h-12">
                  <Icon className="size-3.5" name="magnifier" />
                  <Combobox.Input
                    aria-label="Search models"
                    className="text-menu-text placeholder:text-faint min-w-0 flex-1 bg-transparent text-base outline-none md:text-[13px] pointer-coarse:text-base"
                    placeholder="Search models"
                  />
                </label>
                <Combobox.Empty className="text-muted beside:h-auto beside:min-h-[264px] beside:grow beside:basis-0 stacked:h-[160px] flex h-[264px] items-center justify-center px-4 text-center text-[13px] empty:hidden">
                  No model matches
                </Combobox.Empty>
                <Combobox.List
                  className="beside:h-auto beside:min-h-[264px] beside:grow beside:basis-0 stacked:h-[160px] h-[264px] overflow-y-auto overscroll-contain p-1.5 empty:hidden"
                  onPointerLeave={aim.leave}
                  onPointerMove={aim.move}
                >
                  {(group: Group) => (
                    <Combobox.Group
                      className="[&+&]:mt-1.5"
                      items={group.items}
                      key={group.value}
                    >
                      <Combobox.GroupLabel className="text-muted flex h-7 items-center gap-1.5 px-2 text-[12px] font-medium select-none">
                        <Mark className="size-3" provider={group.provider} />
                        {group.value}
                      </Combobox.GroupLabel>
                      <Combobox.Collection>
                        {(row: Row) => (
                          <Combobox.Item
                            className="data-shown:bg-menu-hover data-shown:text-menu-hot relative flex h-8 w-full cursor-default items-center gap-2 rounded-lg pr-2 pl-2 text-[13px] font-[450] whitespace-nowrap outline-none select-none data-disabled:opacity-45 pointer-coarse:h-11 pointer-coarse:text-[15px]"
                            data-shown={row.key === shown.key || undefined}
                            disabled={!!off?.(row.provider)}
                            key={row.key}
                            title={off?.(row.provider) ?? row.name}
                            value={row}
                          >
                            {row.add ? (
                              <Icon
                                className="text-menu-icon size-3.5 shrink-0"
                                name="plus"
                              />
                            ) : null}
                            <span className="min-w-0 flex-1 truncate">
                              {row.name}
                            </span>
                            {row.model?.provider ? (
                              <span className="text-muted shrink-0 text-[12px]">
                                {row.model.provider}
                              </span>
                            ) : null}
                            <Combobox.ItemIndicator className="text-menu-icon ml-2 shrink-0">
                              <Icon className="size-4" name="check" />
                            </Combobox.ItemIndicator>
                          </Combobox.Item>
                        )}
                      </Combobox.Collection>
                    </Combobox.Group>
                  )}
                </Combobox.List>
              </div>
              {shown.add ? (
                <AddDetails ref={aim.pane} row={shown} />
              ) : (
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
              )}
            </Combobox.Popup>
          </Combobox.Positioner>
        </Combobox.Portal>
      </Combobox.Root>
      {adding ? (
        <Suspense>
          <AddModel
            added={added}
            agent={adding}
            finalFocus={opener}
            onAdded={pickAdded}
            onClose={closeAdd}
          />
        </Suspense>
      ) : null}
    </>
  );
}

const matches = (row: Row, q: string) =>
  `${row.name} ${providerName[row.provider] ?? row.provider}`
    .toLowerCase()
    .includes(q.trim().toLowerCase());
const sameRow = (a: Row, b: Row) => a.key === b.key;
const rowName = (row: Row) => row.name;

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
  const list = useZero((s) => s.models[row.provider]);
  const models = list ?? [];
  const keyless = needsKey(row.provider, list, list === asking);
  const accounts = useZero((s) => s.accounts);
  const levels = row.model?.noEffort
    ? []
    : levelsOf(row.provider, models, row.id);
  const isCurrent = row.key === current.key;
  const id = useId();
  const pickLevel = useCallback((l: string) => pick(row, l), [pick, row]);
  const pickAdvised = useCallback(
    (a: string) => pickAdvisor?.(row, a),
    [pickAdvisor, row]
  );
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
    <section
      aria-label={`${row.name} details`}
      className={detailsPane}
      ref={ref}
    >
      <ModelAbout note={keyless ? NO_OPENCODE_KEY : undefined} row={row} />
      {(levels.length > 0 || advisors.length > 0 || showAccounts) && (
        <div className={`${line} mx-[-16px] mt-3`} />
      )}
      {levels.length > 0 && (
        <EffortPick
          level={level}
          levels={levels}
          name={`${id}-effort`}
          pick={pickLevel}
        />
      )}
      {advisors.length > 0 && (
        <AdvisorPick
          advised={advised}
          advisors={advisors}
          name={`${id}-advisor`}
          pick={pickAdvised}
        />
      )}
      {showAccounts ? (
        <AccountsPick
          account={account}
          mine={mine}
          name={`${id}-account`}
          provider={row.provider}
          signin={signin}
        />
      ) : null}
    </section>
  );
}

const detailsPane =
  "beside:h-[368px] border-menu-line stacked:h-[min(440px,52svh)] stacked:flex-none stacked:border-t stacked:border-l-0 flex h-[304px] min-w-0 flex-1 flex-col gap-1 overflow-y-auto overscroll-contain border-l px-4 py-3.5 *:shrink-0";

// Add model's details: what it does, in a model's place.
function AddDetails({
  row,
  ref,
}: {
  row: Row;
  ref: React.Ref<HTMLDivElement>;
}) {
  return (
    <section aria-label="Add model details" className={detailsPane} ref={ref}>
      <ModelAbout
        note={`One ${providerName[row.provider] ?? row.provider} doesn't list yet, by its id. It's listed here from then on.`}
        row={row}
      />
    </section>
  );
}

// The model's name, its agent and provider, and what it's for (or `note`: why there is no model to pick).
function ModelAbout({ row, note }: { row: Row; note?: string }) {
  return (
    <>
      <p
        className="text-menu-hot line-clamp-2 text-[14px] leading-5 font-medium [overflow-wrap:anywhere]"
        title={row.name}
      >
        {row.name}
      </p>
      <p className="text-muted flex items-center gap-1.5 text-[12px]">
        <Mark className="size-3" provider={row.provider} />
        {providerName[row.provider] ?? row.provider}
        {row.model?.provider ? (
          <>
            <span aria-hidden>·</span>
            {row.model.provider}
          </>
        ) : null}
      </p>
      {(note ?? row.model?.detail) ? (
        <p className="text-menu-text mt-1.5 line-clamp-3 text-[13px] leading-[18px] text-pretty">
          {note ?? row.model?.detail}
        </p>
      ) : null}
      {row.model?.context ? (
        <p className="text-muted text-[12px]">{row.model.context}</p>
      ) : null}
    </>
  );
}

// The model's effort levels, the one it runs at checked. `name`: the radio group's.
function EffortPick({
  levels,
  level,
  name,
  pick,
}: {
  levels: ReturnType<typeof levelsOf>;
  level?: string | null;
  name: string;
  pick: (level: string) => void;
}) {
  return (
    <div className="mt-1.5 flex flex-col gap-1.5">
      <span aria-hidden className="text-menu-text text-[13px]">
        Effort
      </span>
      <div
        aria-label="Effort"
        className="bg-menu-hover flex rounded-lg p-0.5"
        role="radiogroup"
      >
        {levels.map((l) => (
          <EffortOption
            key={l.id}
            l={l}
            level={level}
            name={name}
            pick={pick}
          />
        ))}
      </div>
    </div>
  );
}

function EffortOption({
  l,
  level,
  name,
  pick,
}: {
  l: ReturnType<typeof levelsOf>[number];
  level?: string | null;
  name: string;
  pick: (level: string) => void;
}) {
  const change = useCallback(() => pick(l.id), [pick, l.id]);
  return (
    <label
      className={`${radio} text-muted hover:text-menu-hot has-checked:bg-menu has-checked:text-menu-hot flex h-6 flex-auto items-center justify-center rounded-md px-1.5 text-[12px] whitespace-nowrap transition-colors duration-150 has-checked:shadow-[0_0_0_0.5px_var(--menu-stroke),0_1px_2px_rgb(0_0_0/0.08)] pointer-coarse:h-11 pointer-coarse:text-[14px]`}
      title={l.detail}
    >
      <input
        aria-label={effortName(l.id, l.name)}
        checked={l.id === level}
        className="sr-only"
        name={name}
        onChange={change}
        type="radio"
      />
      {l.id === "xhigh" ? "XHigh" : l.name}
    </label>
  );
}

// The stronger models it can consult mid-turn, or none.
function AdvisorPick({
  advisors,
  advised,
  name,
  pick,
}: {
  advisors: ReturnType<typeof advisorsOf>;
  advised: string;
  name: string;
  pick: (advisor: string) => void;
}) {
  return (
    <div className="mt-2.5 flex flex-col gap-1.5">
      <span aria-hidden className="text-menu-text text-[13px]">
        Advisor
      </span>
      <div
        aria-label="Advisor"
        className="bg-menu-hover flex rounded-lg p-0.5"
        role="radiogroup"
        title="A stronger model it consults mid-turn"
      >
        {[{ id: "", name: "None" }, ...advisors].map((a) => (
          <AdvisorOption
            advised={advised}
            id={a.id}
            key={a.id}
            label={a.name}
            name={name}
            pick={pick}
          />
        ))}
      </div>
    </div>
  );
}

function AdvisorOption({
  id,
  label,
  advised,
  name,
  pick,
}: {
  id: string;
  label: string;
  advised: string;
  name: string;
  pick: (advisor: string) => void;
}) {
  const change = useCallback(() => pick(id), [pick, id]);
  return (
    <label
      className={`${radio} text-muted hover:text-menu-hot has-checked:bg-menu has-checked:text-menu-hot flex h-6 flex-auto items-center justify-center rounded-md px-1.5 text-[12px] whitespace-nowrap transition-colors duration-150 has-checked:shadow-[0_0_0_0.5px_var(--menu-stroke),0_1px_2px_rgb(0_0_0/0.08)] pointer-coarse:h-11 pointer-coarse:text-[14px]`}
    >
      <input
        checked={id === advised}
        className="sr-only"
        name={name}
        onChange={change}
        type="radio"
      />
      {label}
    </label>
  );
}

// The agent's accounts, the one it runs on checked: off during a turn.
function AccountsPick({
  mine,
  signin,
  account,
  name,
  provider,
}: {
  mine: SignIn[];
  signin: string | null;
  account: AccountPick;
  name: string;
  provider: Row["provider"];
}) {
  return (
    <div className="mt-2.5 flex flex-col gap-1">
      <span aria-hidden className="text-menu-text text-[13px]">
        Account
      </span>
      <div
        aria-disabled={account.busy || undefined}
        aria-label={
          account.busy ? "Account, off until its turn ends" : "Account"
        }
        className="flex flex-col"
        role="radiogroup"
        title={account.busy ? "Stop its turn to change the account" : undefined}
      >
        {mine.map((a) => (
          <AccountOption
            a={a}
            busy={account.busy}
            key={a.id}
            name={name}
            onChange={account.onChange}
            provider={provider}
            signin={signin}
          />
        ))}
      </div>
    </div>
  );
}

function AccountOption({
  a,
  signin,
  busy,
  name,
  provider,
  onChange,
}: {
  a: SignIn;
  signin: string | null;
  busy: AccountPick["busy"];
  name: string;
  provider: Row["provider"];
  onChange: AccountPick["onChange"];
}) {
  const change = useCallback(
    () => onChange(a.id, provider),
    [onChange, a.id, provider]
  );
  return (
    <label
      className={`${radio} text-menu-text not-has-disabled:hover:bg-menu-hover -mx-2 flex h-8 items-center gap-2 rounded-lg px-2 text-left text-[13px] transition-colors duration-150 has-disabled:opacity-50 pointer-coarse:h-11 pointer-coarse:text-[14px]`}
    >
      <input
        checked={a.id === signin}
        className="sr-only"
        disabled={busy}
        name={name}
        onChange={change}
        type="radio"
      />
      <span className="min-w-0 flex-1 truncate">
        {a.label}
        {a.plan ? (
          <span className="text-muted capitalize"> · {a.plan}</span>
        ) : null}
      </span>
      {a.id === signin && (
        <Icon className="text-menu-icon size-3.5" name="check" />
      )}
    </label>
  );
}

// The Mac's names for the levels: "xhigh" reads Extra high.
const effortName = (id: string, name: string) =>
  id === "xhigh" ? "Extra high" : name;

// As the Mac's selector aims (Selector.swift `aim`): a pointer heading for the details pane crosses rows on its way, and
// those don't take the details from the row it left. A highlight while it heads there waits; one where it rests, or
// heading elsewhere, shows at once.
function useAim() {
  const pane = useRef<HTMLDivElement | null>(null);
  const last = useRef<{ x: number; y: number } | null>(null);
  const heading = useRef<boolean>(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  // Only refs inside: one object for the picker's life, so the handlers made over it keep theirs.
  return useMemo(
    () => ({
      pane,
      move(e: React.PointerEvent) {
        const box = pane.current?.getBoundingClientRect();
        const from = last.current;
        last.current = { x: e.clientX, y: e.clientY };
        if (!(box && from)) {
          heading.current = false;
          return;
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
    }),
    []
  );
}

interface Point {
  x: number;
  y: number;
}
function inside(x: number, y: number, a: Point, b: Point, c: Point) {
  const side = (p: Point, q: Point) =>
    (q.x - p.x) * (y - p.y) - (q.y - p.y) * (x - p.x);
  const [d1, d2, d3] = [side(a, b), side(b, c), side(c, a)];
  return !((d1 < 0 || d2 < 0 || d3 < 0) && (d1 > 0 || d2 > 0 || d3 > 0));
}

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  advisorsFor,
  capital,
  listed,
  type Model,
  modelName,
  providerName,
  readable,
  rowOf,
  withAdded,
} from "../lib/models";
import { asking, type Provider, useZero, zero } from "../lib/zero";
import { Mark } from "./mark";
import { Icon } from "./ui/icon";
import { pill } from "./ui/look";
import { Skeleton, useRead } from "./ui/skeleton";

// What a task runs as, in one pick: the model (each agent's under its name, searched by name or agent), and beside the
// one highlighted its details and configuration: its effort, and the account its agent runs as. As the Mac's selector:
// one card, the details following the highlighted row, a pick that opens at once.

// A model as the list shows it; `id` null is the agent's own default (an agent whose list is empty or not in yet).
// After the model's name: its advisor, else its effort.
function chipTail(
  advising: string | null | undefined,
  effort: string | null | undefined
) {
  if (advising) {
    return ` + ${capital(advising)}`;
  }
  // OpenCode's "default" is the model's own: nothing to say.
  if (!effort || effort === "default") {
    return "";
  }
  return ` · ${effort === "xhigh" ? "XHigh" : capital(effort)}`;
}

export interface Row {
  // The group's last row: Add model, a model its agent doesn't list yet (the Agents page's step).
  add?: boolean;
  id: string | null;
  key: string;
  model?: Model;
  name: string;
  provider: Provider;
}
export interface Group {
  items: Row[];
  provider: Provider;
  value: string;
}

export interface AccountPick {
  // During a turn: shown, but off (zerod takes another account between turns only).
  busy?: boolean;
  // With the agent it is an account of: the highlighted model's.
  onChange: (id: string, provider: Provider) => void;
  // New task's: the account kept for another agent than the current one.
  others?: (provider: Provider) => string | null;
  signin?: string | null;
}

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
  // With the models the user added on the Agents page, which zerod keeps in its settings.
  const added = useZero((s) => s.settings?.models);
  const models = (p: Provider) => withAdded(p, lists[p] ?? [], added);
  const ready = useZero((s) => s.status === "ready");
  // OpenCode's models are its account's: the one this task (or New task) runs as.
  const signin = account?.signin;
  const others = account?.others;
  // Asked here once ready: until then, and while the list is out, the chip holds a placeholder, not the agent's name.
  const asked = useRef<boolean>(false);
  const read = useRead();
  const loading =
    !read ||
    lists[provider] === asking ||
    (lists[provider] === undefined && !asked.current);
  // By their names: a list made again each draw with the same agents asks nothing again.
  const agents = providers.join(" ");
  useEffect(() => {
    if (!ready) {
      return;
    }
    asked.current = true;
    for (const p of agents.split(" ") as Provider[]) {
      zero.models(p, p === provider ? signin : others?.(p));
    }
    if (!zero.state.settings) {
      zero.loadSettings().catch(() => undefined);
    }
  }, [agents, ready, provider, signin, others]);
  // The accounts, asked again each time it shows (one may have been added meanwhile).
  const accountable = !!account;
  useEffect(() => {
    if (ready && accountable) {
      zero.signIns().catch(() => undefined);
    }
  }, [ready, accountable]);

  const groups: Group[] = providers.map((p) => {
    const list = listed(models(p));
    const items: Row[] = list.length
      ? list.map((m) => ({
          key: key(p, m.id),
          provider: p,
          id: m.id,
          name: m.name,
          model: m,
        }))
      : [
          {
            key: key(p, ""),
            provider: p,
            id: null,
            name: providerName[p] ?? p,
          },
        ];
    return { value: providerName[p] ?? p, provider: p, items };
  });
  const chosen = rowOf(
    listed(models(provider)),
    model === "default" ? null : model
  );
  const currentKey = key(provider, chosen?.id ?? model ?? "");
  // A model not in the list (one Claude Code reported, say) is shown by its name, and listed with the others.
  let current = groups
    .flatMap((g) => g.items)
    .find((r) => r.key === currentKey);
  if (!current) {
    current = {
      key: currentKey,
      provider,
      id: model ?? null,
      name: modelName(provider, models(provider), model),
    };
    groups.find((g) => g.provider === provider)?.items.push(current);
  }
  // Last in each agent's list, after the model in use.
  for (const g of groups) {
    g.items.push({
      key: key(g.provider, "\u0000add"),
      provider: g.provider,
      id: null,
      name: "Add model",
      add: true,
    });
  }

  const [open, setOpen] = useState(false);

  // current.key is currentKey, found by it or made with it.
  const pickRow = useCallback(
    (row: Row, level?: string) => {
      if (row.key === currentKey) {
        return level && onEffort(level);
      }
      onModel(row.provider, row.id, level);
    },
    [currentKey, onEffort, onModel]
  );
  const pickAdvisor = useMemo(
    () =>
      onAdvisor &&
      ((row: Row, picked: string) => {
        if (row.key !== currentKey) {
          onModel(row.provider, row.id);
        }
        onAdvisor(picked);
      }),
    [currentKey, onAdvisor, onModel]
  );
  const advising = advisorOf(current, advisor);
  // With more than one account for this agent, the one it runs as is named on the chip: a switch never goes unseen.
  const runsAs = useZero((s) => {
    if (!account) {
      return null;
    }
    const mine =
      s.accounts?.signins.filter(
        (a) => a.cli === current.provider && !a.pending
      ) ?? [];
    const id = account.signin ?? s.accounts?.defaults[current.provider];
    return mine.length > 1
      ? (mine.find((a) => a.id === id)?.label ?? null)
      : null;
  });

  const trigger = {
    "aria-label": pending ? "Model, from the next turn" : "Model",
    title: pending ? "From the next turn" : undefined,
    className: `${pill} text-ink! max-md:min-w-18 max-md:shrink! max-md:px-2`,
  };
  const face = (
    <>
      <Mark provider={current.provider} />
      {loading ? (
        <Skeleton
          className="min-w-0"
          data={null}
          label="Loading the models"
          sample="Opus 5.5"
        >
          {(name) => <span className="truncate">{name}</span>}
        </Skeleton>
      ) : (
        // As the Mac's chip: "Opus 5.5 · High", or advised "Opus 5.5 + Fable" (its effort then in the selector alone).
        <span className="truncate">
          {chip(current) + chipTail(advising, effort)}
        </span>
      )}
      {runsAs ? (
        <span
          className="text-muted max-w-[24ch] truncate max-md:hidden"
          title={runsAs}
        >
          · {runsAs}
        </span>
      ) : null}
      {/* Kept for the next turn: the Mac's clock after the words. */}
      {pending ? (
        <Icon className="text-muted size-[11px]!" name="clock" />
      ) : null}
      <Icon
        className="size-3.5 max-md:in-data-picks:hidden"
        name="chevron-down"
      />
    </>
  );
  // Until the list's code is in (asked for once the first screen is drawn), the same button; a click before it opens
  // the list as it comes.
  const Picker = usePicker();
  const openEarly = useCallback(() => {
    setOpen(true);
    loadPicker();
  }, []);
  if (!Picker) {
    return (
      <button type="button" {...trigger} onClick={openEarly}>
        {face}
      </button>
    );
  }
  return (
    <Picker
      account={account}
      advising={advising}
      current={current}
      currentKey={currentKey}
      effort={effort}
      groups={groups}
      off={off}
      open={open}
      pickAdvisor={pickAdvisor}
      pickRow={pickRow}
      setOpen={setOpen}
      trigger={trigger}
    >
      {face}
    </Picker>
  );
}

// The list, its search and the details pane: model-picker.tsx, loaded once the first screen is drawn (it isn't on it).
let Picker: typeof import("./model-picker").Picker | null = null;
let picker: Promise<void> | null = null;
const loadPicker = () => {
  picker ??= import("./model-picker").then((m) => {
    ({ Picker } = m);
  });
  return picker;
};
function usePicker() {
  const [, loaded] = useState(false);
  useEffect(() => {
    if (!Picker) {
      loadPicker().then(() => loaded(true));
    }
  }, []);
  return Picker;
}

// A Claude model's advisors, by the model an alias runs; another agent's model has none.
export const advisorsOf = (row: Row) =>
  row.provider === "claude" ? advisorsFor(row.model?.resolved ?? row.id) : [];
// The advisor in use: one the current model can have, else none.
const advisorOf = (row: Row, advisor?: string | null) =>
  advisor && advisorsOf(row).some((a) => a.id === advisor) ? advisor : "";

const key = (provider: Provider, model: string) => `${provider}\t${model}`;

// The button's name, as the Mac's chip: the model an alias runs ("Default (recommended)" reads "Opus 5.5").
const chip = (row: Row) =>
  row.model?.resolved ? readable(row.model.resolved) : row.name;

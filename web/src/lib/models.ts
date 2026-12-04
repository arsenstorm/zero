// What each agent offers to run as, from zerod's lists (PROTOCOL.md, New task's pickers), and how a task's model is named
// (ZeroCore's ModelNames and ClaudeModels).
import type { Provider } from "./zero";

const WORD_BREAKS = /[-_\s]+/u;
const SHORT_LOWER = /^[a-z]{1,3}$/u;
const LOWER_WORD = /^[a-z]+$/u;
const LEADING_DIGIT = /^\d/u;
const UPPER_WORD = /^[A-Z]+$/u;

// What the lists give, and only that (PROTOCOL.md, New task's pickers). No list gives a model's context size: `context`
// is said only where the id itself says it (Claude's "[1m]"), as the Mac does.
// A level's `detail`: Codex's line for it.
export interface Level {
  detail?: string;
  id: string;
  name: string;
}
export interface Model {
  // "1M tokens" for a Claude model whose id says [1m].
  context?: string;
  defaultLevel?: string;
  // Claude Code's `description` ("For complex work"), Codex's `detail`.
  detail?: string;
  id: string;
  levels: Level[];
  name: string;
  // Claude: Claude Code listed no effort levels for it (Haiku's empty list). Its `levels` are still Claude's five, as
  // PROTOCOL.md says; the Mac shows none for it.
  noEffort?: true;
  // OpenCode: the provider before the model's slash ("opencode-go").
  provider?: string;
  // Claude: the model an alias runs now (Claude Code's `resolvedModel`, "claude-opus-5-5"), when it says.
  resolved?: string;
}

// A model as each list gives it: Claude Code's `initialize` (zerod's claudeModels, passed through), Codex's cache
// (agent_models.rs codex) and `opencode models` (agent_models.rs opencode).
export interface ClaudeListed {
  description?: string;
  displayName?: string;
  resolvedModel?: string;
  supportedEffortLevels?: string[];
  value: string;
}
export interface CodexListed {
  defaultLevel?: string;
  detail?: string;
  id: string;
  levels?: Level[];
  name: string;
}
export interface OpenCodeListed {
  id: string;
  name: string;
  provider: string;
}
// Full: as the user's own terminal, no limits at all; only the user grants it, never an agent (zerod).
export type Permissions = "auto" | "unrestricted" | "full";

export const providerName: Record<string, string> = {
  claude: "Claude Code",
  codex: "Codex",
  opencode: "OpenCode",
};

// Claude's effort levels when Claude Code gives none for a model (PROTOCOL.md), or for a model not in its list.
const claudeLevels = ["low", "medium", "high", "xhigh", "max"];

// Claude Code's /model list (`claudeModels`), Codex's and OpenCode's (`agentModels`), as one shape. A Claude model
// that gives no effort levels takes Claude's five (PROTOCOL.md).
export function catalogue(provider: Provider, list: unknown): Model[] {
  if (!Array.isArray(list)) {
    return [];
  }
  if (provider === "claude") {
    return (list as ClaudeListed[]).map((m) =>
      defined({
        id: m.value,
        name: m.displayName ?? readable(m.value),
        levels: levels(
          m.supportedEffortLevels?.length
            ? m.supportedEffortLevels
            : claudeLevels
        ),
        noEffort: m.supportedEffortLevels?.length === 0 ? true : undefined,
        detail: m.description,
        resolved: m.resolvedModel,
        context: (m.resolvedModel ?? m.value).endsWith("[1m]")
          ? "1M tokens"
          : undefined,
      })
    );
  }
  const opencode = provider === "opencode";
  return (list as (CodexListed & Partial<OpenCodeListed>)[]).map((m) =>
    defined({
      id: m.id,
      name: m.name,
      levels: m.levels ?? (opencode ? openCodeLevels : []),
      defaultLevel: m.defaultLevel ?? (opencode ? "default" : undefined),
      detail: m.detail,
      provider: m.provider,
    })
  );
}

// Without the fields a list didn't give.
const defined = (model: Model): Model =>
  Object.fromEntries(
    Object.entries(model).filter(([, v]) => v !== undefined)
  ) as Model;

// The row a task's model is, by its id; a Claude model reported by its full id ("claude-opus-5-5") is the row of the
// same name. None picked, the agent's first.
export function rowOf(models: Model[], model?: string | null) {
  if (!model) {
    return models[0];
  }
  return (
    models.find((m) => m.id === model) ??
    models.find(
      (m) => !m.id.startsWith("claude-") && m.name === readable(model)
    )
  );
}

// A model's effort levels: its row's, else Claude's for a Claude model the list doesn't have.
export function levelsOf(
  provider: Provider,
  models: Model[],
  model?: string | null
): Level[] {
  return (
    rowOf(models, model)?.levels ??
    (provider === "claude" ? levels(claudeLevels) : [])
  );
}
const levels = (ids: string[]) => ids.map((id) => ({ id, name: capital(id) }));

// zerod's words (seatbelt.rs NO_OPENCODE_KEY) for OpenCode with no key: its list then comes back empty.
export const NO_OPENCODE_KEY =
  "This task needs an OpenCode key: Settings › Agents › Add account › OpenCode";
/** Whether an agent's list, once in (`waiting` while it's asked), says OpenCode has no key to run with. */
export const needsKey = (
  provider: Provider,
  list: Model[] | undefined,
  waiting: boolean
) => provider === "opencode" && !waiting && list?.length === 0;
// OpenCode's efforts, for every model its list gives (it names none): "default" is the model's own (zerod's switch).
const openCodeLevels: Level[] = [
  { id: "default", name: "Default" },
  { id: "low", name: "Low" },
  { id: "medium", name: "Medium" },
  { id: "high", name: "High" },
];

export function modelName(
  provider: Provider,
  models: Model[],
  model?: string | null
) {
  return (
    rowOf(models, model)?.name ??
    (model ? readable(model) : (providerName[provider] ?? provider))
  );
}

// A CLI's list with the models the user added in Zero (settings' `models`, ZeroCore's CustomModels.adding): after its
// own, Claude's with Claude's levels; one the CLI lists itself isn't added twice.
export function withAdded(
  provider: Provider,
  own: Model[],
  added: { cli: Provider; id: string; name: string }[] = []
): Model[] {
  const extra = added
    .filter((m) => m.cli === provider && !own.some((o) => o.id === m.id))
    .map((m) => ({
      id: m.id,
      name: m.name,
      detail: `Added in Zero · ${m.id}`,
      levels: provider === "claude" ? levels(claudeLevels) : [],
      ...(provider === "claude" && { defaultLevel: "high" }),
    }));
  return extra.length ? [...own, ...extra] : own;
}

// "claude-opus-5-5" → "Opus 5.5", "opencode-go/glm-5.3" → "glm-5.3": what a model id says, readably.
export function readable(id: string) {
  let rest = id.slice(id.lastIndexOf("/") + 1);
  const long = rest.endsWith("[1m]");
  if (long) {
    rest = rest.slice(0, -4);
  }
  const parts = rest.split("-");
  if (
    parts[0] !== "claude" ||
    parts.length < 3 ||
    Number.isNaN(Number(parts[2]))
  ) {
    return rest;
  }
  const version =
    parts.length > 3 && !Number.isNaN(Number(parts[3]))
      ? `${parts[2]}.${parts[3]}`
      : parts[2];
  return `${capital(parts[1])} ${version}${long ? " (1M)" : ""}`;
}

// A lower-case word capitalized; anything else (a version, initials) as it is.
const wordOf = (part: string) => (LOWER_WORD.test(part) ? capital(part) : part);

// A name for a model added by its id, until the user types one: "gpt-5.5-codex" → "GPT-5.5 Codex", Claude's as `readable`.
export function guessName(id: string) {
  const rest = id.slice(id.lastIndexOf("/") + 1);
  const said = readable(id);
  if (said !== rest) {
    return said;
  }
  return rest
    .split(WORD_BREAKS)
    .filter(Boolean)
    .reduce((name, part, i) => {
      // A short first word is a family's initials (gpt, glm), and its version hangs on it by a hyphen.
      const word =
        i === 0 && SHORT_LOWER.test(part) ? part.toUpperCase() : wordOf(part);
      const hyphen =
        i === 1 && LEADING_DIGIT.test(part) && UPPER_WORD.test(name);
      const gap = hyphen ? "-" : " ";
      return name + (name ? gap : "") + word;
    }, "");
}

// The models a Claude model may consult mid-turn (`--advisor`, ZeroCore's ClaudeModels.advisors): Fable, Opus, Sonnet,
// none weaker than itself. A model of another family, or none named, has none.
export function advisorsFor(model?: string | null): Level[] {
  const ranks: Record<string, number> = {
    mythos: 0,
    fable: 0,
    opus: 1,
    sonnet: 2,
    haiku: 3,
  };
  const lower = (model ?? "").toLowerCase();
  const rank = Object.entries(ranks).find(([family]) =>
    lower.includes(family)
  )?.[1];
  if (rank === undefined) {
    return [];
  }
  return ["fable", "opus", "sonnet"]
    .filter((a) => ranks[a] <= rank)
    .map((id) => ({ id, name: capital(id) }));
}

export const capital = (word: string) =>
  word.charAt(0).toUpperCase() + word.slice(1);

// Claude Code's "Default (recommended)" isn't a row of its own, as on the Mac: its aliases are, the one it runs first
// (none picked is the default, so that row reads as picked).
export function listed(models: Model[]) {
  const fallback = models.find((m) => m.id === "default");
  if (!fallback || models.length < 2) {
    return models;
  }
  const rest = models.filter((m) => m !== fallback);
  const runs = rest.findIndex(
    (m) => m.resolved && m.resolved === fallback.resolved
  );
  return runs > 0 ? [rest[runs], ...rest.filter((_, i) => i !== runs)] : rest;
}

// The advisor a new task starts with: the one picked, if the model the chip shows can have it (ZeroCore's startAdvisor).
export function startAdvisor(
  provider: Provider,
  models: Model[],
  model: string | null | undefined,
  advisor: string
) {
  if (provider !== "claude" || !advisor) {
    return;
  }
  const shown = rowOf(listed(models), model === "default" ? null : model);
  return advisorsFor(shown?.resolved ?? shown?.id ?? model).some(
    (a) => a.id === advisor
  )
    ? advisor
    : undefined;
}

// What the model selector puts in a new task's start request: the model, an effort only the model has (else the
// agent takes its own) and the advisor startAdvisor keeps.
export function startOptions(
  provider: Provider,
  models: Model[],
  model: string | null | undefined,
  effort: string | null | undefined,
  advisor: string
) {
  return {
    model: model ?? undefined,
    effort:
      effort && levelsOf(provider, models, model).some((l) => l.id === effort)
        ? effort
        : undefined,
    advisor: startAdvisor(provider, models, model, advisor),
  };
}

// The folder a new task starts in: the project kept from last time; none (a new folder in ~/Zero) once zerod's list is
// read and it isn't there. Before the list is read the kept one is trusted (the lead, 2026-12-04): a message sent at
// once starts where the last one did, and zerod refuses a folder it doesn't have.
export const startFolder = (
  kept: string | null,
  projects: { path: string }[] | undefined
) =>
  kept && (!projects || projects.some((p) => p.path === kept))
    ? kept
    : undefined;

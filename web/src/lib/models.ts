// What each agent offers to run as, from zerod's lists (PROTOCOL.md, New task's pickers), and how a task's model is named
// (ZeroCore's ModelNames and ClaudeModels).
import type { Provider } from "./zero";

// What the lists give, and only that (PROTOCOL.md, New task's pickers). No list gives a model's context size: `context`
// is said only where the id itself says it (Claude's "[1m]"), as the Mac does.
// A level's `detail`: Codex's line for it.
export type Level = { id: string; name: string; detail?: string };
export type Model = {
  id: string;
  name: string;
  levels: Level[];
  defaultLevel?: string;
  // Claude Code's `description` ("For complex work"), Codex's `detail`.
  detail?: string;
  // Claude: the model an alias runs now (Claude Code's `resolvedModel`, "claude-opus-5-5"), when it says.
  resolved?: string;
  // "1M tokens" for a Claude model whose id says [1m].
  context?: string;
  // OpenCode: the provider before the model's slash ("opencode-go").
  provider?: string;
  // Claude: Claude Code listed no effort levels for it (Haiku's empty list). Its `levels` are still Claude's five, as
  // PROTOCOL.md says; the Mac shows none for it.
  noEffort?: true;
};

// A model as each list gives it: Claude Code's `initialize` (zerod's claudeModels, passed through), Codex's cache
// (agent_models.rs codex) and `opencode models` (agent_models.rs opencode).
export type ClaudeListed = { value: string; resolvedModel?: string; displayName?: string; description?: string; supportedEffortLevels?: string[] };
export type CodexListed = { id: string; name: string; detail?: string; levels?: Level[]; defaultLevel?: string };
export type OpenCodeListed = { id: string; name: string; provider: string };
export type Permissions = "auto" | "unrestricted";

export const providerName: Record<string, string> = { claude: "Claude Code", codex: "Codex", opencode: "OpenCode" };

// Claude's effort levels when Claude Code gives none for a model (PROTOCOL.md), or for a model not in its list.
const claudeLevels = ["low", "medium", "high", "xhigh", "max"];

// Claude Code's /model list (`claudeModels`), Codex's and OpenCode's (`agentModels`), as one shape. A Claude model
// that gives no effort levels takes Claude's five (PROTOCOL.md).
export function catalogue(provider: Provider, list: unknown): Model[] {
  if (!Array.isArray(list)) return [];
  if (provider === "claude")
    return (list as ClaudeListed[]).map((m) => {
      return defined({
        id: m.value,
        name: m.displayName ?? readable(m.value),
        levels: levels(m.supportedEffortLevels?.length ? m.supportedEffortLevels : claudeLevels),
        noEffort: m.supportedEffortLevels?.length === 0 ? true : undefined,
        detail: m.description,
        resolved: m.resolvedModel,
        context: (m.resolvedModel ?? m.value).endsWith("[1m]") ? "1M tokens" : undefined,
      });
    });
  return (list as (CodexListed & Partial<OpenCodeListed>)[]).map((m) =>
    defined({ id: m.id, name: m.name, levels: m.levels ?? [], defaultLevel: m.defaultLevel, detail: m.detail, provider: m.provider }),
  );
}

// Without the fields a list didn't give.
const defined = (model: Model): Model => Object.fromEntries(Object.entries(model).filter(([, v]) => v !== undefined)) as Model;

// The row a task's model is, by its id; a Claude model reported by its full id ("claude-opus-5-5") is the row of the
// same name. None picked, the agent's first.
export function rowOf(models: Model[], model?: string | null) {
  if (!model) return models[0];
  return models.find((m) => m.id === model) ?? models.find((m) => !m.id.startsWith("claude-") && m.name === readable(model));
}

// A model's effort levels: its row's, else Claude's for a Claude model the list doesn't have.
export function levelsOf(provider: Provider, models: Model[], model?: string | null): Level[] {
  return rowOf(models, model)?.levels ?? (provider === "claude" ? levels(claudeLevels) : []);
}
const levels = (ids: string[]) => ids.map((id) => ({ id, name: capital(id) }));

export function modelName(provider: Provider, models: Model[], model?: string | null) {
  return rowOf(models, model)?.name ?? (model ? readable(model) : (providerName[provider] ?? provider));
}

// "claude-opus-5-5" → "Opus 5.5", "opencode-go/glm-5.3" → "glm-5.3": what a model id says, readably.
export function readable(id: string) {
  let rest = id.slice(id.lastIndexOf("/") + 1);
  const long = rest.endsWith("[1m]");
  if (long) rest = rest.slice(0, -4);
  const parts = rest.split("-");
  if (parts[0] !== "claude" || parts.length < 3 || Number.isNaN(Number(parts[2]))) return rest;
  const version = parts.length > 3 && !Number.isNaN(Number(parts[3])) ? `${parts[2]}.${parts[3]}` : parts[2];
  return `${capital(parts[1])} ${version}${long ? " (1M)" : ""}`;
}

export const capital = (word: string) => word.charAt(0).toUpperCase() + word.slice(1);

// What each agent offers to run as, from zerod's lists (PROTOCOL.md, New task's pickers), and how a task's model is named
// (ZeroCore's ModelNames and ClaudeModels).
import type { Provider } from "./zero";

export type Level = { id: string; name: string };
export type Model = { id: string; name: string; levels: Level[]; defaultLevel?: string };
export type Permissions = "auto" | "unrestricted";

export const providerName: Record<string, string> = { claude: "Claude Code", codex: "Codex", opencode: "OpenCode" };

// Claude's effort levels when Claude Code gives none for a model (PROTOCOL.md), or for a model not in its list.
const claudeLevels = ["low", "medium", "high", "xhigh", "max"];

// Claude Code's /model list (`claudeModels`), Codex's and OpenCode's (`agentModels`), as one shape.
export function catalogue(provider: Provider, list: unknown): Model[] {
  if (!Array.isArray(list)) return [];
  if (provider === "claude")
    return list.map((m) => ({ id: m.value, name: m.displayName, levels: levels(m.supportedEffortLevels?.length ? m.supportedEffortLevels : claudeLevels) }));
  return list.map((m) => ({ id: m.id, name: m.name, levels: m.levels ?? [], defaultLevel: m.defaultLevel }));
}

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

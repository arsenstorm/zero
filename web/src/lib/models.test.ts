import { expect, test } from "bun:test";
import {
  advisorsFor,
  catalogue,
  guessName,
  levelsOf,
  modelName,
  NO_OPENCODE_KEY,
  needsKey,
  readable,
  startAdvisor,
  startFolder,
  startOptions,
  withAdded,
} from "./models";

const claude = catalogue("claude", [
  {
    value: "default",
    displayName: "Default (recommended)",
    supportedEffortLevels: ["low", "high"],
  },
  {
    value: "opus",
    displayName: "Opus 5.5",
    supportedEffortLevels: ["low", "max"],
  },
]);

test("a model id read as its name", () => {
  expect(readable("claude-opus-5-5")).toBe("Opus 5.5");
  expect(readable("claude-fable-5-1[1m]")).toBe("Fable 5.1 (1M)");
  expect(readable("opencode-go/glm-5.3")).toBe("glm-5.3");
  expect(readable("fake")).toBe("fake");
});

test("a task's model named from its agent's list", () => {
  expect(claude[1]).toEqual({
    id: "opus",
    name: "Opus 5.5",
    levels: [
      { id: "low", name: "Low" },
      { id: "max", name: "Max" },
    ],
  });
  expect(modelName("claude", claude, "opus")).toBe("Opus 5.5");
  // Claude Code reports the full id once it runs: the row of the same name.
  expect(modelName("claude", claude, "claude-opus-5-5")).toBe("Opus 5.5");
  expect(modelName("claude", claude, null)).toBe("Default (recommended)");
  expect(modelName("codex", [], null)).toBe("Codex");
  expect(modelName("codex", [], "gpt-6")).toBe("gpt-6");
});

test("a model's effort levels", () => {
  expect(levelsOf("claude", claude, "opus").map((l) => l.id)).toEqual([
    "low",
    "max",
  ]);
  // One Claude Code gives none for, or one not in the list: Claude's five.
  expect(
    levelsOf(
      "claude",
      catalogue("claude", [{ value: "haiku", displayName: "Haiku" }]),
      "haiku"
    )
  ).toHaveLength(5);
  expect(levelsOf("claude", claude, "fake")).toHaveLength(5);
  expect(levelsOf("opencode", [], "glm")).toEqual([]);
});

test("what each list says of a model, and nothing more", () => {
  const [opus, haiku, long] = catalogue("claude", [
    {
      value: "opus",
      resolvedModel: "claude-opus-5-5",
      displayName: "Opus 5.5",
      description: "For complex work",
      supportedEffortLevels: ["low", "high"],
    },
    {
      value: "haiku",
      displayName: "Haiku 5.5",
      description: "Fastest",
      supportedEffortLevels: [],
    },
    { value: "opus[1m]", description: "Opus with a million tokens" },
  ]);
  expect(opus).toEqual({
    id: "opus",
    name: "Opus 5.5",
    levels: [
      { id: "low", name: "Low" },
      { id: "high", name: "High" },
    ],
    detail: "For complex work",
    resolved: "claude-opus-5-5",
  });
  expect(haiku.noEffort).toBe(true);
  expect(haiku.levels).toHaveLength(5);
  expect(long.name).toBe("opus");
  expect(long.context).toBe("1M tokens");
  const [gpt] = catalogue("codex", [
    {
      id: "gpt-6.1",
      name: "GPT-6.1",
      detail: "Latest",
      levels: [{ id: "low", name: "Low", detail: "Quick" }],
      defaultLevel: "low",
    },
  ]);
  expect(gpt).toEqual({
    id: "gpt-6.1",
    name: "GPT-6.1",
    detail: "Latest",
    levels: [{ id: "low", name: "Low", detail: "Quick" }],
    defaultLevel: "low",
  });
  expect(
    catalogue("opencode", [
      { id: "opencode-go/glm-5.3", name: "glm-5.3", provider: "opencode-go" },
    ])[0]
  ).toEqual({
    id: "opencode-go/glm-5.3",
    name: "glm-5.3",
    levels: ["default", "low", "medium", "high"].map((id) => ({
      id,
      name: id[0].toUpperCase() + id.slice(1),
    })),
    defaultLevel: "default",
    provider: "opencode-go",
  });
});

// OpenCode's list is empty with no key (zerod's NO_OPENCODE_KEY): said once in; never while asked, nor for another agent.
test("an empty OpenCode list says it needs a key, once it's in", () => {
  expect(needsKey("opencode", [], false)).toBe(true);
  expect(needsKey("opencode", [], true)).toBe(false);
  expect(needsKey("opencode", undefined, false)).toBe(false);
  expect(
    needsKey(
      "opencode",
      catalogue("opencode", [{ id: "a/b", name: "b" }]),
      false
    )
  ).toBe(false);
  expect(needsKey("codex", [], false)).toBe(false);
  expect(NO_OPENCODE_KEY).toBe(
    "This task needs an OpenCode key: Settings › Agents › Add account › OpenCode"
  );
});

test("a Claude model's advisors: none weaker than itself, none for another family", () => {
  const names = (m?: string | null) => advisorsFor(m).map((a) => a.name);
  expect(names("claude-opus-5-5")).toEqual(["Fable", "Opus"]);
  expect(names("sonnet")).toEqual(["Fable", "Opus", "Sonnet"]);
  expect(names("claude-haiku-5-5")).toEqual(["Fable", "Opus", "Sonnet"]);
  expect(names("claude-fable-5-2")).toEqual(["Fable"]);
  expect(names("gpt-6.1")).toEqual([]);
  expect(names(null)).toEqual([]);
});

test("a new task starts with the advisor only when the chip's model can have it", () => {
  const list = catalogue("claude", [
    {
      value: "default",
      displayName: "Default (recommended)",
      description: "Opus 5.5",
    },
    { value: "opus", displayName: "Opus 5.5" },
    { value: "sonnet", displayName: "Sonnet 5.5" },
    { value: "haiku", displayName: "Haiku 5.5" },
  ]);
  expect(startAdvisor("claude", list, null, "fable")).toBe("fable");
  expect(startAdvisor("claude", list, "default", "fable")).toBe("fable");
  expect(startAdvisor("claude", list, "haiku", "sonnet")).toBe("sonnet");
  expect(startAdvisor("claude", list, "sonnet", "opus")).toBe("opus");
  expect(startAdvisor("claude", list, "opus", "")).toBeUndefined();
  expect(startAdvisor("codex", [], "gpt-6.1", "fable")).toBeUndefined();
});

test("the selector's state goes into the start request: model, its effort, the advisor", () => {
  const list = catalogue("claude", [
    {
      value: "default",
      displayName: "Default (recommended)",
      description: "Opus 5.5",
    },
    {
      value: "opus",
      displayName: "Opus 5.5",
      supportedEffortLevels: ["low", "high"],
    },
    { value: "haiku", displayName: "Haiku 5.5", supportedEffortLevels: [] },
  ]);
  expect(startOptions("claude", list, null, null, "fable")).toEqual({
    model: undefined,
    effort: undefined,
    advisor: "fable",
  });
  expect(startOptions("claude", list, "opus", "high", "fable")).toEqual({
    model: "opus",
    effort: "high",
    advisor: "fable",
  });
  // Opus can't have a Sonnet advisor: it starts with none.
  expect(
    startOptions("claude", list, "opus", "high", "sonnet").advisor
  ).toBeUndefined();
  expect(startOptions("claude", list, "opus", "max", "")).toEqual({
    model: "opus",
    effort: undefined,
    advisor: undefined,
  });
  expect(
    startOptions("codex", [], "gpt-6.1", null, "fable").advisor
  ).toBeUndefined();
});

test("the user's added models follow the CLI's own, once, with Claude's levels", () => {
  const own = catalogue("claude", [{ value: "opus", displayName: "Opus" }]);
  const added = [
    { cli: "claude" as const, id: "claude-mythos-5-2", name: "Mythos 5.2" },
    { cli: "claude" as const, id: "opus", name: "Again" },
    { cli: "codex" as const, id: "gpt-6", name: "GPT-6" },
  ];
  const list = withAdded("claude", own, added);
  expect(list.map((m) => m.name)).toEqual(["Opus", "Mythos 5.2"]);
  expect(list[1]).toMatchObject({
    detail: "Added in Zero · claude-mythos-5-2",
    defaultLevel: "high",
  });
  expect(list[1].levels.map((l) => l.id)).toEqual([
    "low",
    "medium",
    "high",
    "xhigh",
    "max",
  ]);
  expect(withAdded("codex", [], added)).toEqual([
    { id: "gpt-6", name: "GPT-6", detail: "Added in Zero · gpt-6", levels: [] },
  ]);
  expect(withAdded("opencode", own, added)).toBe(own);
});

test("a model's name is guessed from its id", () => {
  expect(guessName("claude-mythos-5-2")).toBe("Mythos 5.2");
  expect(guessName("gpt-5.5-codex")).toBe("GPT-5.5 Codex");
  expect(guessName("opencode-go/glm-5.3")).toBe("GLM-5.3");
  expect(guessName("gemini-3-pro")).toBe("Gemini 3 Pro");
  expect(guessName("o3-mini")).toBe("o3 Mini");
  expect(guessName("opencode/beam 1.1")).toBe("Beam 1.1");
  expect(guessName("")).toBe("");
});

test("a new task starts in the kept project, also before the list of projects is read", () => {
  expect(startFolder("/code/app", [{ path: "/code/app" }])).toBe("/code/app");
  expect(startFolder("/code/gone", [{ path: "/code/app" }])).toBeUndefined();
  expect(startFolder(null, undefined)).toBeUndefined();
  expect(startFolder("/code/app", undefined)).toBe("/code/app");
});

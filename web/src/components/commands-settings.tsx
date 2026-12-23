import {
  type ChangeEvent,
  type FormEvent,
  memo,
  useCallback,
  useRef,
  useState,
} from "react";
import { launches, type RunRule, type RunRules } from "../lib/run-rules";
import { outcome, type SettingsChange } from "../lib/settings";
import { type SettingId, setting } from "../lib/settings-index";
import { useZero, zero } from "../lib/zero";
import { EmptyState } from "./empty-state";
import { Ticked } from "./prose";
import {
  Choice,
  Frame,
  headingText,
  Row,
  Section,
  useSettings,
} from "./settings";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogTitle,
} from "./ui/dialog";
import { Icon } from "./ui/icon";
import {
  button,
  field,
  fieldLabel,
  ghost,
  iconButton,
  primary,
  tag,
} from "./ui/look";
import { Skeleton } from "./ui/skeleton";

// Settings › Commands: the user's rules for agents' commands (run_rules.rs), sent whole to `configure`. Self-contained,
// so it moves as one page when Settings is laid out again.

type Kind = keyof RunRules;
const lists: [Kind, SettingId][] = [
  ["run", "runRules"],
  ["ask", "askRules"],
];
const EVERY = "";
const LAUNCHER =
  "A shell, an interpreter or a launcher runs other programs: Zero always asks about it";
const UNREADABLE = "Zero can't read your rules now. Every command asks.";
const none: RunRules = { ask: [], run: [] };
const SPACES = /\s+/u;

export function CommandsSettings() {
  const { settings, error, change, retry } = useSettings();
  const [adding, setAdding] = useState<Kind | null>(null);
  const opener = useRef<HTMLButtonElement | null>(null);
  const close = useCallback(() => setAdding(null), []);
  return (
    <Frame error={error} retry={retry} title="Commands">
      <p className="text-muted px-1 text-sm text-pretty md:-mt-4 md:px-0">
        An agent's command runs on your Mac after you approve it on a card.
        These rules let some commands run with no card, and keep others on one.
      </p>
      {!retry && (
        <Skeleton data={settings} label="Loading the rules" sample={{}}>
          {(loaded) => {
            // null: zerod can't read its vault; unset: a zerod without rules.
            const rules =
              loaded.runRules === null ? null : (loaded.runRules ?? none);
            return (
              <div className="flex flex-col gap-8">
                {lists.map(([kind, id]) => (
                  <RuleList
                    add={setAdding}
                    id={id}
                    key={kind}
                    kind={kind}
                    opener={opener}
                    rules={rules}
                    save={change}
                  />
                ))}
                {adding && rules ? (
                  <AddRule
                    close={close}
                    kind={adding}
                    opener={opener}
                    rules={rules}
                  />
                ) : null}
                <HowRulesWork />
              </div>
            );
          }}
        </Skeleton>
      )}
    </Frame>
  );
}

// What each list does and where it stops, in the words zerod decides by (run_rules.rs `decide`).
const how = [
  "Run without asking: a command that starts with these words runs with no card.",
  "Always ask: a command with these words in order gets a card, and it wins over Run without asking. `git push` also catches `git --no-pager push` and `/usr/bin/git push`.",
  "A command that chains, pipes or redirects, or that starts a shell or an interpreter (`bash`, `python`, `npx`), always gets a card.",
  "With no rule, Zero's reviewer decides for tasks on Claude Code. Codex and OpenCode tasks always get a card.",
  "The reviewer never allows a build tool or package manager (`make`, `npm`, `cargo`). To run one with no card, add it to Run without asking.",
];
// What the rules and the reviewer can't promise (build-dev/web/review-auto-approve-r6.md, its last list).
const limits = [
  "Zero's reviewer is a model that reads words the task chose. A task can talk it into allowing a command.",
  "Always ask matches words, not what runs. An alias, a script or a tool's own alias can reach the same program.",
  "Run without asking trusts what it runs, in any folder: a script, Makefile or file the task wrote runs too. A `git commit` that a rule runs skips your git hooks.",
  "In a task that started with no repository, git doesn't work inside the task's folder for a command a rule runs.",
  "In Unrestricted, the task can change PATH, its shell's start files and its repository's config. A command you approve can then run the task's own program.",
  "A repository that an earlier task left in a folder is trusted when you start a task there.",
  "The lists of shells, build tools and git words hold what Zero knows of, not everything.",
];
const list = "text-faint flex flex-col gap-2 text-sm leading-5 text-pretty";

function Lines({ lines }: { lines: string[] }) {
  return (
    <ul className={list}>
      {lines.map((line) => (
        <li key={line}>
          <Ticked text={line} />
        </li>
      ))}
    </ul>
  );
}

function HowRulesWork() {
  return (
    <section aria-label="How rules work" className="flex flex-col">
      <h2
        className={`${headingText} border-border mb-3 border-b pb-3 leading-6`}
      >
        How rules work
      </h2>
      <Lines lines={how} />
      <h3 className="text-muted mt-4 mb-2 text-sm font-medium">Limits</h3>
      <Lines lines={limits} />
    </section>
  );
}

function RuleList({
  kind,
  id,
  rules,
  save,
  add,
  opener,
}: {
  kind: Kind;
  id: SettingId;
  rules: RunRules | null;
  save: (change: SettingsChange) => Promise<boolean>;
  add: (kind: Kind) => void;
  opener: React.RefObject<HTMLButtonElement | null>;
}) {
  const open = useCallback(
    (e: React.MouseEvent<HTMLButtonElement>) => {
      opener.current = e.currentTarget;
      add(kind);
    },
    [add, kind, opener]
  );
  const remove = useCallback(
    (gone: RunRule) =>
      rules &&
      save({
        runRules: { ...rules, [kind]: rules[kind].filter((r) => r !== gone) },
      }),
    [rules, save, kind]
  );
  const listed = rules?.[kind] ?? [];
  const { title } = setting(id);
  return (
    <Section
      accessory={
        <button
          className={ghost}
          disabled={!rules}
          onClick={open}
          title={rules ? undefined : UNREADABLE}
          type="button"
        >
          <Icon className="size-4" name="plus" />
          Add rule
        </button>
      }
      title={title}
    >
      {listed.map((rule) => (
        <RuleRow
          key={`${rule.words} ${rule.workspace ?? EVERY}`}
          remove={remove}
          rule={rule}
        />
      ))}
      {listed.length ? null : (
        <EmptyState
          detail={rules ? setting(id).detail : undefined}
          row
          title={rules ? "No rules yet" : "Rules can't be read now"}
        />
      )}
    </Section>
  );
}

function RuleLine({
  rule,
  remove,
}: {
  rule: RunRule;
  remove: (rule: RunRule) => void;
}) {
  const workspace = useZero((s) =>
    rule.workspace
      ? (s.workspaces.find((w) => w.id === rule.workspace)?.name ??
        rule.workspace)
      : null
  );
  const click = useCallback(() => remove(rule), [remove, rule]);
  return (
    <Row title={<span className="font-mono text-[13px]">{rule.words}</span>}>
      <span className={`${tag} ${workspace ? "" : "text-muted"} shrink-0`}>
        {workspace ?? "Every workspace"}
      </span>
      <button
        aria-label={`Remove the rule ${rule.words}`}
        className={iconButton}
        onClick={click}
        title="Remove it"
        type="button"
      >
        <Icon className="size-4" name="xmark" />
      </button>
    </Row>
  );
}
const RuleRow = memo(RuleLine);

// A rule's words and the workspace it holds in; zerod's refusal (too many, too long) said in the dialog.
function AddRule({
  kind,
  rules,
  close,
  opener,
}: {
  kind: Kind;
  rules: RunRules;
  close: () => void;
  opener: React.RefObject<HTMLButtonElement | null>;
}) {
  const workspaces = useZero((s) => s.workspaces);
  const [words, setWords] = useState("");
  const [workspace, setWorkspace] = useState(EVERY);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const tidy = words.trim().split(SPACES).join(" ");
  // zerod keeps no run rule for a shell, an interpreter or a launcher: said here before it's sent.
  const refused = kind === "run" && !!tidy && launches(tidy.split(" "));
  const submit = useCallback(
    async (e: FormEvent) => {
      e.preventDefault();
      const rule: RunRule = workspace
        ? { words: tidy, workspace }
        : { words: tidy };
      setBusy(true);
      const runRules = { ...rules, [kind]: [...rules[kind], rule] };
      if (await outcome(zero.configure({ runRules }), "add it", setError)) {
        close();
      } else {
        setBusy(false);
      }
    },
    [tidy, workspace, rules, kind, close]
  );
  const type = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setWords(e.target.value),
    []
  );
  const openChange = useCallback((o: boolean) => !o && close(), [close]);
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent
        className="w-[min(440px,calc(100vw-2rem))]"
        finalFocus={opener}
      >
        <form className="flex flex-col gap-4" onSubmit={submit}>
          <DialogTitle>
            {kind === "run" ? "Run without asking" : "Always ask"}
          </DialogTitle>
          <label className={fieldLabel}>
            A command's first words
            <input
              autoComplete="off"
              autoFocus
              className={`${field} font-mono`}
              data-1p-ignore
              maxLength={200}
              onChange={type}
              placeholder={kind === "run" ? "git log" : "terraform apply"}
              spellCheck={false}
              value={words}
            />
          </label>
          <div className="flex items-center justify-between gap-3 text-sm font-medium">
            Workspace
            <Choice
              choices={[
                ["Every workspace", EVERY],
                ...workspaces.map((w): [string, string] => [w.name, w.id]),
              ]}
              label="Workspace"
              onChange={setWorkspace}
              value={workspace}
            />
          </div>
          {error ? (
            <p className="text-red text-sm" role="alert">
              {error}
            </p>
          ) : null}
          <DialogFooter>
            <DialogClose className={button} type="button">
              Cancel
            </DialogClose>
            <button
              className={primary}
              disabled={busy || !tidy || refused}
              title={refused ? LAUNCHER : undefined}
              type="submit"
            >
              Add rule
            </button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

import {
  type ChangeEvent,
  type FormEvent,
  type MouseEvent,
  memo,
  type ReactNode,
  type RefObject,
  useCallback,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
} from "react";
import { cameBack } from "../lib/came-back";
import { useCopied } from "../lib/copy";
import { capital, guessName } from "../lib/models";
import {
  accountsOf,
  atLimitLine,
  loginEnd,
  machinesLine,
  signedOutLogins,
  type Usage,
} from "../lib/rail";
import { type CustomModel, outcome, withModel } from "../lib/settings";
import { useShape } from "../lib/shape";
import {
  errorText,
  type Provider,
  type SignIn,
  useZero,
  zero,
} from "../lib/zero";
import { EmptyState } from "./empty-state";
import { Mark } from "./mark";
import { NameDialog } from "./name-dialog";
import { rows, Said, Switch } from "./settings";
import { Anchor } from "./ui/anchor";
import { RowMenu } from "./ui/context-menu";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogTitle,
} from "./ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import {
  button,
  danger,
  field,
  fieldLabel,
  ghost,
  iconButton,
  primary,
  propertyLink,
  radio,
  rowDetail,
  rowName,
  rowText,
  settingRow,
  tag,
  textAction,
} from "./ui/look";
import { Skeleton } from "./ui/skeleton";
import { Spinner } from "./ui/spinner";
import { AccountUsage, UsageTiles } from "./usage";

// The Agents page's accounts, as the Mac's Settings › Accounts: the accounts each agent runs as (zerod's signins.rs,
// never their values), each agent's default, Add and Remove. An account is signed in by its CLI's own flow, run by
// zerod on its machine: this page shows the page to open and the code to type, and the token stays with zerod.

// A part of the Agents page (Accounts, Models): its heading as a settings section's, 16/24 500.
export const partTitle = "text-base font-medium";

// One account an agent, for the skeleton's shape.
const sampleOf = (clis: string) =>
  accountsOf({
    signins: clis.split(",").map((cli, i) => ({
      id: `${cli}-${i}`,
      cli,
      kind: "",
      label: "you@example.com",
      plan: "Pro plan",
    })),
  });

const agents: { cli: Provider; title: string }[] = [
  { cli: "claude", title: "Claude Code" },
  { cli: "codex", title: "Codex" },
  { cli: "opencode", title: "OpenCode" },
];

// OpenCode's providers that take a key, and the variable OpenCode reads each from (the Mac's list).
const openCode = [
  { name: "OpenCode Go", variable: "OPENCODE_API_KEY" },
  { name: "Anthropic", variable: "ANTHROPIC_API_KEY" },
  { name: "OpenAI", variable: "OPENAI_API_KEY" },
  { name: "OpenRouter", variable: "OPENROUTER_API_KEY" },
];

// How an account is added: Claude Code's /login (as the Mac's Sign in with Claude), its year-long setup-token, Codex's
// own browser sign-in (Sign in with ChatGPT) or its device code, or a key (for OpenCode, which provider's).
type Flow = "login" | "token" | "chatgpt" | "codex";
// `tab`: ChatGPT's page's tab, opened on the click (a tab opened after zerod answers is a blocked pop-up).
interface Way {
  flow: Flow;
  tab?: Window | null;
}

// Under its name: what kind of account it is, as the Mac says it.
function detail(signin: SignIn) {
  switch (signin.kind) {
    case "apiKey":
      return signin.variable ? `API key · ${signin.variable}` : "API key";
    case "codexHome":
      return signin.plan ? `ChatGPT ${capital(signin.plan)}` : "ChatGPT";
    default:
      return signin.plan ? `${capital(signin.plan)} plan` : "Subscription";
  }
}

// Which logins Sign in again mends in place: Codex's, and Claude's where zerod takes `replaces` for them (the zerod that
// says when logins end: `endsAt` given, if null; an older one would add a second account instead).
const mends = (signin: SignIn) =>
  signin.kind === "codexHome" ||
  (signin.kind === "claudeHome" && signin.endsAt !== undefined);

// A login signed out, said over the accounts with its Sign in again where zerod can mend it in place: its tasks
// can't start until it is.
function SignedOut({
  signin,
  again,
}: {
  signin: SignIn;
  again?: (signin: SignIn, from: HTMLElement | null) => void;
}) {
  const retry = useCallback(() => again?.(signin, null), [again, signin]);
  return (
    <Said
      action="Sign in again"
      error={`${signin.label} is signed out. Its tasks can't start until you sign in again.`}
      retry={again ? retry : undefined}
    />
  );
}

export function Accounts() {
  const status = useZero((s) => s.status);
  const accounts = useZero((s) => s.accounts);
  // The agents of the accounts there were the last time, in their order: the skeleton has their sections and rows.
  const sample = sampleOf(
    useShape(
      "accounts",
      accounts?.signins.map((s) => s.cli).join(","),
      "claude,codex,opencode"
    )
  );
  const [error, setError] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  // The ⋯ or Add button a dialog came from: its menu item is gone when the dialog closes, so focus goes back there.
  const opener = useRef<HTMLElement | null>(null);
  // Where focus goes once an account is removed: its own ⋯ went with it.
  const add = useRef<HTMLButtonElement | null>(null);
  const [removing, setRemoving] = useState<SignIn | null>(null);
  const [renaming, setRenaming] = useState<SignIn | null>(null);
  const [again, setAgain] = useState<{
    signin: SignIn;
    tab: Window | null;
  } | null>(null);
  // Why zerod refused a sign-in again (another email signed in), by account: said on its row until the next try.
  const [refused, setRefused] = useState<Record<string, string>>({});
  const againFailed = useCallback(
    (id: string, said: string) => setRefused((was) => ({ ...was, [id]: said })),
    []
  );
  useEffect(() => {
    if (status !== "ready") {
      return;
    }
    zero.signIns().then(
      () => setError(null),
      (e: Error) => setError(`Zero couldn't list them: ${e.message}`)
    );
    // As the Mac's: each account's usage read now, not when next due.
    zero.readUsage().catch(() => undefined);
  }, [status]);
  const now = Math.floor(Date.now() / 1000);

  const makeDefault = useCallback(async (signin: SignIn) => {
    try {
      await zero.defaultSignIn(signin.cli, signin.id);
      setError(null);
    } catch (e) {
      setError(`Zero couldn't make it the default: ${errorText(e)}`);
    }
  }, []);
  const openAdd = useCallback((e: MouseEvent<HTMLButtonElement>) => {
    opener.current = e.currentTarget;
    setAdding(true);
  }, []);
  const closeAdd = useCallback(() => setAdding(false), []);
  const startRemove = useCallback((signin: SignIn, el: HTMLElement | null) => {
    opener.current = el;
    setRemoving(signin);
  }, []);
  const startRename = useCallback((signin: SignIn, el: HTMLElement | null) => {
    opener.current = el;
    setRenaming(signin);
  }, []);
  // ChatGPT's page needs the tab opened on the click: one opened after zerod answers is a blocked pop-up. Claude
  // Code's /login shows its page as a link instead. From the notice over the list, focus goes back to Add account.
  const startAgain = useCallback((signin: SignIn, el: HTMLElement | null) => {
    opener.current = el ?? add.current;
    setRefused(({ [signin.id]: _, ...rest }) => rest);
    setAgain({
      signin,
      tab: signin.cli === "codex" ? window.open("", "_blank") : null,
    });
  }, []);
  const stopRemoving = useCallback(() => setRemoving(null), []);
  const stopRenaming = useCallback(() => setRenaming(null), []);
  const stopAgain = useCallback(() => setAgain(null), []);
  // A change that lands clears the line a refusal before it left.
  const runRemove = useCallback((work: Promise<unknown>) => {
    opener.current = add.current;
    outcome(work, "remove it", setError);
  }, []);
  const runRename = useCallback((work: Promise<unknown>) => {
    outcome(work, "rename it", setError);
  }, []);

  return (
    <>
      <div className="flex min-h-9 items-center justify-between gap-3">
        <h2 className={partTitle}>Accounts</h2>
        <button className={ghost} onClick={openAdd} ref={add} type="button">
          <Icon className="size-4" name="plus" />
          Add account
        </button>
      </div>
      {accounts
        ? signedOutLogins(accounts, now).map((s) => (
            <SignedOut
              again={mends(s) ? startAgain : undefined}
              key={s.id}
              signin={s}
            />
          ))
        : null}
      {adding ? <AddCard finalFocus={opener} onClose={closeAdd} /> : null}
      {again ? (
        <AgainCard
          again={again}
          finalFocus={opener}
          onClose={stopAgain}
          onFailed={againFailed}
        />
      ) : null}
      {error ? (
        <p className="text-red text-sm" role="alert">
          {error}
        </p>
      ) : null}
      {/* Until zerod lists them, Skullet draws each agent's section with an account row in its shape. */}
      <Skeleton
        data={accounts ?? (error ? accountsOf(null) : null)}
        label="Loading accounts"
        sample={sample}
      >
        {(listed) => (
          <div className="flex flex-col gap-4">
            {agents.map(({ cli, title }) => {
              const mine = listed.signins.filter((s) => s.cli === cli);
              // An agent with no account has no section: Add account is where one starts.
              if (!mine.length) {
                return null;
              }
              return (
                <section aria-label={title} className="flex flex-col" key={cli}>
                  {/* An agent's name over its accounts: quieter than the part's heading, its mark before it. */}
                  <div className="flex min-h-9 items-center justify-between gap-3 pb-1">
                    <h3 className="text-muted flex items-center gap-2 text-sm">
                      <Mark className="size-4" provider={cli} />
                      {title}
                    </h3>
                    {cli === "claude" &&
                    listed.keychain &&
                    mine.some((s) => s.kind === "claudeHome") ? (
                      <AskKeychain onError={setError} />
                    ) : null}
                  </div>
                  <ul aria-label={`${title} accounts`} className={rows}>
                    {mine.map((signin) => (
                      <Row
                        isDefault={listed.defaults[cli] === signin.id}
                        key={signin.id}
                        machines={listed.machines?.[signin.id]}
                        makeDefault={makeDefault}
                        now={now}
                        refused={refused[signin.id]}
                        remove={startRemove}
                        rename={startRename}
                        signInAgain={startAgain}
                        signin={signin}
                        usage={listed.usage[signin.id]}
                      />
                    ))}
                  </ul>
                </section>
              );
            })}
            {!listed.signins.length && (
              <EmptyState
                card
                detail="Add a subscription or an API key for your agents."
                title="No accounts yet"
              />
            )}
          </div>
        )}
      </Skeleton>

      {removing ? (
        <RemoveAccount
          finalFocus={opener}
          machines={accounts?.machines?.[removing.id]}
          onClose={stopRemoving}
          run={runRemove}
          signin={removing}
        />
      ) : null}
      {renaming ? (
        <RenameAccount
          finalFocus={opener}
          onClose={stopRenaming}
          run={runRename}
          signin={renaming}
        />
      ) : null}
    </>
  );
}

// Add account: a sheet that asks how first (a sign-in, or an API key pasted here), then for which agent: a tile per
// agent, those that can't be added that way disabled with the reason on hover. A key's form is under them at once; a
// sign-in's ways are buttons, each its own form next, the same through the relay as on the machine.
// The card's corners: 16 px, a 6 px inset, so a panel's 10 px corners are concentric with it.
const sheetTitle = "text-[15px] font-semibold text-balance";
const sheetSays = "text-sm text-muted text-pretty";
export const panel = "rounded-[10px] bg-page";
type How = "signIn" | "key";
const hows: { how: How; title: string; says: string }[] = [
  {
    how: "signIn",
    title: "Sign in",
    says: "With a Claude subscription or a ChatGPT plan.",
  },
  {
    how: "key",
    title: "Paste an API key",
    says: "For Claude Code (Anthropic) or OpenCode.",
  },
];
// What each agent takes, by way; null where it can't be added so (said on hover).
const about: Record<How, Record<Provider, string | null>> = {
  signIn: {
    claude: "Your Claude subscription.",
    codex: "Your ChatGPT plan.",
    opencode: null,
  },
  key: {
    claude: "An Anthropic API key, billed per use.",
    codex: null,
    opencode: "A key for OpenCode Go, Anthropic, OpenAI or OpenRouter.",
  },
};
const cannot: Record<How, string> = {
  signIn: "OpenCode has no sign-in of its own: it takes an API key.",
  key: "Codex takes no API key here: it signs in with ChatGPT.",
};

// The sheet Add account and Add model share: the card's fill, a 6 px inset, its title and Close in a row, panels under.
// Locked, it is left by what is in it alone (a form's Cancel): Esc or a click outside would lose what was typed.
export function Sheet({
  title,
  mark,
  locked,
  width,
  finalFocus,
  onClose,
  children,
}: {
  title: string;
  mark?: Provider;
  locked?: boolean;
  width: string;
  finalFocus?: RefObject<HTMLElement | null>;
  onClose: () => void;
  children: ReactNode;
}) {
  const openChange = useCallback(
    (open: boolean) => !(open || locked) && onClose(),
    [locked, onClose]
  );
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent
        className={`top-[max(1rem,calc(50dvh-170px))] max-h-[min(85dvh,calc(50dvh+170px-1rem))] ${width} bg-raised -translate-x-1/2 translate-y-0 gap-0 p-1.5`}
        finalFocus={finalFocus}
      >
        <div className="flex h-11 items-center gap-2 pr-1 pl-2.5 md:h-10">
          {mark ? <Mark className="size-4" provider={mark} /> : null}
          <DialogTitle className="min-w-0 flex-1 truncate text-sm">
            {title}
          </DialogTitle>
          {!locked && (
            <button
              aria-label="Close"
              className="text-muted hover:bg-hover hover:text-ink flex size-11 items-center justify-center rounded-lg md:size-7"
              onClick={onClose}
              type="button"
            >
              <Icon className="size-4" name="xmark" />
            </button>
          )}
        </div>
        {children}
      </DialogContent>
    </Dialog>
  );
}

function AddCard({
  finalFocus,
  onClose,
}: {
  finalFocus: RefObject<HTMLElement | null>;
  onClose: () => void;
}) {
  const [picked, setPicked] = useState<{ cli: Provider; way: Way } | null>(
    null
  );
  const [how, setHow] = useState<How>("signIn");
  const [agent, setAgent] = useState<Provider>("claude");
  // A key typed: the sheet keeps it until its Cancel.
  const [typed, setTyped] = useState(false);
  const pickHow = useCallback(
    (next: How) => {
      setHow(next);
      setTyped(false);
      if (!about[next][agent]) {
        setAgent("claude");
      }
    },
    [agent]
  );
  const pickAgent = useCallback((cli: Provider) => {
    setAgent(cli);
    setTyped(false);
  }, []);
  const login = signIn[agent];
  const pickOther = useCallback(
    (way: Way) => setPicked({ cli: agent, way }),
    [agent]
  );
  const pickLogin = useCallback(() => {
    const way = signIn[agent];
    if (way?.flow === "chatgpt") {
      setPicked({
        cli: agent,
        way: { ...way, tab: window.open("", "_blank") },
      });
    } else if (way) {
      setPicked({ cli: agent, way });
    }
  }, [agent]);
  return (
    // A way's own form has its Cancel, which also ends a sign-in under way.
    <Sheet
      finalFocus={finalFocus}
      locked={!!picked || typed}
      mark={picked?.cli}
      onClose={onClose}
      title={picked ? titles[picked.cli] : "Add account"}
      width="w-[min(660px,calc(100vw-2rem))]"
    >
      {picked ? (
        <div
          className={`${panel} flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-4`}
        >
          <SignInFlow
            flow={picked.way.flow}
            onClose={onClose}
            tab={picked.way.tab}
          />
        </div>
      ) : (
        <div className="flex min-h-0 flex-1 flex-col gap-1.5 overflow-y-auto">
          <div
            aria-label="How"
            className="grid gap-1.5 md:grid-cols-2"
            role="radiogroup"
          >
            {hows.map((h) => (
              <HowTile
                checked={h.how === how}
                h={h}
                key={h.how}
                pick={pickHow}
              />
            ))}
          </div>
          <div
            aria-label="Agent"
            className="grid gap-1.5 md:grid-cols-3"
            role="radiogroup"
          >
            {agents.map(({ cli, title }) => (
              <AgentTile
                checked={cli === agent}
                cli={cli}
                key={cli}
                pick={pickAgent}
                says={about[how][cli]}
                title={title}
                unable={cannot[how]}
              />
            ))}
          </div>
          {how === "key" ? (
            <div className={`${panel} p-4`}>
              <KeyForm
                cli={agent}
                key={agent}
                onClose={onClose}
                onTyped={setTyped}
                provider={agent === "opencode" ? openCode[0] : undefined}
              />
            </div>
          ) : (
            // The sign-in is the sheet's one main action; on a phone Claude Code's two take two lines: the row keeps
            // two lines' height for every agent, so nothing moves.
            <div className="flex min-h-[98px] flex-wrap content-end justify-end gap-2 px-1.5 pt-3 pb-1.5 md:min-h-0">
              {others[agent]?.map((way) => (
                <OtherWay key={way.flow} pick={pickOther} way={way} />
              ))}
              {login ? (
                <button className={primary} onClick={pickLogin} type="button">
                  Sign in
                </button>
              ) : null}
            </div>
          )}
        </div>
      )}
    </Sheet>
  );
}

// The ways an account is signed in, by agent: its own sign-in, and the others: Claude Code's year-long token, or
// Codex's device code (for an account its browser sign-in can't reach).
const signIn: Partial<Record<Provider, Way>> = {
  claude: { flow: "login" },
  codex: { flow: "chatgpt" },
};
const others: Partial<Record<Provider, Way[]>> = {
  claude: [{ flow: "token" }],
  codex: [{ flow: "codex" }],
};
const otherWords: Partial<Record<Flow, string>> = {
  token: "Use a token instead",
  codex: "Use a code instead",
};

// One way besides the sign-in.
function OtherWay({ way, pick }: { way: Way; pick: (way: Way) => void }) {
  const click = useCallback(() => pick(way), [pick, way]);
  return (
    <button className={button} onClick={click} type="button">
      {otherWords[way.flow]}
    </button>
  );
}

const tile = `${panel} ${radio} has-checked:ring-ink/70 not-has-checked:hover:ring-ink/20 flex items-center gap-3 p-3.5 text-left ring-inset not-has-checked:not-has-disabled:hover:ring-1 has-checked:ring-[1.5px] has-disabled:opacity-40`;

// How the account is added, picked by its tile.
function HowTile({
  h,
  checked,
  pick,
}: {
  h: (typeof hows)[number];
  checked: boolean;
  pick: (how: How) => void;
}) {
  const change = useCallback(() => pick(h.how), [pick, h.how]);
  return (
    <label className={tile}>
      <input
        checked={checked}
        className="sr-only"
        name="add-account-how"
        onChange={change}
        type="radio"
      />
      <span className="flex min-w-0 flex-col gap-0.5">
        <span className="text-sm font-medium">{h.title}</span>
        <span className="text-muted text-[13px] text-pretty">{h.says}</span>
      </span>
    </label>
  );
}

// One agent among the three, picked by its tile; disabled, with the reason on hover, where it can't be added this way.
function AgentTile({
  cli,
  title,
  says,
  unable,
  checked,
  pick,
}: {
  cli: Provider;
  title: string;
  says: string | null;
  unable: string;
  checked: boolean;
  pick: (cli: Provider) => void;
}) {
  const change = useCallback(() => pick(cli), [pick, cli]);
  return (
    <label
      className={`${tile} md:flex-col md:items-start`}
      title={says ? undefined : unable}
    >
      <input
        checked={checked}
        className="sr-only"
        disabled={!says}
        name="add-account-agent"
        onChange={change}
        type="radio"
      />
      <span className="bg-well flex size-10 shrink-0 items-center justify-center rounded-[10px]">
        <Mark className="size-5" provider={cli} />
      </span>
      <span className="flex min-w-0 flex-col gap-0.5">
        <span className="text-sm font-medium">{title}</span>
        <span className="text-muted text-[13px] text-pretty">
          {says ?? unable}
        </span>
      </span>
    </label>
  );
}

// What's wrong with an account, said in red in place of its plan and where it is: a login signed out (a refused
// renewal, or its end passed), else its lease's note (this machine can't renew it), else its limit. Signed out, its
// row offers Sign in again in place of its usage and chevron, and the line needn't say it too. A login in its last 3
// days says when it signs out in an orange pill (`warn`), with Sign in again in place of its usage (still in its
// tiles); before that, the date goes after its plan (`ends`).
function useAccountProblem(
  signin: SignIn,
  usage: Usage | undefined,
  now: number
) {
  const listed = useZero((s) => s.accounts);
  if (signin.pending) {
    return {
      problem: null,
      warn: null,
      ends: null,
      ended: false,
      offerAgain: false,
      canAgain: false,
    };
  }
  const end = listed ? loginEnd(listed, signin, now) : null;
  const ended = end?.state === "ended";
  return {
    // With no Sign in again beside it, the line says what to do.
    problem: ended
      ? `${end.line}${mends(signin) ? "" : ": sign in again"}`
      : (listed?.lease?.[signin.id] ?? atLimitLine(usage, now)),
    warn: end?.state === "soon" ? end.line : null,
    ends: end?.state === "ok" ? end.line : null,
    ended: ended && mends(signin),
    offerAgain: !!end && end.state !== "ok" && mends(signin),
    canAgain: mends(signin),
  };
}

// An account row's end: Sign in again when it is signed out or soon is, else its usage (none while it signs in).
function AccountEnd({
  signin,
  offerAgain,
  again,
  usage,
  now,
}: {
  signin: SignIn;
  offerAgain: boolean;
  again: () => void;
  usage?: Usage;
  now: number;
}) {
  if (offerAgain) {
    return (
      <button className={`${ghost} shrink-0`} onClick={again} type="button">
        Sign in again
      </button>
    );
  }
  return signin.pending ? null : (
    <AccountUsage cli={signin.cli} now={now} usage={usage} />
  );
}

// The line under an account's name: signing in, what's wrong, else its plan, its end and where it is.
function AccountDetail({
  signin,
  problem,
  warn,
  ends,
  machines,
}: {
  signin: SignIn;
  problem: string | null;
  warn: string | null;
  ends: string | null;
  machines?: string[];
}) {
  const line = `${rowDetail} leading-5`;
  if (signin.pending) {
    return (
      <span className={`${line} flex items-center gap-1.5`}>
        <Spinner />
        Signing in…
      </span>
    );
  }
  if (problem) {
    return (
      // It wraps: cut, a phone (no hover title) couldn't read it.
      <span className={`${line} text-red text-pretty`} title={problem}>
        {problem}
      </span>
    );
  }
  return (
    <>
      {/* A phone's row has no room for the pill beside Sign in again: said here, in place of the plan. */}
      {warn ? (
        <span className={`${line} text-orange md:hidden`}>{warn}</span>
      ) : null}
      <span
        className={`${line} truncate ${warn ? "max-md:hidden" : ""}`}
        title={machines?.length ? machines.join(", ") : undefined}
      >
        {[detail(signin), ends, machinesLine(machines)]
          .filter(Boolean)
          .join(" · ")}
      </span>
    </>
  );
}

function AccountLine({
  signin,
  isDefault,
  machines,
  usage,
  now,
  makeDefault,
  rename,
  remove,
  signInAgain,
  refused,
}: {
  signin: SignIn;
  isDefault: boolean;
  machines?: string[];
  usage?: Usage;
  now: number;
  refused?: string;
  makeDefault: (signin: SignIn) => void;
  rename: (signin: SignIn, from: HTMLElement | null) => void;
  remove: (signin: SignIn, from: HTMLElement | null) => void;
  signInAgain: (signin: SignIn, from: HTMLElement | null) => void;
}) {
  // Opened, its usage under it in tiles (the Mac's AccountDetails).
  const [open, setOpen] = useState(false);
  const found = useAccountProblem(signin, usage, now);
  const { warn, ends, ended, offerAgain, canAgain } = found;
  // Still to sign in again after one zerod refused: why, in place of its plan or when it signed out.
  const problem = (offerAgain && refused) || found.problem;
  const more = useRef<HTMLButtonElement | null>(null);
  const toggle = useCallback(() => setOpen((was) => !was), []);
  const renameIt = useCallback(
    () => rename(signin, more.current),
    [rename, signin]
  );
  const removeIt = useCallback(
    () => remove(signin, more.current),
    [remove, signin]
  );
  const makeItDefault = useCallback(
    () => makeDefault(signin),
    [makeDefault, signin]
  );
  const again = useCallback(
    () => signInAgain(signin, more.current),
    [signInAgain, signin]
  );
  const items = (
    <>
      {!signin.pending && (
        <>
          <DropdownMenuItem onClick={renameIt}>
            <Icon name="pen" />
            Rename
          </DropdownMenuItem>
          {!isDefault && (
            <DropdownMenuItem onClick={makeItDefault}>
              <Icon name="circle-check" />
              Make default
            </DropdownMenuItem>
          )}
          {canAgain ? (
            <DropdownMenuItem onClick={again}>
              <Icon name="arrow-rotate-clockwise" />
              Sign in again
            </DropdownMenuItem>
          ) : null}
          <DropdownMenuSeparator />
        </>
      )}
      <DropdownMenuItem onClick={removeIt}>
        <Icon name={signin.pending ? "xmark" : "trash"} />
        {signin.pending ? "Stop signing in" : "Remove"}
      </DropdownMenuItem>
    </>
  );
  return (
    // Its focus ring is the row's own, inside the card's edge and with its corners where the row has them: the card
    // clips a ring around the button, which is as high as the row.
    <li className="flex flex-col ring-(--focus) ring-inset first:rounded-t-2xl last:rounded-b-2xl has-[[data-account]:focus-visible]:ring-2">
      <RowMenu items={items}>
        <div className={settingRow}>
          <button
            aria-expanded={signin.pending ? undefined : open}
            className="flex h-full min-w-0 flex-1 items-center gap-3 text-left outline-none"
            data-account
            disabled={signin.pending}
            onClick={toggle}
            type="button"
          >
            <span className={rowText}>
              <span className={`${rowName} truncate`} title={signin.label}>
                {signin.label}
              </span>
              <AccountDetail
                ends={ends}
                machines={machines}
                problem={problem}
                signin={signin}
                warn={warn}
              />
            </span>
            {warn ? (
              <span className={`${tag} text-orange max-md:hidden`}>{warn}</span>
            ) : null}
            {isDefault && !signin.pending && (
              <span
                className={`${tag} text-muted shrink-0`}
                title="New tasks use this account"
              >
                Default
              </span>
            )}
            {!(signin.pending || ended) && (
              <Icon
                className={`text-muted size-3 shrink-0 transition-transform duration-150 ${open ? "rotate-90" : ""}`}
                name="chevron-right"
              />
            )}
          </button>
          <AccountEnd
            again={again}
            now={now}
            offerAgain={offerAgain}
            signin={signin}
            usage={usage}
          />
          <DropdownMenu>
            <DropdownMenuTrigger
              aria-label={`More for ${signin.label}`}
              className={iconButton}
              ref={more}
            >
              <Icon className="size-4" name="dots" />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">{items}</DropdownMenuContent>
          </DropdownMenu>
        </div>
      </RowMenu>
      {open && !signin.pending && (
        <div className="flex flex-col gap-3 pt-0.5 pb-4">
          <UsageTiles now={now} usage={usage} />
          <AtLimit signin={signin} />
        </div>
      )}
    </li>
  );
}

const Row = memo(AccountLine);

// Whether a task at another account's limit may carry on as this one: zerod's default is on for a personal plan, off
// for a team's and for an API key. Shown once zerod says it (an older one doesn't).
function AtLimit({ signin }: { signin: SignIn }) {
  const use = useZero((s) => s.accounts?.atLimit?.[signin.id]);
  const [error, setError] = useState<string | null>(null);
  const turn = useCallback(
    (on: boolean) =>
      outcome(
        zero.call("signInAtLimit", { signin: { id: signin.id, use: on } }),
        "change it",
        setError
      ),
    [signin.id]
  );
  if (use === undefined) {
    return null;
  }
  return (
    <div className="flex flex-col gap-1">
      <div className="flex items-center justify-between gap-3">
        <div className="min-w-0">
          <p className="text-[13px] font-medium">
            Take over when others hit their limit
          </p>
          <p className="text-muted text-[12px]">
            Tasks continue on this account when theirs runs out.
          </p>
        </div>
        <Switch
          label="Take over when others hit their limit"
          on={use}
          onChange={turn}
        />
      </div>
      {error ? (
        <p className="text-red text-[12px]" role="alert">
          {error}
        </p>
      ) : null}
    </div>
  );
}

// The Agents page's Models: the models added by hand, for an agent whose own list doesn't have them yet. One card, a
// row each with its agent's mark; Add model asks whose it is in its sheet.
export function Models() {
  const status = useZero((s) => s.status);
  const settings = useZero((s) => s.settings);
  const accounts = useZero((s) => s.accounts);
  // Undefined until zerod's settings are read: not an empty list.
  const added = settings ? (settings.models ?? []) : undefined;
  const opener = useRef<HTMLElement | null>(null);
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<CustomModel | null>(null);
  // Where focus goes once a model is removed: its own ⋯ went with it.
  const add = useRef<HTMLButtonElement | null>(null);
  const [error, setError] = useState<string | null>(null);
  const read = useCallback(() => {
    outcome(zero.loadSettings(), "read your models", setError);
  }, []);
  useEffect(() => {
    if (status === "ready") {
      read();
    }
  }, [status, read]);
  const retry = error && !settings ? read : undefined;
  const openAdd = useCallback((e: MouseEvent<HTMLButtonElement>) => {
    opener.current = e.currentTarget;
    setAdding(true);
  }, []);
  const closeAdd = useCallback(() => setAdding(false), []);
  const startRemove = useCallback(
    (model: CustomModel, el: HTMLElement | null) => {
      opener.current = el;
      setRemoving(model);
    },
    []
  );
  const stopRemoving = useCallback(() => setRemoving(null), []);
  const gone = useCallback(() => {
    opener.current = add.current;
    return opener.current;
  }, []);
  return (
    <>
      <div className="flex min-h-9 items-center justify-between gap-3">
        <h2 className={partTitle}>Models you added</h2>
        <button className={ghost} onClick={openAdd} ref={add} type="button">
          <Icon className="size-4" name="plus" />
          Add model
        </button>
      </div>
      {/* Until zerod says them, a row in its shape; none added, a line as high as a row. */}
      <Said error={retry ? error : null} retry={retry} />
      {!retry && (
        <Skeleton
          data={settings}
          label="Loading models"
          sample={{
            models: [
              {
                cli: "claude" as Provider,
                id: "claude-model-id",
                name: "Model name",
              },
            ],
          }}
        >
          {(loaded) => {
            const models = loaded.models ?? [];
            return models.length ? (
              <ul aria-label="Models you added" className={rows}>
                {models.map((model) => (
                  <ModelRow
                    key={`${model.cli} ${model.id}`}
                    model={model}
                    note={availability(
                      model,
                      accounts?.signins.filter((s) => s.cli === model.cli) ??
                        [],
                      accounts?.refused ?? {}
                    )}
                    remove={startRemove}
                  />
                ))}
              </ul>
            ) : (
              <EmptyState
                card
                detail="Add one that an agent does not list yet."
                title="No models added"
              />
            );
          }}
        </Skeleton>
      )}
      {adding ? (
        <AddModel added={added} finalFocus={opener} onClose={closeAdd} />
      ) : null}
      {removing ? (
        <RemoveModel
          added={added ?? []}
          finalFocus={opener}
          gone={gone}
          model={removing}
          onClose={stopRemoving}
        />
      ) : null}
    </>
  );
}

// Said only when no account of its agent can use it (signIns' `refused`, as their provider said when a task tried):
// refused by some, its tasks run as the others and the row says nothing.
function availability(
  model: CustomModel,
  accounts: SignIn[],
  refused: Record<string, string[]>
) {
  return accounts.length &&
    accounts.every((a) => refused[a.id]?.includes(model.id))
    ? "No account can use it"
    : null;
}

// A model the user added for this agent: its name in the pickers, its id, and who can't use it.
function ModelLine({
  model,
  note,
  remove,
}: {
  model: CustomModel;
  note: string | null;
  remove: (model: CustomModel, from: HTMLElement | null) => void;
}) {
  const more = useRef<HTMLButtonElement | null>(null);
  const removeIt = useCallback(
    () => remove(model, more.current),
    [remove, model]
  );
  const items = (
    <DropdownMenuItem onClick={removeIt}>
      <Icon name="trash" />
      Remove
    </DropdownMenuItem>
  );
  return (
    <RowMenu items={items}>
      <li className="flex min-h-[60px] items-center gap-3 py-2.5 md:min-h-[52px]">
        <Mark className="size-4" provider={model.cli} />
        <div className={rowText}>
          <span className={`${rowName} truncate`} title={model.name}>
            {model.name}
          </span>
          <span
            className="text-muted truncate font-mono text-xs"
            title={model.id}
          >
            {model.id}
          </span>
          {note ? (
            <span className={`${rowDetail} text-pretty`}>{note}</span>
          ) : null}
        </div>
        <DropdownMenu>
          <DropdownMenuTrigger
            aria-label={`More for ${model.name}`}
            className={iconButton}
            ref={more}
          >
            <Icon className="size-4" name="dots" />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">{items}</DropdownMenuContent>
        </DropdownMenu>
      </li>
    </RowMenu>
  );
}

const ModelRow = memo(ModelLine);

const examples: Record<Provider, [string, string]> = {
  claude: ["claude-mythos-5-2", "Mythos 5.2"],
  codex: ["gpt-5.5-codex", "GPT-5.5 Codex"],
  opencode: ["provider/model", "Model name"],
};
const titles = Object.fromEntries(
  agents.map((a) => [a.cli, a.title])
) as Record<Provider, string>;

// A model its CLI's list doesn't have yet, by the id the CLI starts with (the Mac's AddModel): kept by zerod for every
// device, listed in the pickers after the CLI's own. The same id again replaces it.
// Also opened from a model selector's Add model row: for its agent (`agent`), the model added then picked (`added`).
export function AddModel({
  added,
  agent = "claude",
  finalFocus,
  onAdded,
  onClose,
}: {
  added: CustomModel[] | undefined;
  agent?: Provider;
  finalFocus: RefObject<HTMLElement | null>;
  onAdded?: (model: CustomModel) => void;
  onClose: () => void;
}) {
  const [cli, setCli] = useState<Provider>(agent);
  const [id, setId] = useState("");
  // The name follows the id (guessName) until the user types one.
  const [typed, setName] = useState<string | null>(null);
  const name = typed ?? guessName(id.trim());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const save = useCallback(
    async (e: FormEvent) => {
      e.preventDefault();
      const model = { cli, id: id.trim(), name: name.trim() || id.trim() };
      const list = withModel(added, model);
      if (!list) {
        return setError(
          "The model list is still loading. Try again in a moment."
        );
      }
      setBusy(true);
      setError(null);
      try {
        await zero.setModels(list);
        onAdded?.(model);
        onClose();
      } catch (failure) {
        setError(`Zero couldn't add it: ${errorText(failure)}`);
        setBusy(false);
      }
    },
    [cli, id, name, added, onAdded, onClose]
  );
  const typeId = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setId(e.target.value),
    []
  );
  const typeName = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setName(e.target.value),
    []
  );
  // A field as the agents above it: the well's fill, the same corners and height, the picked one's outline in focus.
  const label = "flex flex-col gap-1.5 text-[13px] font-medium text-muted";
  const input =
    "h-11 w-full rounded-lg bg-well px-3 text-base text-ink ring-inset outline-none placeholder:text-faint focus-visible:ring-[1.5px] focus-visible:ring-ink/70 md:h-9 md:text-sm pointer-coarse:text-base";
  return (
    <Sheet
      finalFocus={finalFocus}
      onClose={onClose}
      title="Add model"
      width="w-[min(440px,calc(100vw-2rem))]"
    >
      <form className="flex flex-col" onSubmit={save}>
        <div className={`${panel} flex flex-col gap-4 p-4`}>
          <div
            aria-label="Agent"
            className="grid grid-cols-3 gap-1.5"
            role="radiogroup"
          >
            {agents.map((a) => (
              <ModelAgent
                checked={a.cli === cli}
                cli={a.cli}
                key={a.cli}
                pick={setCli}
                title={a.title}
              />
            ))}
          </div>
          <label className={label}>
            Model ID
            <input
              autoComplete="off"
              autoFocus
              className={`${input} font-mono`}
              data-1p-ignore
              onChange={typeId}
              placeholder={examples[cli][0]}
              spellCheck={false}
              value={id}
            />
          </label>
          <label className={label}>
            Model name
            <input
              autoComplete="off"
              className={input}
              data-1p-ignore
              onChange={typeName}
              placeholder={examples[cli][1]}
              value={name}
            />
          </label>
          {error ? (
            <p className="text-red text-sm" role="alert">
              {error}
            </p>
          ) : null}
        </div>
        <DialogFooter className="px-1.5 pt-3 pb-1.5">
          <button
            className={button}
            disabled={busy}
            onClick={onClose}
            type="button"
          >
            Cancel
          </button>
          <button
            className={primary}
            disabled={busy || !id.trim()}
            type="submit"
          >
            Add
          </button>
        </DialogFooter>
      </form>
    </Sheet>
  );
}

// An agent the added model is for, as one of three.
function ModelAgent({
  cli,
  title,
  checked,
  pick,
}: {
  cli: Provider;
  title: string;
  checked: boolean;
  pick: (cli: Provider) => void;
}) {
  const change = useCallback(() => pick(cli), [pick, cli]);
  return (
    <label
      className={`${radio} bg-well has-checked:ring-ink/70 not-has-checked:hover:ring-ink/20 flex h-11 min-w-0 items-center justify-center gap-2 rounded-lg px-2 text-[13px] font-medium ring-inset not-has-checked:hover:ring-1 has-checked:ring-[1.5px] md:h-9`}
    >
      <input
        checked={checked}
        className="sr-only"
        name="add-model-agent"
        onChange={change}
        type="radio"
      />
      <Mark className="size-4" provider={cli} />
      <span className="truncate">{title}</span>
    </label>
  );
}

// An account's name, as the Mac's NameSheet: asked as "Name this account" while it has only its agent's name.
// Renamed at once (zero.guess); a refusal in the page's error line.
function RenameAccount({
  signin,
  finalFocus,
  onClose,
  run,
}: {
  signin: SignIn;
  finalFocus: RefObject<HTMLElement | null>;
  onClose: () => void;
  run: (work: Promise<unknown>) => void;
}) {
  // zerod's name for an account it knows nothing more of.
  const unnamed = ["Claude", "Codex"].includes(signin.label);
  const save = useCallback(
    async (label: string) =>
      run(zero.call("renameSignIn", { signin: { id: signin.id, label } })),
    [run, signin.id]
  );
  return (
    <NameDialog
      finalFocus={finalFocus}
      label={unnamed ? "Save" : "Rename"}
      onClose={onClose}
      // As the Mac asks it: whose, so its e-mail is the likely answer.
      placeholder="An e-mail or a name"
      save={save}
      title={unnamed ? "Name this account" : "Rename"}
      value={unnamed ? "" : signin.label}
    />
  );
}

// Removing an added model, asked first: tasks can't start on it until it's added again.
function RemoveModel({
  model,
  added,
  finalFocus,
  gone,
  onClose,
}: {
  model: CustomModel;
  added: CustomModel[];
  finalFocus: RefObject<HTMLElement | null>;
  gone: () => void;
  onClose: () => void;
}) {
  const submit = useCallback(
    (e: FormEvent) => {
      e.preventDefault();
      return zero
        .setModels(
          added.filter((m) => !(m.cli === model.cli && m.id === model.id))
        )
        .then(gone);
    },
    [added, model.cli, model.id, gone]
  );
  return (
    <FormDialog
      action="Remove"
      danger
      description="Tasks can't start on it until it's added again."
      finalFocus={finalFocus}
      onClose={onClose}
      ready
      submit={submit}
      title={`Remove ${model.name}?`}
    />
  );
}

// A small dialog that runs one call: busy while it runs, closed when it's done, zerod's error said in it otherwise.
function FormDialog({
  title,
  description,
  action,
  danger: red,
  ready,
  submit,
  finalFocus,
  onClose,
  children,
}: {
  title: string;
  description?: string;
  action: string;
  danger?: boolean;
  ready: boolean;
  submit: (e: FormEvent) => Promise<unknown>;
  finalFocus: RefObject<HTMLElement | null>;
  onClose: () => void;
  children?: ReactNode;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = useCallback(
    async (e: FormEvent) => {
      setBusy(true);
      setError(null);
      try {
        await submit(e);
        onClose();
      } catch (failure) {
        setError(`Zero couldn't do that: ${errorText(failure)}`);
        setBusy(false);
      }
    },
    [submit, onClose]
  );
  const openChange = useCallback(
    (open: boolean) => !(open || busy) && onClose(),
    [busy, onClose]
  );
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent
        className="w-[min(380px,calc(100vw-2rem))]"
        finalFocus={finalFocus}
      >
        <form className="flex flex-col gap-4" onSubmit={run}>
          <div className="flex flex-col gap-1.5">
            <DialogTitle className="line-clamp-2 wrap-anywhere">
              {title}
            </DialogTitle>
            {description ? (
              <DialogDescription>{description}</DialogDescription>
            ) : null}
          </div>
          {children}
          {error ? (
            <p className="text-red text-sm" role="alert">
              {error}
            </p>
          ) : null}
          <DialogFooter>
            <DialogClose className={button} disabled={busy} type="button">
              Cancel
            </DialogClose>
            <button
              className={red ? danger : primary}
              disabled={busy || !ready}
              type="submit"
            >
              {action}
            </button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

// After a Deny in macOS's Keychain question, Claude's logins stay on this Mac only: this asks macOS again (zerod
// refuses a second ask within a minute, in words said on the page).
function AskKeychain({ onError }: { onError: (e: string | null) => void }) {
  const [asking, setAsking] = useState(false);
  const ask = useCallback(() => {
    setAsking(true);
    onError(null);
    zero
      .readClaudeLogins()
      .catch((e) => onError(errorText(e)))
      .finally(() => setAsking(false));
  }, [onError]);
  return (
    <button
      className={`${textAction} ml-auto text-[13px]`}
      disabled={asking}
      onClick={ask}
      title="Deny keeps your Claude logins on this Mac only. This asks macOS for them again."
      type="button"
    >
      Ask macOS again
    </button>
  );
}

// Remove, asked first: its tasks can't restart as it. It goes from the list at once (zero.guess); refused, it comes back
// and the page says why.
function RemoveAccount({
  signin,
  finalFocus,
  machines,
  onClose,
  run,
}: {
  signin: SignIn;
  finalFocus: RefObject<HTMLElement | null>;
  machines?: string[];
  onClose: () => void;
  run: (work: Promise<unknown>) => void;
}) {
  // A shared account: removed here, it goes from every linked machine too (zerod passes the removal on).
  const shared = (machines?.length ?? 0) > 1;
  const remove = useCallback(() => {
    run(zero.deleteSignIn(signin.id));
    onClose();
  }, [run, signin.id, onClose]);
  const openChange = useCallback(
    (open: boolean) => !open && onClose(),
    [onClose]
  );
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent
        className="w-[min(360px,calc(100vw-2rem))]"
        finalFocus={finalFocus}
      >
        <div className="flex flex-col gap-1.5">
          <DialogTitle className="line-clamp-2 wrap-anywhere">
            {signin.pending
              ? `Stop signing in ${signin.label}?`
              : `Remove ${signin.label}?`}
          </DialogTitle>
          <DialogDescription>
            {signin.pending
              ? "Add it again to sign in."
              : `${shared ? `It is removed from ${machines?.join(", ")}. ` : ""}Its tasks can't restart on it until you add it again.`}
          </DialogDescription>
        </div>
        <DialogFooter>
          <DialogClose className={button}>Cancel</DialogClose>
          <button className={danger} onClick={remove} type="button">
            {signin.pending ? "Stop" : "Remove"}
          </button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

// A sign-in under way: zerod's answer (the page, and Codex's code), then the code sent (Claude), then its end.
interface Started {
  code?: string | null;
  id: string;
  page: string | null;
}

// An account's sign-in made again (a plan changed since, a login signed out): Claude Code's /login, or ChatGPT's page in
// the tab opened on the click; once in, the new sign-in takes the old one's place, its tasks and name.
function AgainCard({
  again,
  finalFocus,
  onClose,
  onFailed,
}: {
  again: { signin: SignIn; tab: Window | null };
  finalFocus: RefObject<HTMLElement | null>;
  onClose: () => void;
  onFailed: (id: string, said: string) => void;
}) {
  const failed = useCallback(
    (said: string) => onFailed(again.signin.id, said),
    [onFailed, again.signin.id]
  );
  return (
    <Sheet
      finalFocus={finalFocus}
      locked
      mark={again.signin.cli}
      onClose={onClose}
      title={`Sign in again: ${again.signin.label}`}
      width="w-[min(660px,calc(100vw-2rem))]"
    >
      <div
        className={`${panel} flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-4`}
      >
        <SignInFlow
          flow={again.signin.cli === "claude" ? "login" : "chatgpt"}
          onClose={onClose}
          onFailed={failed}
          replaces={again.signin.id}
          tab={again.tab}
        />
      </div>
    </Sheet>
  );
}

// Claude Code's /login or setup-token, or Codex's device code, run by zerod (the last two under the name typed
// first: a token has no email, and Codex's device sign-in keeps its name until zerod next starts). Done when its sign-in is no
// longer pending; failed when it's gone from the list, saying why as zerod does (signIns' `failed`).
// What each way of signing in does, in a line.
const flowSays: Record<Flow, string> = {
  login:
    "Claude Code signs in on Zero's machine. This page never sees the sign-in.",
  token:
    "Claude Code makes a token that lasts a year. It stays on Zero's machine, and this page never sees it.",
  chatgpt:
    "ChatGPT's sign-in page opens in a new tab. The account shows here when you finish.",
  codex:
    "Type the code on ChatGPT's page to sign Codex in. This page never sees the sign-in.",
};

// Where a sign-in stands once named: signed in, refused, or its CLI still starting (nothing once it has).
function FlowState({
  claude,
  done,
  failed,
  started,
}: {
  claude: boolean;
  done: boolean;
  failed: string | null;
  started: boolean;
}) {
  if (done) {
    return (
      <p className="flex items-center gap-2 text-sm" role="status">
        <Icon className="text-green size-4" name="check" />
        Signed in. New {claude ? "Claude" : "Codex"} tasks can run as it.
      </p>
    );
  }
  if (failed) {
    return (
      <p className="text-red text-sm" role="alert">
        {failed}
      </p>
    );
  }
  if (started) {
    return null;
  }
  return (
    <p className="text-muted flex items-center gap-2 text-sm" role="status">
      <Spinner size={16} />
      Starting {claude ? "Claude Code" : "Codex"}…
    </p>
  );
}

// Where a sign-in under way ended: listed and no longer pending, or (signed in again) gone into the account it
// replaces (signIns' `replaced`); else gone from the list, with zerod's reason.
function useEnded(id?: string) {
  const listed = useZero((s) =>
    id ? s.accounts?.signins.find((a) => a.id === id) : undefined
  );
  const into = useZero((s) => (id ? s.accounts?.replaced[id] : undefined));
  const reason = useZero((s) =>
    id ? s.accounts?.failed[id]?.reason : undefined
  );
  return {
    listed,
    done: !!id && ((!!listed && !listed.pending) || !!into),
    gone: !!id && !listed && !into,
    reason,
  };
}

// Why a sign-in failed, for the account's row (a sign-in again): zerod's words alone, without the sheet's Try again.
function useFailedSaid(
  ended: { problem: string | null; gone: boolean; reason?: string },
  onFailed?: (said: string) => void
) {
  const reason = ended.problem ?? (ended.gone ? ended.reason : null);
  useEffect(() => {
    if (reason) {
      onFailed?.(`${capital(reason)}${reason.endsWith(".") ? "" : "."}`);
    }
  }, [reason, onFailed]);
}

function SignInFlow({
  flow,
  onClose,
  onFailed,
  tab: opened,
  replaces,
}: {
  flow: Flow;
  onClose: () => void;
  onFailed?: (said: string) => void;
  tab?: Window | null;
  replaces?: string;
}) {
  const claude = flow === "login" || flow === "token";
  const browser = flow === "chatgpt";
  const tab = useRef<Window | null>(opened ?? null);
  // Back on this tab with the sign-in still open (cameBack): the address box is offered, and opened on a click.
  const [lost, setLost] = useState(false);
  const [pasting, setPasting] = useState(false);
  const [label, setLabel] = useState("");
  const [started, setStarted] = useState<Started | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [code, setCode] = useState("");
  const [sent, setSent] = useState(false);
  const [sending, setSending] = useState(false);
  const [copied, copyCode] = useCopied();
  // A code zerod didn't take (not one line): the CLI still waits, so it's said under the field.
  const [refused, setRefused] = useState<string | null>(null);
  // Attempt 0 asks the name: a token's, which zerod can't name. Claude Code's /login and Codex's sign-in start at
  // once, each account named by its email.
  const [attempt, setAttempt] = useState(flow === "token" ? 0 : 1);
  const { listed, done, gone, reason } = useEnded(started?.id);
  const failed = problem ?? (gone ? endedWords(reason) : null);
  useFailedSaid({ problem, gone, reason }, onFailed);

  // One sign-in an attempt, though React runs an effect twice in development: the attempt started is kept in a ref,
  // which outlives that second run. An answer that comes once the dialog has closed, or after a newer attempt, is let go.
  const begun = useRef<number>(0);
  const closed = useRef<boolean>(false);
  useEffect(() => {
    closed.current = false;
    return () => {
      closed.current = true;
    };
  }, []);
  // The name as typed when an attempt starts: typing it isn't a new attempt.
  const named = useEffectEvent(() => label.trim() || undefined);
  useEffect(() => {
    // Attempt 0 is the name, asked before anything starts.
    if (begun.current === attempt) {
      return;
    }
    begun.current = attempt;
    setStarted(null);
    setProblem(null);
    setCode("");
    setSent(false);
    setRefused(null);
    setLost(false);
    setPasting(false);
    const stale = () => closed.current || begun.current !== attempt;
    const name = named();
    const begin = () => {
      if (flow === "login") {
        return zero.claudeSignIn(name, replaces);
      }
      if (flow === "chatgpt") {
        return zero.codexSignIn(name, replaces);
      }
      return flow === "token" ? zero.claudeToken(name) : zero.codexDevice(name);
    };
    // ChatGPT's page goes in the tab opened on the click, cut off from this one; none to show, it closes.
    const show = (page: string | null) => {
      const its = tab.current;
      tab.current = null;
      if (its && page && !stale()) {
        its.opener = null;
        its.location.href = page;
      } else {
        its?.close();
      }
    };
    begin()
      .then(async (answer) => {
        show(answer.page);
        if (stale()) {
          try {
            await zero.deleteSignIn(answer.id);
          } catch {
            // Gone already: nothing left to tidy.
          }
          return;
        }
        // Listed before it's watched: gone from a list read after this answer is a sign-in that ended.
        await zero.signIns();
        setStarted(answer);
        if (!answer.page) {
          setProblem(noPage[flow]);
        }
      })
      .catch((e: Error) => {
        show(null);
        return !stale() && setProblem(e.message);
      });
  }, [flow, attempt, replaces]);

  // Left before it ended: the sign-in goes, rather than waiting in the list for its CLI's time to run out.
  const drop = useCallback(() => {
    if (started && listed?.pending) {
      zero.deleteSignIn(started.id).catch(() => undefined);
    }
  }, [started, listed]);
  const close = useCallback(() => {
    drop();
    onClose();
  }, [drop, onClose]);

  const send = useCallback(
    async (e: FormEvent) => {
      e.preventDefault();
      if (!(started && code.trim())) {
        return;
      }
      setSending(true);
      setRefused(null);
      try {
        await (browser
          ? zero.codexCallback(code.trim())
          : zero.signInCode(started.id, code.trim()));
        setSent(true);
      } catch (error) {
        setRefused(errorText(error));
      } finally {
        setSending(false);
      }
    },
    [started, code, browser]
  );

  const copy = useCallback(() => {
    if (started?.code) {
      copyCode(started.code);
    }
  }, [started, copyCode]);
  const beginFirst = useCallback(() => setAttempt(1), []);
  const retry = useCallback(() => {
    drop();
    if (browser) {
      tab.current = window.open("", "_blank");
    }
    setAttempt((was) => was + 1);
  }, [drop, browser]);
  const paste = useCallback(() => setPasting(true), []);

  const name = claude ? "Claude" : "ChatGPT";
  // The sign-in page while the user is still to sign in there.
  const waiting = failed || done ? undefined : started?.page;
  const naming = attempt === 0;
  useEffect(
    () =>
      browser && waiting
        ? cameBack(document, window, 4000, () => setLost(true))
        : undefined,
    [browser, waiting]
  );
  // Signed in with ChatGPT: done, as the Mac's sheet, which closes once the account is listed.
  useEffect(() => {
    if (browser && done) {
      onClose();
    }
  }, [browser, done, onClose]);
  return (
    <>
      <div className="flex flex-col gap-1.5">
        <h4 className={sheetTitle}>
          {flow === "token" ? "Use a token instead" : `Sign in with ${name}`}
        </h4>
        <p className={sheetSays}>{flowSays[flow]}</p>
      </div>
      {naming ? (
        <NameForm
          label={label}
          next={beginFirst}
          placeholder={claude ? "Claude" : "Codex"}
          setLabel={setLabel}
        />
      ) : (
        <FlowState
          claude={claude}
          done={done}
          failed={failed}
          started={!!started}
        />
      )}
      {started && waiting && browser ? (
        <OnItsPage lost={lost} page={waiting} paste={paste} pasting={pasting}>
          <CodeToPaste
            code={code}
            flow={flow}
            refused={refused}
            send={send}
            sending={sending}
            sent={sent}
            setCode={setCode}
          />
        </OnItsPage>
      ) : null}
      {started && waiting && !browser ? (
        <ol className="flex flex-col gap-4 text-sm">
          <PageStep flow={flow} name={name} page={waiting} />
          {flow === "codex" ? (
            <CodeToType code={started.code} copied={copied} copy={copy} />
          ) : (
            <CodeToPaste
              code={code}
              flow={flow}
              refused={refused}
              send={send}
              sending={sending}
              sent={sent}
              setCode={setCode}
            />
          )}
        </ol>
      ) : null}
      <FlowButtons
        cancel={close}
        done={done}
        failed={!!failed}
        naming={naming}
        onClose={onClose}
        retry={retry}
      />
    </>
  );
}

// A sign-in whose CLI showed no page.
const noPage: Record<Flow, string> = {
  login: "Claude Code didn't show its sign-in page.",
  token: "Claude Code didn't show its sign-in page.",
  chatgpt: "Codex didn't show its sign-in page.",
  codex: "Codex didn't show its sign-in page and code.",
};

// Codex's browser sign-in under way, as the Mac's: its page in a new tab, with Open it again. Only once the user is
// back here with nothing done, one quiet line, which opens the box for the address the page ended on (a browser on
// another machine: the page ends on Zero's machine's localhost, which it can't reach). Its line's place is kept.
function OnItsPage({
  page,
  lost,
  pasting,
  paste,
  children,
}: {
  page: string;
  lost: boolean;
  pasting: boolean;
  paste: () => void;
  children: ReactNode;
}) {
  return (
    <div className="flex flex-col gap-3 text-sm">
      <p
        className="text-muted flex flex-wrap items-center gap-x-2"
        role="status"
      >
        <Spinner size={14} />
        Finish signing in on ChatGPT's page.
        <Anchor className={propertyLink} href={page}>
          Open it again
        </Anchor>
      </p>
      {pasting ? (
        <ol>{children}</ol>
      ) : (
        <button
          aria-hidden={lost ? undefined : true}
          className={`text-muted hover:text-ink self-start text-left ${lost ? "" : "invisible"}`}
          onClick={paste}
          tabIndex={lost ? undefined : -1}
          type="button"
        >
          The sign-in page didn't load?
        </button>
      )}
    </div>
  );
}

// Why a sign-in ended with no account, said with what to do.
const endedWords = (reason?: string) =>
  `${reason ? `${capital(reason)}.` : "Sign-in didn't finish."} Try again for a new code.`;

// A token's name, asked before its sign-in starts: zerod can't name a token.
function NameForm({
  label,
  setLabel,
  placeholder,
  next,
}: {
  label: string;
  setLabel: (label: string) => void;
  placeholder: string;
  next: () => void;
}) {
  const submit = useCallback(
    (e: FormEvent) => {
      e.preventDefault();
      next();
    },
    [next]
  );
  const type = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setLabel(e.target.value),
    [setLabel]
  );
  return (
    <form id="sign-in-name" onSubmit={submit}>
      <label className={fieldLabel}>
        Name
        <input
          autoFocus
          className={field}
          data-1p-ignore
          onChange={type}
          placeholder={placeholder}
          value={label}
        />
      </label>
    </form>
  );
}

// Step 1: the provider's sign-in page.
function PageStep({
  flow,
  name,
  page,
}: {
  flow: Flow;
  name: string;
  page: string;
}) {
  return (
    <li className="flex flex-col gap-1.5">
      <span className="text-muted">
        {flow === "login"
          ? "1. Sign in on Claude's page. Claude Code opens it on Zero's machine; if it didn't open, open it here."
          : `1. Sign in on ${name}'s page, in a new tab.`}
      </span>
      <Anchor className={`self-start ${propertyLink}`} href={page}>
        Open {name}'s sign-in page
      </Anchor>
    </li>
  );
}

// Step 2 for Codex: the code to type on ChatGPT's page, and Copy.
function CodeToType({
  code,
  copied,
  copy,
}: {
  code?: string | null;
  copied: boolean;
  copy: () => void;
}) {
  return (
    <li className="flex flex-col gap-1.5">
      <span className="text-muted">2. Type this code there.</span>
      <div className="flex items-center gap-2">
        <figure aria-label="Code to type">
          <code className="bg-well rounded-lg px-3 py-1.5 font-mono text-lg tracking-wider select-all">
            {code}
          </code>
        </figure>
        <button
          aria-label={copied ? "Copied" : "Copy the code"}
          className={iconButton}
          onClick={copy}
          title="Copy the code"
          type="button"
        >
          {copied ? (
            <Icon className="size-4" name="check" />
          ) : (
            <Icon className="size-4" name="copy" />
          )}
        </button>
      </div>
      <span className="text-muted flex items-center gap-2" role="status">
        <Spinner size={14} />
        Waiting for you to sign in…
      </span>
    </li>
  );
}

const pasteSays: Record<Flow, string> = {
  login: "2. If Claude's page shows a code, paste it here.",
  token: "2. Paste the code Claude shows.",
  chatgpt: "Paste the address the sign-in page ended on.",
  codex: "",
};

// Step 2 for Claude: the code its page shows, pasted here and sent to the CLI. For ChatGPT's, the address its page
// ended on, for zerod to hand to Codex.
function CodeToPaste({
  flow,
  code,
  setCode,
  send,
  sent,
  sending,
  refused,
}: {
  flow: Flow;
  code: string;
  setCode: (code: string) => void;
  send: (e: FormEvent) => void;
  sent: boolean;
  sending: boolean;
  refused: string | null;
}) {
  const type = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setCode(e.target.value),
    [setCode]
  );
  return (
    <li>
      <form className="flex flex-col gap-1.5" onSubmit={send}>
        <label className="text-muted" htmlFor="sign-in-code">
          {pasteSays[flow]}
        </label>
        <div className="flex gap-2">
          <input
            autoComplete="off"
            autoFocus
            className={`${field} min-w-0 flex-1 font-mono`}
            disabled={sent}
            id="sign-in-code"
            onChange={type}
            spellCheck={false}
            value={code}
          />
          <button
            className={primary}
            disabled={sent || sending || !code.trim()}
            type="submit"
          >
            Send
          </button>
        </div>
        {refused ? (
          <span className="text-red" role="alert">
            {refused}
          </span>
        ) : null}
        {(sent || flow === "login") && (
          <span className="text-muted flex items-center gap-2" role="status">
            <Spinner size={14} />
            {sent
              ? `Checking the ${flow === "chatgpt" ? "address" : "code"}…`
              : "Waiting for you to sign in…"}
          </span>
        )}
      </form>
    </li>
  );
}

// Done once the account is listed; else Cancel, with Continue after the name and Try again after a failure.
function FlowButtons({
  done,
  naming,
  failed,
  onClose,
  cancel,
  retry,
}: {
  done: boolean;
  naming: boolean;
  failed: boolean;
  onClose: () => void;
  cancel: () => void;
  retry: () => void;
}) {
  return (
    <DialogFooter>
      {done ? (
        <button autoFocus className={primary} onClick={onClose} type="button">
          Done
        </button>
      ) : (
        <>
          <button className={button} onClick={cancel} type="button">
            Cancel
          </button>
          {naming ? (
            <button className={primary} form="sign-in-name" type="submit">
              Continue
            </button>
          ) : null}
          {failed ? (
            <button className={primary} onClick={retry} type="button">
              Try again
            </button>
          ) : null}
        </>
      )}
    </DialogFooter>
  );
}

// An API key typed here: Claude's (Anthropic) or OpenCode's, for one provider. zerod takes it on its own page and
// through the relay alike (sealed end to end), keeps it in a file only the user reads, and never shows it again.
function KeyForm({
  cli,
  provider: first,
  onClose,
  onTyped,
}: {
  cli: Provider;
  provider?: (typeof openCode)[number];
  onClose: () => void;
  onTyped: (typed: boolean) => void;
}) {
  // OpenCode's key: whose, picked here.
  const [provider, setProvider] = useState(first);
  const [label, setLabel] = useState("");
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const title = provider ? `${provider.name} key` : "Anthropic API key";
  // Picked on a phone, under the tiles: brought into view, its Key field first.
  const form = useRef<HTMLFormElement>(null);
  useEffect(() => {
    form.current?.scrollIntoView({ block: "nearest" });
  }, []);
  const save = useCallback(
    async (e: FormEvent) => {
      e.preventDefault();
      setBusy(true);
      setError(null);
      try {
        await zero.saveKey({
          cli,
          label: label.trim() || (provider?.name ?? title),
          variable: provider?.variable,
          value: key.trim(),
        });
        onClose();
      } catch (failure) {
        setError(`Zero couldn't save it: ${errorText(failure)}`);
        setBusy(false);
      }
    },
    [cli, label, provider, title, key, onClose]
  );
  const typeLabel = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setLabel(e.target.value),
    []
  );
  const typeKey = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => {
      setKey(e.target.value);
      onTyped(!!e.target.value);
    },
    [onTyped]
  );
  return (
    <form className="flex flex-col gap-4" onSubmit={save} ref={form}>
      <div className="flex flex-col gap-1.5">
        <h4 className={sheetTitle}>{title}</h4>
        <p className={sheetSays}>
          {provider
            ? `Given to OpenCode as ${provider.variable}.`
            : "Billed per use."}{" "}
          It stays on Zero's machine, and Zero never shows it again.
        </p>
      </div>
      {provider ? (
        <fieldset
          aria-label="Provider"
          className="flex min-w-0 flex-wrap gap-1.5"
        >
          {openCode.map((p) => (
            <ProviderChip
              key={p.name}
              p={p}
              pick={setProvider}
              pressed={p === provider}
            />
          ))}
        </fieldset>
      ) : null}
      <label className={fieldLabel}>
        Key
        <input
          autoComplete="off"
          className={`${field} font-mono`}
          onChange={typeKey}
          spellCheck={false}
          type="password"
          value={key}
        />
      </label>
      <label className={fieldLabel}>
        Name (optional)
        <input
          className={field}
          data-1p-ignore
          onChange={typeLabel}
          placeholder={provider?.name ?? title}
          value={label}
        />
      </label>
      {error ? (
        <p className="text-red text-sm" role="alert">
          {error}
        </p>
      ) : null}
      <DialogFooter>
        <button
          className={button}
          disabled={busy}
          onClick={onClose}
          type="button"
        >
          Cancel
        </button>
        <button
          className={primary}
          disabled={busy || !key.trim()}
          type="submit"
        >
          Save
        </button>
      </DialogFooter>
    </form>
  );
}

// One of OpenCode's providers, as a chip: the key is its.
function ProviderChip({
  p,
  pressed,
  pick,
}: {
  p: (typeof openCode)[number];
  pressed: boolean;
  pick: (p: (typeof openCode)[number]) => void;
}) {
  const click = useCallback(() => pick(p), [pick, p]);
  return (
    <button
      aria-pressed={pressed}
      className={`${button} bg-well aria-pressed:bg-knob aria-pressed:text-on-knob rounded-full`}
      onClick={click}
      type="button"
    >
      {p.name}
    </button>
  );
}

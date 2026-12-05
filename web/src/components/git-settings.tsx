import {
  type ChangeEvent,
  type FormEvent,
  useCallback,
  useEffect,
  useMemo,
  useState,
} from "react";
import {
  type AgentGit,
  gitOf,
  type SettingsChange,
  type ZeroSettings,
} from "../lib/settings";
import { zero } from "../lib/zero";

import { Row, Section, Switch } from "./settings";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "./ui/dialog";
import { button, control, field, primary } from "./ui/look";

// Agents › Defaults › Git, as the Mac's: who agents commit as, and whether their key is on that account. A browser can't
// choose the key (gitKey is the Mac's only): without one, agents commit as the user, and the row says so.
export function GitSection({
  settings,
  change,
}: {
  settings: ZeroSettings;
  change: (given: SettingsChange) => Promise<boolean>;
}) {
  const git = useMemo(() => gitOf(settings), [settings]);
  const key = settings.gitPublicKey;
  const [choosing, setChoosing] = useState(false);
  // The key's title among the account's signing keys on GitHub: null when it isn't one, undefined until checked.
  const [keyTitle, setKeyTitle] = useState<string | null | undefined>(
    undefined
  );
  // configure replaces git whole: the fields this page doesn't show go back as they were read.
  const save = useCallback(
    (given: Partial<AgentGit>) => change({ git: { ...git, ...given } }),
    [git, change]
  );
  const saveEnabled = useCallback(
    (enabled: boolean) => save({ enabled }),
    [save]
  );
  const choose = useCallback(() => setChoosing(true), []);
  const stopChoosing = useCallback(() => setChoosing(false), []);
  useEffect(() => {
    setKeyTitle(undefined);
    if (!(key && git.enabled && git.login)) {
      return;
    }
    zero.gitCheck(git.login).then(setKeyTitle, () => setKeyTitle(undefined));
  }, [key, git.enabled, git.login]);
  // The lookup's refusal is the dialog's to say (it stays open on one); the save's, the page's.
  const use = useCallback(
    async (login: string) => {
      const found = await zero.gitAccount(login);
      await save({
        login: found.login,
        name: found.name ?? "",
        email: found.email ?? "",
      });
    },
    [save]
  );
  return (
    <Section hides={git.enabled ? undefined : ["Signing key"]} title="Git">
      <Row
        detail="Agents sign commits with their own key, not yours."
        title="Agents commit as their own account"
      >
        <Switch
          label="Agents commit as their own account"
          on={git.enabled}
          onChange={saveEnabled}
        />
      </Row>
      <PushRow git={git} save={save} />
      {git.enabled ? (
        <Row
          detail={
            git.email
              ? `${git.name} · ${git.email}`
              : "The GitHub account that commits and signs."
          }
          title={git.login || "Account"}
        >
          <button className={control} onClick={choose} type="button">
            {git.login ? "Change" : "Choose"}
          </button>
        </Row>
      ) : null}
      {git.enabled ? (
        <Row
          detail={
            key
              ? (keyTitle ?? short(key))
              : "None yet: until Zero has one, agents commit as you."
          }
          title="Signing key"
        >
          {key && git.login && keyTitle !== undefined && (
            <span
              className={`bg-well shrink-0 rounded-full px-2 py-0.5 text-xs font-medium ${keyTitle ? "text-green" : "text-orange"}`}
              title={
                keyTitle
                  ? "One of the account's signing keys: its commits show as Verified"
                  : "Add it to the account as a signing key, or its commits show as Unverified"
              }
            >
              {keyTitle ? `On ${git.login}` : `Not on ${git.login}`}
            </span>
          )}
        </Row>
      ) : null}
      {choosing ? (
        <Account kept={git.login} onClose={stopChoosing} use={use} />
      ) : null}
    </Section>
  );
}

// As the Mac's GitHub › Agents: on its own, with or without agents' account; on and held while agents' own token
// pushes over HTTPS itself.
function PushRow({
  git,
  save,
}: {
  git: AgentGit;
  save: (given: Partial<AgentGit>) => Promise<boolean>;
}) {
  const savePush = useCallback(
    (httpsPush: boolean) => save({ httpsPush }),
    [save]
  );
  return (
    <Row
      detail="Rather than SSH, which may wait on your own key."
      title="Push with the GitHub CLI's sign-in"
    >
      <Switch
        disabled={!!git.scopedToken}
        label="Push with the GitHub CLI's sign-in"
        on={!!(git.httpsPush || git.scopedToken)}
        onChange={savePush}
        title={
          git.scopedToken ? "Agents' own token pushes over HTTPS" : undefined
        }
      />
    </Row>
  );
}

// "ssh-ed25519 AAAAC3Nz…abcdefgh", as the Mac shortens it.
const short = (key: string) => {
  const [kind, body] = key.split(" ");
  return body ? `${kind} ${body.slice(0, 8)}…${body.slice(-8)}` : key;
};

function Account({
  kept,
  use,
  onClose,
}: {
  kept: string;
  use: (login: string) => Promise<void>;
  onClose: () => void;
}) {
  const [login, setLogin] = useState(kept);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = useCallback(
    async (e: FormEvent) => {
      e.preventDefault();
      setBusy(true);
      setError(null);
      try {
        await use(login.trim());
        onClose();
      } catch (failure) {
        setError(
          `Zero couldn't find it: ${failure instanceof Error ? failure.message : String(failure)}`
        );
        setBusy(false);
      }
    },
    [use, login, onClose]
  );
  const openChange = useCallback(
    (open: boolean) => !(open || busy) && onClose(),
    [busy, onClose]
  );
  const type = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setLogin(e.target.value),
    []
  );
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent>
        <form className="flex flex-col gap-4" onSubmit={submit}>
          <div className="flex flex-col gap-1.5">
            <DialogTitle>GitHub account</DialogTitle>
            <DialogDescription>
              Its name and noreply e-mail, as GitHub has them, become the
              committer's.
            </DialogDescription>
          </div>
          <input
            aria-label="GitHub account"
            autoComplete="off"
            className={field}
            data-1p-ignore
            onChange={type}
            placeholder="login"
            spellCheck={false}
            value={login}
          />
          {/* Its line kept: the buttons don't move when it shows. */}
          <p
            className="text-red -my-2 min-h-5 text-sm text-pretty"
            role="alert"
          >
            {error}
          </p>
          <div className="flex justify-end gap-2">
            <DialogClose className={button} disabled={busy} type="button">
              Cancel
            </DialogClose>
            <button
              className={primary}
              disabled={busy || !login.trim()}
              type="submit"
            >
              {busy ? "Looking it up…" : "Use"}
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

import { type FormEvent, useEffect, useState } from "react";
import {
  type AgentGit,
  gitOf,
  type SettingsChange,
  type ZeroSettings,
} from "../lib/settings";
import { zero } from "../lib/zero";

import { Row, Section, Switch } from "./Settings";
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
  const git = gitOf(settings);
  const key = settings.gitPublicKey;
  const [choosing, setChoosing] = useState(false);
  // The key's title among the account's signing keys on GitHub: null when it isn't one, undefined until checked.
  const [keyTitle, setKeyTitle] = useState<string | null | undefined>(
    undefined
  );
  // configure replaces git whole: the fields this page doesn't show go back as they were read.
  const save = (given: Partial<AgentGit>) =>
    change({ git: { ...git, ...given } });
  useEffect(() => {
    setKeyTitle(undefined);
    if (!key || !git.enabled || !git.login) {
      return;
    }
    zero.gitCheck(git.login).then(setKeyTitle, () => setKeyTitle(undefined));
  }, [key, git.enabled, git.login]);
  // The lookup's refusal is the dialog's to say (it stays open on one); the save's, the page's.
  async function use(login: string) {
    const found = await zero.gitAccount(login);
    await save({
      login: found.login,
      name: found.name ?? "",
      email: found.email ?? "",
    });
  }
  return (
    <Section title="Git" hides={git.enabled ? undefined : ["Signing key"]}>
      <Row
        title="Agents commit as their own account"
        detail="Agents sign commits with their own key, not yours."
      >
        <Switch
          label="Agents commit as their own account"
          on={git.enabled}
          onChange={(enabled) => save({ enabled })}
        />
      </Row>
      {git.enabled && (
        <Row
          title={git.login || "Account"}
          detail={
            git.email
              ? `${git.name} · ${git.email}`
              : "The GitHub account that commits and signs."
          }
        >
          <button
            type="button"
            onClick={() => setChoosing(true)}
            className={control}
          >
            {git.login ? "Change" : "Choose"}
          </button>
        </Row>
      )}
      {git.enabled && (
        <Row
          title="Signing key"
          detail={
            key
              ? (keyTitle ?? short(key))
              : "None yet: until Zero has one, agents commit as you."
          }
        >
          {key && git.login && keyTitle !== undefined && (
            <span
              title={
                keyTitle
                  ? "One of the account's signing keys: its commits show as Verified"
                  : "Add it to the account as a signing key, or its commits show as Unverified"
              }
              className={`shrink-0 rounded-full bg-well px-2 py-0.5 text-xs font-medium ${keyTitle ? "text-green" : "text-orange"}`}
            >
              {keyTitle ? `On ${git.login}` : `Not on ${git.login}`}
            </span>
          )}
        </Row>
      )}
      {choosing && (
        <Account
          kept={git.login}
          use={use}
          onClose={() => setChoosing(false)}
        />
      )}
    </Section>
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
  async function submit(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await use(login.trim());
      onClose();
    } catch (e) {
      setError(
        `Zero couldn't find it: ${e instanceof Error ? e.message : String(e)}`
      );
      setBusy(false);
    }
  }
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onClose()}>
      <DialogContent>
        <form onSubmit={submit} className="flex flex-col gap-4">
          <div className="flex flex-col gap-1.5">
            <DialogTitle>GitHub account</DialogTitle>
            <DialogDescription>
              Its name and noreply e-mail, as GitHub has them, become the
              committer's.
            </DialogDescription>
          </div>
          <input
            data-1p-ignore
            aria-label="GitHub account"
            value={login}
            onChange={(e) => setLogin(e.target.value)}
            placeholder="login"
            autoComplete="off"
            spellCheck={false}
            className={field}
          />
          {/* Its line kept: the buttons don't move when it shows. */}
          <p
            role="alert"
            className="-my-2 min-h-5 text-sm text-pretty text-red"
          >
            {error}
          </p>
          <div className="flex justify-end gap-2">
            <DialogClose type="button" disabled={busy} className={button}>
              Cancel
            </DialogClose>
            <button
              type="submit"
              disabled={busy || !login.trim()}
              className={primary}
            >
              {busy ? "Looking it up…" : "Use"}
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

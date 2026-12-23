import {
  type FormEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { accountServed, session } from "../lib/account";
import {
  canonical,
  codeProblem,
  type Event,
  forgetHere,
  madeWords,
  next,
  once,
  otherNetwork,
  type Redeemed,
  redeem,
  type Step,
  untilPaired,
} from "../lib/link";
import { shortOf } from "../lib/relabel";
import { pairBy } from "../lib/remote";
import { type Pairing, pairing } from "../lib/remote-link";
import { zero } from "../lib/zero";
import { AddScreen, type At, checks, look } from "./add-machine";
import { Logo } from "./logo";
import { screenTitle } from "./passkey-first";
import { button, field, hint, primary } from "./ui/look";
import { Spinner } from "./ui/spinner";
import { ZeroAccount } from "./zero-account";

// /link (lib/link.ts): sign in, the code from `zero login`, the machine dialled with it, then Add's rows on the page.
// One column, its steps in the same place. The one reload: after a sign-in here, and after Done.

// A machine waiting on the user's Allow holds the handshake up to 5 minutes (zerod): a little longer here.
const PAIR_WAIT = 5.5 * 60_000;
// The Allow's hint, once the machine hasn't answered for this long.
const ALLOW_HINT = 3000;

const KINDS: Record<string, string> = {
  mac: "Mac",
  linux: "Linux",
  windows: "Windows",
};

// The page's link put on the machine by its code. The checks' page is the machine already (the mock's /ws).
async function dial(m: Redeemed, code: string, before?: Pairing) {
  if (checks()) {
    return untilPaired(zero, null, PAIR_WAIT);
  }
  await pairBy({ relay: m.relay, mac: m.mac, key: m.noise, code }, before);
  zero.relink();
  return untilPaired(zero, shortOf(m.noise), PAIR_WAIT);
}

// Cancel, or a machine that can't be added: this browser taken off it (if the link reached it), its pairing gone
// here, and the one in use before back. A machine not added keeps nothing of this browser.
async function undial(machine: Redeemed, before?: Pairing) {
  if (checks()) {
    return;
  }
  const { status, on } = zero.state;
  if (status === "ready" && on === shortOf(machine.noise)) {
    await forgetHere(zero);
  }
  await pairing.remove();
  if (before && !before.code) {
    await pairing.put(before);
  }
  zero.relink();
}

export function LinkPage() {
  const [served, setServed] = useState<boolean | null>(null);
  const [step, setStep] = useState<Step | null>(null);
  const now = useRef<Step | null>(null);
  // The code typed, for the dial: in this page's memory only.
  const code = useRef("");
  const keep = useCallback((typed: string) => {
    code.current = typed;
  }, []);
  const reload = useMemo(() => once((to) => location.replace(to)), []);
  const dispatch = useCallback(
    (event: Event) => {
      const moved = next(now.current ?? { kind: "code" }, event);
      now.current = moved.step;
      setStep(moved.step);
      if (moved.reload) {
        reload(moved.reload);
      }
    },
    [reload]
  );
  useEffect(() => {
    const start = async () => {
      const ok = await accountServed();
      setServed(ok);
      if (ok) {
        const who = await session().catch(() => null);
        now.current = who ? { kind: "code" } : { kind: "signIn" };
        setStep(now.current);
      }
    };
    start();
  }, []);
  const signedIn = useCallback(
    () => dispatch({ type: "signedIn" }),
    [dispatch]
  );
  if (step?.kind === "signIn") {
    return (
      <ZeroAccount
        standalone
        then={signedIn}
        title="Sign in to add a machine"
      />
    );
  }
  return (
    <Column>
      {served === false ? (
        <p className={hint}>
          This page has no account server. Open console.withzero.dev/link
          instead.
        </p>
      ) : null}
      {step?.kind === "code" ? (
        <CodeStep dispatch={dispatch} keep={keep} said={step.said} />
      ) : null}
      {step?.kind === "pairing" || step?.kind === "add" ? (
        <MachineStep
          code={code.current}
          dispatch={dispatch}
          machine={step.machine}
        />
      ) : null}
    </Column>
  );
}

// The page's column, its height kept whatever the step, so nothing moves as one takes another's place.
function Column({ children }: { children: ReactNode }) {
  return (
    <div className="h-full overflow-y-auto">
      <div className="mx-auto flex min-h-[520px] max-w-[480px] flex-col gap-6 px-4 pt-[max(24px,12vh)] pb-10">
        <Logo className="size-7" />
        {children}
      </div>
    </div>
  );
}

// The code is only in this field's state and the redeem's body: never in the address.
function CodeStep({
  said,
  dispatch,
  keep,
}: {
  said?: string;
  dispatch: (event: Event) => void;
  keep: (code: string) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [wrong, setWrong] = useState<string | null>(null);
  const submit = useCallback(
    async (e: FormEvent<HTMLFormElement>) => {
      e.preventDefault();
      const typed = String(new FormData(e.currentTarget).get("code") ?? "");
      const problem = codeProblem(typed);
      if (problem) {
        return setWrong(problem);
      }
      setBusy(true);
      setWrong(null);
      const code = canonical(typed) ?? "";
      const answer = await redeem(code);
      keep(code);
      setBusy(false);
      dispatch({ type: "redeemed", answer });
    },
    [dispatch, keep]
  );
  const shown = wrong ?? said;
  return (
    <form className="flex flex-col gap-4" onSubmit={submit}>
      <div className="flex flex-col gap-1.5">
        <h1 className={screenTitle}>Enter the code from your terminal</h1>
        <p className={hint}>
          Run zero login on the machine you're adding. It shows a code like
          WDJB-MJHT.
        </p>
      </div>
      <input
        aria-invalid={!!shown}
        aria-label="Code"
        autoCapitalize="characters"
        autoComplete="off"
        className={`${field} font-mono text-lg tracking-widest uppercase`}
        disabled={busy}
        maxLength={12}
        name="code"
        placeholder="XXXX-XXXX"
        required
        spellCheck={false}
      />
      <p className="text-red min-h-5 text-sm" role="alert">
        {shown ?? ""}
      </p>
      <div className="flex justify-end">
        <button className={primary} disabled={busy} type="submit">
          {busy ? <Spinner /> : null}
          Continue
        </button>
      </div>
    </form>
  );
}

function MachineStep({
  machine,
  code,
  dispatch,
}: {
  machine: Redeemed;
  code: string;
  dispatch: (event: Event) => void;
}) {
  const [at, setAt] = useState<At | null>(null);
  const [slow, setSlow] = useState(false);
  const before = useRef<Pairing | undefined>(undefined);
  // Cancelled while it dialled: what the dial says after is not heard.
  const gone = useRef(new AbortController());
  useEffect(() => {
    const allow = setTimeout(() => setSlow(true), ALLOW_HINT);
    const fail = async (said: string, undo: boolean) => {
      clearTimeout(allow);
      if (gone.current.signal.aborted) {
        return;
      }
      if (undo) {
        await undial(machine, before.current).catch(() => undefined);
      }
      dispatch({ type: "pairRefused", said });
    };
    const run = async () => {
      before.current = await pairing.get();
      try {
        await dial(machine, code, before.current);
      } catch (e) {
        // Refused by the link: it has put the pairing from before back itself. Not answered: undone here.
        return fail((e as Error).message, !zero.state.refused);
      }
      clearTimeout(allow);
      if (gone.current.signal.aborted) {
        return;
      }
      const found = await look({ mac: machine.mac, check: null }).catch(
        () => null
      );
      if (!found) {
        return fail(
          `${machine.name} is in a Zero account already, or this browser is signed out.`,
          true
        );
      }
      setAt(found);
      dispatch({ type: "paired" });
    };
    run();
    return () => clearTimeout(allow);
  }, [machine, code, dispatch]);
  const close = useCallback(
    async (done: boolean) => {
      if (done) {
        return dispatch({ type: "done" });
      }
      gone.current.abort();
      await undial(machine, before.current).catch(() => undefined);
      dispatch({ type: "cancel" });
    },
    [dispatch, machine]
  );
  const cancel = useCallback(() => close(false), [close]);
  if (!at) {
    return (
      <div className="flex flex-col gap-4">
        <h1 className={screenTitle}>Linking to {machine.name}…</h1>
        <p className={`${hint} min-h-5`} role="status">
          {slow ? "If Zero asks you to allow this browser, allow it." : ""}
        </p>
        <Spinner />
        <div className="flex justify-end">
          <button className={button} onClick={cancel} type="button">
            Cancel
          </button>
        </div>
      </div>
    );
  }
  return (
    <AddScreen about={<About machine={machine} />} at={at} close={close} page />
  );
}

// The machine's kind, when and where its code was made, and the warnings. The name and kind come from the machine
// alone; the time and places from the account server.
function About({ machine }: { machine: Redeemed }) {
  const away = otherNetwork(machine.from, machine.here);
  return (
    <div className="bg-well flex flex-col gap-1 rounded-lg px-3 py-2 text-sm">
      <p>
        {KINDS[machine.kind] ?? machine.kind} ·{" "}
        {madeWords(machine.madeAt, machine.from)}
      </p>
      {away ? (
        <p className="text-red">
          This code came from another network. Add it only if you just ran zero
          login there.
        </p>
      ) : null}
      <p className="text-muted">
        Only add a machine where you just ran zero login.
      </p>
    </div>
  );
}

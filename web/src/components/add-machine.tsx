import { useCallback, useEffect, useRef, useState } from "react";
import {
  accountServed,
  again,
  attachThisMac,
  keepSecretKey,
  keptHere,
  linkWords,
  machines,
  otherAccount,
  passkeys,
  rekeep,
  type Session,
  session,
  stale,
} from "../lib/account";
import {
  type Later,
  linkAll,
  linkLater,
  othersOf,
  type Row,
  targets,
} from "../lib/add-machine";
import { must } from "../lib/must";
import { ADDING, type Adding, LATER } from "../lib/remote";
import { type Pairing, pairing, sideLink } from "../lib/remote-link";
import { makeSecretKey, symbolsOf } from "../lib/secret-key";
import type { Device } from "../lib/settings";
import { useZero, zero } from "../lib/zero";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogTitle,
} from "./ui/dialog";
import { Icon } from "./ui/icon";
import { button, primary } from "./ui/look";
import { Spinner } from "./ui/spinner";
import { Again, ShowKey } from "./zero-account";

// The Add screen (lib/add-machine.ts): after a link (zero login's) paired this tab with a machine in no account, and
// the browser is signed in. Loaded only then (__root.tsx), so the first load doesn't carry it.

const readLater = (): Later[] => {
  try {
    return JSON.parse(localStorage.getItem(LATER) ?? "[]") as Later[];
  } catch {
    return [];
  }
};
const changeLater = (change: (list: Later[]) => Later[]) => {
  const list = change(readLater());
  if (list.length) {
    localStorage.setItem(LATER, JSON.stringify(list));
  } else {
    localStorage.removeItem(LATER);
  }
};

const ERROR = /^Error: /u;

// The checks' switch, in a dev build only (as zero.checks.join): the other machines and their ops answered by the
// mock (mockAddPaired, mockAddReach, mockOnMachine), the page itself on the mock's /ws. A production build drops it.
const checks = () =>
  import.meta.env.DEV && localStorage.getItem("zero.checks.add") === "1";
async function mock(op: string, fields: Record<string, unknown> = {}) {
  const answer = (await (
    await fetch("/op", {
      method: "POST",
      body: JSON.stringify({ op, ...fields }),
    })
  ).json()) as { ok: boolean; result?: unknown; error?: string };
  if (!answer.ok) {
    throw new Error(String(answer.error).replace(ERROR, ""));
  }
  return answer.result;
}
const mocked = async (mac: string) =>
  (await mock("mockAddReach", { mac }))
    ? {
        call: (call: string, fields?: Record<string, unknown>) =>
          mock("mockOnMachine", { mac, call, fields }),
      }
    : null;

// This browser's pairings: the checks' machines in a dev build with the switch on.
const pairedHere = () =>
  checks() ? (mock("mockAddPaired") as Promise<Pairing[]>) : pairing.all();

const onPage = {
  call: (op: string, fields?: Record<string, unknown>) => zero.call(op, fields),
};

// A caller on each machine asked for: the page's own link for the machine in use, else a second link by its pairing.
function reacher(all: Pairing[], using?: string) {
  const opened: { close: () => void }[] = [];
  const reach = async (mac: string) => {
    if (mac === using) {
      return onPage;
    }
    if (checks()) {
      return mocked(mac);
    }
    const kept = all.find((p) => p.mac === mac);
    const side = kept ? await sideLink(kept) : null;
    if (side) {
      opened.push(side);
    }
    return side;
  };
  const close = () => {
    for (const side of opened.splice(0)) {
      side.close();
    }
  };
  return { reach, close };
}

/** On a page load: the machines an Add couldn't reach, linked now if both are connected. Never fails. */
export async function laterOnLoad() {
  try {
    const list = readLater();
    if (!list.length) {
      return;
    }
    const [now, all] = await Promise.all([pairing.get(), pairedHere()]);
    // The checks' page is N itself, on the mock's /ws ("mock-n", as the check marks it).
    const { reach, close } = reacher(all, checks() ? "mock-n" : now?.mac);
    await linkLater(
      list,
      all.map((p) => p.mac),
      { reach, later: changeLater }
    ).finally(close);
  } catch (error) {
    console.info(
      "zero: machines kept for later not linked:",
      (error as Error).message
    );
  }
}

interface At {
  check: string | null;
  n: { mac: string; name: string };
  others: Device[];
  paired: Pairing[];
  passkey: boolean;
  targets: { mac: string; name: string }[];
  who: Session;
}

// Whether the screen is for this tab: the console, signed in, and the machine just paired is the one in use and in
// no account. Null drops the tab's mark: the screen is never asked again.
async function look(adding: Adding): Promise<At | null> {
  if (!(await accountServed())) {
    return null;
  }
  const [who, kept, now] = await Promise.all([
    session().catch(() => null),
    keptHere(),
    pairing.get(),
  ]);
  const here = checks() || now?.mac === adding.mac;
  if (!(who && kept && !kept.email && here)) {
    return null;
  }
  const [rows, paired, listed, keys] = await Promise.all([
    zero.call("devices") as Promise<Device[] | undefined>,
    checks() ? (mock("mockAddPaired") as Promise<Pairing[]>) : pairing.all(),
    machines().catch(() => []),
    passkeys().catch(() => []),
  ]);
  const linked = (rows ?? []).flatMap((r) =>
    r.kind === "mac" && r.mac ? [r.mac] : []
  );
  const named = (mac: string) =>
    listed.find((m) => m.mac === mac)?.name ??
    // The checks' machines say their names (mockAddPaired); a pairing has none.
    (paired.find((p) => p.mac === mac) as { name?: string } | undefined)
      ?.name ??
    mac.slice(0, 8);
  return {
    check: adding.check,
    n: { mac: adding.mac, name: kept.name ?? named(adding.mac) },
    others: othersOf(rows ?? []),
    paired,
    passkey: keys.length > 0,
    targets: targets(paired, adding.mac, linked).map((mac) => ({
      mac,
      name: named(mac),
    })),
    who,
  };
}

const marked = (): Adding | null => {
  try {
    return JSON.parse(
      sessionStorage.getItem(ADDING) ?? "null"
    ) as Adding | null;
  } catch {
    return null;
  }
};
const unmark = () => sessionStorage.removeItem(ADDING);

// The account's first machine makes the Secret Key: kept by the machine, then with this passkey (the account page's way).
async function keepFirst(
  made: { first: boolean; network: string; key: string },
  email: string
) {
  if (!made.first) {
    return;
  }
  const symbols = must(symbolsOf(made.key), "The new Secret Key's symbols");
  await keepSecretKey(symbols, made.network, email);
  await rekeep(symbols, made.network);
}

const failed = (e: Error) =>
  otherAccount(e.message)
    ? "This machine is in another Zero account. Sign in to that account to add it."
    : linkWords(e.message);

export default function AddMachine() {
  const [adding] = useState(marked);
  const ready = useZero((s) => s.status === "ready");
  const [at, setAt] = useState<At | null>(null);
  const [open, setOpen] = useState(true);
  useEffect(() => {
    if (!(ready && adding) || at) {
      return;
    }
    look(adding).then(
      (found) => (found ? setAt(found) : unmark()),
      () => unmark()
    );
  }, [ready, adding, at]);
  const close = useCallback(() => {
    unmark();
    setOpen(false);
  }, []);
  return at && open ? <AddScreen at={at} close={close} /> : null;
}

function AddScreen({ at, close }: { at: At; close: () => void }) {
  const { n, others, check, who } = at;
  const { email } = who.user;
  const [removeOthers, setRemoveOthers] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [rows, setRows] = useState<Row[] | null>(null);
  const [asking, setAsking] = useState<"any" | "strong" | null>(null);
  const [key, setKey] = useState<string | null>(null);
  const [done, setDone] = useState(false);
  // Attached, and the key not yet kept: a retry keeps that key, never attaches again.
  const made = useRef<{ first: boolean; network: string; key: string } | null>(
    null
  );
  // Signed in again ("Confirm it's you"): the session read at the start is old, this one isn't.
  const confirmed = useRef(false);
  const go = useCallback(async () => {
    if (!(made.current || confirmed.current) && stale(who)) {
      return setAsking("any");
    }
    setBusy(true);
    setError(null);
    const { reach, close: letGo } = reacher(at.paired, n.mac);
    try {
      if (removeOthers && !made.current) {
        await Promise.allSettled(others.map((d) => zero.removeDevice(d.key)));
      }
      made.current ??= {
        ...(await attachThisMac(email)),
        key: makeSecretKey(),
      };
      const { first } = made.current;
      await keepFirst(made.current, email);
      unmark();
      await linkAll(
        n,
        at.targets,
        { n: onPage, reach, later: changeLater },
        setRows
      );
      setDone(true);
      setKey(first ? made.current.key : null);
    } catch (e) {
      const mode = again(e);
      return mode ? setAsking(mode) : setError(failed(e as Error));
    } finally {
      letGo();
      setBusy(false);
    }
  }, [at, n, others, removeOthers, who, email]);
  const add = useCallback(() => {
    go();
  }, [go]);
  const stopAsking = useCallback(() => setAsking(null), []);
  const signedInAgain = useCallback(() => {
    confirmed.current = true;
    go();
  }, [go]);
  const toggle = useCallback(() => setRemoveOthers((on) => !on), []);
  const openChange = useCallback(
    (opened: boolean) => !(opened || busy) && close(),
    [busy, close]
  );
  if (asking) {
    return (
      <Again
        email={email}
        mode={asking}
        onClose={stopAsking}
        passkey={at.passkey}
        retry={signedInAgain}
      />
    );
  }
  if (key) {
    return (
      <Dialog onOpenChange={openChange} open>
        <DialogContent className="w-[min(560px,calc(100vw-2rem))]">
          <DialogTitle className="sr-only">Your Secret Key</DialogTitle>
          <ShowKey done={close} email={email} secretKey={key} />
        </DialogContent>
      </Dialog>
    );
  }
  const names = new Intl.ListFormat("en", { type: "conjunction" }).format(
    others.map((d) => d.name)
  );
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent className="w-[min(420px,calc(100vw-2rem))]">
        <div className="flex flex-col gap-1.5">
          <DialogTitle className="line-clamp-2 wrap-anywhere">
            Add “{n.name}” to your Zero account
          </DialogTitle>
          <DialogDescription>
            It gets your sign-ins and your other machines' tasks.
          </DialogDescription>
        </div>
        {check ? (
          <div className="bg-well flex items-center justify-between gap-3 rounded-lg px-3 py-2">
            <span className="text-muted text-[13px]">
              Check it matches your terminal
            </span>
            <span className="font-mono text-base tracking-wider">{check}</span>
          </div>
        ) : null}
        {others.length && !rows ? (
          <label className="flex items-start gap-2 text-sm">
            <input
              checked={removeOthers}
              className="accent-knob mt-0.5 size-4 shrink-0"
              disabled={busy}
              onChange={toggle}
              type="checkbox"
            />
            <span>
              Remove the other browsers paired with {n.name}
              <span className="text-muted block text-[13px]">{names}</span>
            </span>
          </label>
        ) : null}
        {rows?.length ? (
          <ul className="flex flex-col">
            {rows.map((row) => (
              <LinkRow key={row.mac} row={row} />
            ))}
          </ul>
        ) : null}
        {done && !rows?.length ? (
          <p className="text-muted text-sm" role="status">
            {n.name} is in your account. This browser has no other machine to
            link it to.
          </p>
        ) : null}
        {error ? (
          <p className="text-red text-sm" role="alert">
            {error}
          </p>
        ) : null}
        <DialogFooter>
          {done ? (
            <button className={primary} onClick={close} type="button">
              Done
            </button>
          ) : (
            <>
              <DialogClose className={button} disabled={busy}>
                Cancel
              </DialogClose>
              <button
                className={primary}
                disabled={busy}
                onClick={add}
                type="button"
              >
                {error ? "Try again" : "Add"}
              </button>
            </>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

const rowWords = (row: Row) => {
  if (row.state === "linking") {
    return `Linking to ${row.name}…`;
  }
  if (row.state === "linked") {
    return `Linked to ${row.name}`;
  }
  if (row.state === "offline") {
    return `${row.name} isn't connected. It links when it's back.`;
  }
  return row.said ?? `${row.name} isn't linked.`;
};

// One line per machine, its height fixed whatever its state, so nothing moves as they change.
function LinkRow({ row }: { row: Row }) {
  return (
    <li className="flex h-9 items-center gap-2 text-sm">
      {row.state === "linking" ? (
        <Spinner />
      ) : (
        <Icon
          className={`size-4 shrink-0 ${row.state === "linked" ? "text-ink" : "text-muted"}`}
          name={row.state === "linked" ? "circle-check" : "triangle-warning"}
        />
      )}
      <span className="min-w-0 truncate" title={rowWords(row)}>
        {rowWords(row)}
      </span>
    </li>
  );
}

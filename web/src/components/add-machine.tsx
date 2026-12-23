import {
  type ChangeEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import {
  accountServed,
  again,
  attachThisMac,
  keepSecretKey,
  keptHere,
  linkWords,
  type Machine,
  machines,
  otherAccount,
  passkeys,
  rekeep,
  type Session,
  session,
  stale,
} from "../lib/account";
import {
  failed,
  type Later,
  laterAdded,
  linkAll,
  linkLater,
  linkOne,
  othersOf,
  type Row,
  runAdd,
  targets,
  toJoin,
} from "../lib/add-machine";
import { inTurn } from "../lib/in-turn";
import { joinByKey, KEY_REFUSED, keyProblem } from "../lib/join";
import { must } from "../lib/must";
import { ADDING, type Adding, LATER } from "../lib/remote";
import { type Pairing, pairing, sideLink } from "../lib/remote-link";
import { makeSecretKey, symbolsOf } from "../lib/secret-key";
import type { Device } from "../lib/settings";
import { useZero, zero } from "../lib/zero";
import { screenTitle } from "./passkey-first";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogTitle,
} from "./ui/dialog";
import { Icon } from "./ui/icon";
import { button, control, field, fieldLabel, hint, primary } from "./ui/look";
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
export const checks = () =>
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

export interface At {
  check: string | null;
  /** The account's machines to join first: a browser in none yet (add-machine.ts toJoin). */
  join: Machine[];
  /** The machines N links already. */
  linked: string[];
  n: { mac: string; name: string };
  named: (mac: string) => string;
  others: Device[];
  paired: Pairing[];
  passkey: boolean;
  targets: { mac: string; name: string }[];
  who: Session;
}

// Whether the screen is for this tab: the console, signed in, and the machine just paired is the one in use and in
// no account. Null drops the tab's mark: the screen is never asked again.
export async function look(adding: Adding): Promise<At | null> {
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
    join: toJoin(
      paired.map((p) => p.mac),
      adding.mac,
      listed
    ),
    linked,
    named,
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

const failedWords = (e: Error) =>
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

// Where the screen draws: a dialog (a pasted link's, older CLIs), or /link's page, in place.
function Frame({
  page,
  wide,
  close,
  busy,
  children,
}: {
  page: boolean;
  wide?: boolean;
  close: () => void;
  busy: boolean;
  children: ReactNode;
}) {
  const openChange = useCallback(
    (opened: boolean) => !(opened || busy) && close(),
    [busy, close]
  );
  if (page) {
    return <div className="flex flex-col gap-4">{children}</div>;
  }
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent
        className={
          wide
            ? "w-[min(560px,calc(100vw-2rem))]"
            : "w-[min(420px,calc(100vw-2rem))]"
        }
      >
        {children}
      </DialogContent>
    </Dialog>
  );
}

const rowLater = (row: Row): Row =>
  failed(row) ? { ...row, state: "later", said: undefined } : row;

/** The Add screen. `close(done)`: Done (true), or Cancel (false). On /link (`page`), drawn in the page with `about`
 *  (the code's machine, when and where it was made) under its title. */
export function AddScreen({
  at,
  close,
  page = false,
  about,
}: {
  at: At;
  close: (done: boolean) => void;
  page?: boolean;
  about?: ReactNode;
}) {
  const { n, others, check, who } = at;
  const { email } = who.user;
  const [removeOthers, setRemoveOthers] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [rows, setRows] = useState<Row[] | null>(null);
  const [asking, setAsking] = useState<"any" | "strong" | null>(null);
  const [key, setKey] = useState<string | null>(null);
  const [done, setDone] = useState(false);
  // A browser in no machine yet: the Secret Key, typed once, joins it to the account's others before the links.
  const [typed, setTyped] = useState("");
  // Attached, and the key not yet kept: a retry keeps that key, never attaches again.
  const made = useRef<{ first: boolean; network: string; key: string } | null>(
    null
  );
  // Joined already: a Try again doesn't join again. The machines it didn't reach, shown as rows after the links.
  const joined = useRef(false);
  const unjoined = useRef<Row[]>([]);
  // Signed in again ("Confirm it's you"): the session read at the start is old, this one isn't.
  const confirmed = useRef(false);
  const go = useCallback(async () => {
    if (at.join.length && !joined.current) {
      const wrong = keyProblem(typed);
      if (wrong) {
        return setError(wrong);
      }
    }
    if (!(made.current || confirmed.current) && stale(who)) {
      return setAsking("any");
    }
    setBusy(true);
    setError(null);
    const opened: (() => void)[] = [];
    try {
      await runAdd({
        remove: async () => {
          if (removeOthers && !made.current) {
            await Promise.allSettled(
              others.map((d) => zero.removeDevice(d.key))
            );
          }
        },
        attach: async () => {
          made.current ??= {
            ...(await attachThisMac(email)),
            key: makeSecretKey(),
          };
          await keepFirst(made.current, email);
          unmark();
        },
        join: async () => {
          if (at.join.length && !joined.current) {
            unjoined.current = await joinAll(at.join, typed, n);
            joined.current = true;
          }
        },
        targets: async () => {
          const paired = await pairedHere();
          return targets(paired, n.mac, at.linked).map((mac) => ({
            mac,
            name: at.named(mac),
          }));
        },
        link: async (ms) => {
          const { reach, close: letGo } = reacher(await pairedHere(), n.mac);
          opened.push(letGo);
          await linkAll(
            n,
            ms,
            { n: onPage, reach, later: changeLater },
            (shown) => setRows([...shown, ...unjoined.current])
          );
        },
      });
      setDone(true);
      setKey(made.current?.first ? made.current.key : null);
    } catch (e) {
      const mode = again(e);
      return mode ? setAsking(mode) : setError(failedWords(e as Error));
    } finally {
      for (const letGo of opened) {
        letGo();
      }
      setBusy(false);
    }
  }, [at, n, others, removeOthers, who, email, typed]);
  const add = useCallback(() => {
    go();
  }, [go]);
  const retry = useCallback(
    async (row: Row) => {
      const put = (r: Row) =>
        setRows((now) => now?.map((o) => (o.mac === r.mac ? r : o)) ?? now);
      put({ ...row, state: "linking", said: undefined });
      const { reach, close: letGo } = reacher(await pairedHere(), n.mac);
      put(
        await linkOne(n, row, { n: onPage, reach, later: changeLater }).finally(
          letGo
        )
      );
    },
    [n]
  );
  // The rows that failed, kept to link on a later load (as a machine that wasn't connected): then Done.
  const later = useCallback(() => {
    for (const row of rows?.filter(failed) ?? []) {
      changeLater((list) =>
        laterAdded(list, {
          n: n.mac,
          nName: n.name,
          m: row.mac,
          mName: row.name,
        })
      );
    }
    setRows((now) => now?.map(rowLater) ?? now);
  }, [rows, n]);
  const stopAsking = useCallback(() => setAsking(null), []);
  const signedInAgain = useCallback(() => {
    confirmed.current = true;
    go();
  }, [go]);
  const toggle = useCallback(() => setRemoveOthers((on) => !on), []);
  const typeKey = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setTyped(e.target.value),
    []
  );
  const finish = useCallback(() => close(true), [close]);
  const cancel = useCallback(() => close(false), [close]);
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
      <Frame busy={false} close={finish} page={page} wide>
        {page ? null : (
          <DialogTitle className="sr-only">Your Secret Key</DialogTitle>
        )}
        <ShowKey done={finish} email={email} secretKey={key} />
      </Frame>
    );
  }
  return (
    <Frame busy={busy} close={cancel} page={page}>
      <Heading name={n.name} page={page} />
      {about}
      {check ? (
        <div className="bg-well flex items-center justify-between gap-3 rounded-lg px-3 py-2">
          <span className="text-muted text-[13px]">
            Check it matches your terminal
          </span>
          <span className="font-mono text-base tracking-wider">{check}</span>
        </div>
      ) : null}
      {others.length && !rows ? (
        <OthersChoice
          busy={busy}
          n={n.name}
          on={removeOthers}
          others={others}
          toggle={toggle}
        />
      ) : null}
      {at.join.length && !rows ? (
        <KeyField busy={busy} n={n.name} onChange={typeKey} typed={typed} />
      ) : null}
      {rows?.length ? (
        <ul className="flex flex-col">
          {rows.map((row) => (
            <LinkRow key={row.mac} retry={retry} row={row} />
          ))}
        </ul>
      ) : null}
      {done && !rows?.length ? (
        <p className="text-muted text-sm" role="status">
          {n.name} is in your account. This browser has no other machine to link
          it to.
        </p>
      ) : null}
      {error ? (
        <p className="text-red text-sm" role="alert">
          {error}
        </p>
      ) : null}
      <DialogFooter>
        {done ? (
          <DoneButton
            failed={!!rows?.some(failed)}
            finish={finish}
            later={later}
          />
        ) : (
          <>
            <button
              className={button}
              disabled={busy}
              onClick={cancel}
              type="button"
            >
              Cancel
            </button>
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
    </Frame>
  );
}

function Heading({ name, page }: { name: string; page: boolean }) {
  const Title = page ? "h1" : DialogTitle;
  const Description = page ? "p" : DialogDescription;
  return (
    <div className="flex flex-col gap-1.5">
      <Title
        className={`${page ? screenTitle : ""} line-clamp-2 wrap-anywhere`}
      >
        Add “{name}” to your Zero account
      </Title>
      <Description className={page ? hint : undefined}>
        It gets your sign-ins and your other machines' tasks.
      </Description>
    </div>
  );
}

function OthersChoice({
  busy,
  n,
  on,
  others,
  toggle,
}: {
  busy: boolean;
  n: string;
  on: boolean;
  others: Device[];
  toggle: () => void;
}) {
  const names = new Intl.ListFormat("en", { type: "conjunction" }).format(
    others.map((d) => d.name)
  );
  return (
    <label className="flex items-start gap-2 text-sm">
      <input
        checked={on}
        className="accent-knob mt-0.5 size-4 shrink-0"
        disabled={busy}
        onChange={toggle}
        type="checkbox"
      />
      <span>
        Remove the other browsers paired with {n}
        <span className="text-muted block text-[13px]">{names}</span>
      </span>
    </label>
  );
}

function KeyField({
  busy,
  n,
  typed,
  onChange,
}: {
  busy: boolean;
  n: string;
  typed: string;
  onChange: (e: ChangeEvent<HTMLInputElement>) => void;
}) {
  return (
    <label className={fieldLabel}>
      Your Secret Key
      <input
        autoCapitalize="characters"
        autoComplete="off"
        className={`${field} font-mono`}
        disabled={busy}
        onChange={onChange}
        placeholder="Z1-…"
        spellCheck={false}
        value={typed}
      />
      <span className={`${hint} font-normal`}>
        This browser isn't in your other machines yet. Your Secret Key joins it
        to them, then {n} links to each.
      </span>
    </label>
  );
}

// Done once every row is linked or waits for a later visit; a row that failed has Retry, or all go to Link later.
function DoneButton({
  failed: any,
  finish,
  later,
}: {
  failed: boolean;
  finish: () => void;
  later: () => void;
}) {
  return (
    <button
      className={any ? button : primary}
      onClick={any ? later : finish}
      type="button"
    >
      {any ? "Link later" : "Done"}
    </button>
  );
}

// The account's machines this browser isn't in, joined with the typed Secret Key, one after another; N stays the
// machine in use. A key a machine refuses stops Add with why. One not reached: its row says so, and it goes on the
// later list, linked once this browser is in it (the Secret Key is never kept here to join it by itself).
async function joinAll(
  ms: Machine[],
  typed: string,
  n: { mac: string; name: string }
) {
  const missed: Row[] = [];
  const one = async (m: Machine) => {
    try {
      await joinByKey(m, typed);
    } catch (e) {
      if (e instanceof Error && e.message === KEY_REFUSED) {
        throw e;
      }
      const name = m.name ?? m.mac.slice(0, 8);
      missed.push({ mac: m.mac, name, state: "unjoined" });
      changeLater((list) =>
        laterAdded(list, {
          n: n.mac,
          nName: n.name,
          m: m.mac,
          mName: name,
          join: true,
        })
      );
    }
  };
  await inTurn(ms, one);
  await pairing.use(n.mac).catch(() => undefined);
  return missed;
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
  if (row.state === "unjoined") {
    return `${row.name} isn't connected. Join it from your account when it's back.`;
  }
  if (row.state === "later") {
    return `${row.name} links when you next open Zero.`;
  }
  return row.said ?? `${row.name} isn't linked.`;
};

// One line per machine, its height fixed whatever its state, so nothing moves as they change. A failed one has Retry.
function LinkRow({ row, retry }: { row: Row; retry: (row: Row) => void }) {
  const retryRow = useCallback(() => retry(row), [retry, row]);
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
      <span className="min-w-0 flex-1 truncate" title={rowWords(row)}>
        {rowWords(row)}
      </span>
      {failed(row) ? (
        <button className={control} onClick={retryRow} type="button">
          Retry
        </button>
      ) : null}
    </li>
  );
}

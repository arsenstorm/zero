import { Link } from "@tanstack/react-router";
import {
  type ChangeEvent,
  type FormEvent,
  memo,
  type ReactNode,
  useCallback,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
} from "react";
import { encode } from "uqr";
import {
  machines as accountMachines,
  type Machine,
  session,
} from "../lib/account";
import { copyWith } from "../lib/copy";
import {
  type DeviceRow,
  deviceRows,
  notLinked,
  notSeenLately,
} from "../lib/network";
import {
  type Device,
  type DeviceNotice,
  type MacLink,
  type MacPairing,
  outcome,
  type PairLink,
} from "../lib/settings";
import { useShape } from "../lib/shape";
import { provePasskey } from "../lib/terminal";
import { errorText, useZero, zero } from "../lib/zero";

import { useAccountServed } from "./account-card";
import { Confirm } from "./confirm";
import { EmptyState } from "./empty-state";
import { MachineLimits } from "./machine-limits";
import { Frame, InlineName, Section } from "./settings";
import { TailscaleSettings } from "./tailscale-settings";
import { RowMenu } from "./ui/context-menu";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "./ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import {
  button,
  control,
  danger,
  field,
  ghost,
  iconButton,
  primary,
  rowDetail,
  rowName,
  rowText,
  settingRow,
} from "./ui/look";
import { Skeleton } from "./ui/skeleton";

const LIST = new Intl.ListFormat("en", { type: "conjunction" });

// To the clipboard, or the page's words for why not (lib/copy.ts's): a Copy that copied nothing never shows Copied.
const put = (text: string) =>
  new Promise<void>((done, no) => {
    copyWith(navigator.clipboard, text, (message) =>
      no(new Error(message))
    ).then(() => done());
  });

const ZERO_PAIR = /^zero:\/\/pair\?\S+/u;

const noRelayAdd =
  "Zero isn't on a relay: start it with --relay to add a phone or a browser elsewhere.";

// Until the list comes, Skullet draws two rows in its shape.
// What removing a device does, by its kind (this browser's own says more).
const removed: Record<Device["kind"], string> = {
  mac: "Both machines forget each other, and its tasks leave this list. It keeps the sign-ins and the Secret Key it already took, so set a new Secret Key and sign out of Claude and Codex on it.",
  phone: "It can't reach Zero until you add it again.",
  extension:
    "Agents can't use this Chrome any more. To add it again, copy a new link in Add device.",
  browser:
    "This signs out Zero's page in that browser. To come back, pair it again with a new link.",
};
// What each kind is called beside its name, so Zero's page in a Chrome and Zero for Chrome there never read alike.
const kindWords: Record<Device["kind"], string> = {
  mac: "Mac",
  phone: "Phone",
  extension: "Zero for Chrome",
  browser: "Zero's page",
};
const kindIcons = {
  phone: "mobile",
  mac: "monitor",
  extension: "puzzle-piece",
  browser: "globe",
} as const;

const sample: Device[] = ["This browser", "A phone"].map((name, n) => ({
  key: `${n}`,
  name,
  kind: n ? "phone" : "browser",
  level: "work",
  addedAt: 0,
  state: "online",
  you: !n,
}));

// A pairing with another Mac to check: `listed` once `tunnel` has shown it, so its leaving there means it ended.
type Check = MacPairing & { listed?: boolean };

// Settings › Your devices: the phones and browsers you use Zero from (this browser first). Settings › Machines: the
// Macs agents run on (this one, those linked, those in your account not linked here), who may open a terminal on this
// one, and the tailnet. One page each; the Chromes agents use are Browsers'.
export const DevicesSettings = () => <Members machines={false} />;
export const MachinesSettings = () => <Members machines />;

const yours = (d: Device) => d.kind !== "mac" && d.kind !== "extension";

// The machines in your Zero account (where this page has an account server and you're signed in): those not linked to
// this Mac show on Machines too, so it lists every one.
function useAccountMachines(wanted: boolean) {
  const served = useAccountServed();
  const [list, setList] = useState<Machine[]>([]);
  useEffect(() => {
    if (!(wanted && served)) {
      return;
    }
    session()
      .then((s) => (s ? accountMachines() : []))
      .then(setList, () => setList([]));
  }, [wanted, served]);
  return list;
}

// The page's rows: Machines' Macs (this one, those linked, those waiting for a check, the account's others), or your
// phones and browsers.
const rowsFor = (
  machines: boolean,
  devices: Device[],
  pairings: MacPairing[] | undefined,
  through: boolean,
  inAccount: Machine[]
) =>
  machines
    ? withThisOne(
        [
          ...deviceRows(devices, true, pairings, undefined, through),
          ...notLinked(inAccount, devices),
        ].filter((r) => r.kind === "mac"),
        through
      )
    : deviceRows(devices, true, [], undefined, through).filter(
        (r) => r.kind !== "mac" && r.kind !== "extension"
      );

// Machines lists the one Zero runs on even alone (deviceRows names it only beside others).
const withThisOne = (rows: DeviceRow[], through: boolean): DeviceRow[] =>
  rows.some((r) => r.id === "me")
    ? rows
    : [
        {
          id: "me",
          name: "This machine",
          kind: "mac",
          detail: through ? "This page reaches it" : "This page runs on it",
        },
        ...rows,
      ];

// Each page's words.
const machineWords = {
  title: "Machines",
  add: "Add a Mac",
  section: "Machines",
  none: "No machines yet",
  noneDetail: "Add a Mac for agents to run on.",
  firstButton: "#machines button",
  shape: "machines",
};
const deviceWords = {
  title: "Your devices",
  add: "Add a phone or browser",
  section: "Phones and browsers",
  none: "No devices yet",
  noneDetail: "Add a phone or a browser to reach Zero from it.",
  firstButton: "#phones-and-browsers button",
  shape: "devices",
};

// Your phones and browsers not seen for 30 days, folded into one row (Machines lists every Mac).
const oldOf = (devices: Device[] | null | undefined, machines: boolean) =>
  devices && !machines ? notSeenLately(devices).filter(yours) : [];

function Members({ machines }: { machines: boolean }) {
  const words = machines ? machineWords : deviceWords;
  const status = useZero((s) => s.status);
  const devices = useZero((s) => s.devices);
  const pairings = useZero((s) => s.macPairings);
  // A pairing to check, opened from its row (Check…) or as the other Mac takes this one's link while Add is open.
  const [checking, setChecking] = useState<Check | null>(null);
  const through = useZero((s) => s.relayed) ?? false;
  const onRelay = useZero((s) => s.onRelay);
  const [error, setError] = useState<string | null>(null);
  // A device removed that could know this Mac's Secret Key (it joined with it): said, with the way to keep it out.
  // A Mac removed keeps what it took over the link: said the same way, with the sign-outs to do there.
  const [knew, setKnew] = useState<{ name: string; mac: boolean } | null>(null);
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<Device | null>(null);
  // A name or a Mac's SSH host, edited in its row.
  const [renaming, setRenaming] = useState<Editing | null>(null);
  // Those not seen for 30 days: one row, opened to list them, and one Remove all (asked once).
  const [oldOpen, setOldOpen] = useState(false);
  const [removingOld, setRemovingOld] = useState<Device[] | null>(null);
  useEffect(() => {
    if (status !== "ready") {
      return;
    }
    // A read that lands clears the line: a refusal before the link was back isn't said for good.
    outcome(zero.loadDevices(), "list the devices", setError);
    // A Mac's pairing waits on this page's user (it took this one's link, maybe in another tab): read every 3 s, as
    // the Mac's page does.
    const read = () => zero.loadMacPairings().catch(() => undefined);
    read();
    const every = setInterval(read, 3000);
    return () => clearInterval(every);
  }, [status]);
  // Add opens everywhere: with no relay a browser extension still pairs here.
  const old = oldOf(devices, machines);
  const inAccount = useAccountMachines(machines);
  const check = useCallback((p: MacPairing) => {
    setChecking({ ...p, listed: true });
    return setAdding(true);
  }, []);
  const stopRenaming = useCallback(() => setRenaming(null), []);
  const saveName = useCallback((d: Device, name: string, what: Edit) => {
    outcome(
      what === "ssh"
        ? zero.deviceSsh(d.key, name)
        : zero.renameDevice(d.key, name),
      what === "ssh" ? "keep its SSH host" : "rename it",
      setError
    );
  }, []);
  const rename = useCallback(
    (device: Device, what: Edit) => setRenaming({ device, what }),
    []
  );
  const add = useCallback(() => setAdding(true), []);
  const toggleOld = useCallback(() => setOldOpen((open) => !open), []);
  const removeOld = useCallback(() => setRemovingOld(old), [old]);
  const closeAdd = useCallback(() => {
    setAdding(false);
    setChecking(null);
  }, []);
  const stopRemoving = useCallback(() => setRemoving(null), []);
  // Closes at once: it goes from the list (zero.guess); refused, it comes back and the Rail says why. This browser's
  // own removal closes its connection, maybe before the answer: no refusal to say.
  const runRemove = useCallback(() => {
    if (!removing) {
      return;
    }
    zero.removeDevice(removing.key).then(
      (knewKey) =>
        (knewKey || removing.kind === "mac") &&
        setKnew({ name: removing.name, mac: removing.kind === "mac" }),
      (e) =>
        removing.you || zero.fail(`Zero couldn't remove it: ${errorText(e)}`)
    );
    // Its row and its ⋯ go, and focus with them: on to Add device.
    requestAnimationFrame(() =>
      document.querySelector<HTMLElement>(words.firstButton)?.focus()
    );
  }, [removing, words]);
  const stopRemovingOld = useCallback(() => setRemovingOld(null), []);
  // Closes at once, as one row's Remove: each goes from the list; those refused come back, and the Rail says why.
  const runRemoveOld = useCallback(() => {
    if (!removingOld) {
      return;
    }
    Promise.allSettled(removingOld.map((d) => zero.removeDevice(d.key))).then(
      (ends) => {
        const refused = ends.filter((e) => e.status === "rejected");
        if (refused.length) {
          zero.fail(
            `Zero couldn't remove ${refused.length} of ${ends.length}: ${errorText(refused[0].reason)}`
          );
        }
      }
    );
  }, [removingOld]);
  const line = (row: DeviceRow) => (
    <DeviceRowLine
      check={check}
      done={stopRenaming}
      key={row.id}
      remove={setRemoving}
      rename={rename}
      renaming={
        row.device && renaming?.device.key === row.device.key
          ? renaming.what
          : null
      }
      row={row}
      save={saveName}
    />
  );
  // As many rows as the list had the last time (kept in this browser): what loads lands where the bones were.
  // Those not seen lately fold into one row.
  const listed =
    devices && rowsFor(machines, devices, pairings, through, inAccount);
  const bones = Number(
    useShape(words.shape, listed && listed.length + (old.length ? 1 : 0), "2")
  );
  const addButton = (
    <button className={ghost} onClick={add} type="button">
      <Icon className="size-4" name="plus" />
      {words.add}
    </button>
  );
  // Its one section named as the page (Machines): no heading of its own, its Add on the page's heading line.
  const untitled = words.section === words.title;
  return (
    <Frame
      actions={untitled ? addButton : undefined}
      error={error}
      title={words.title}
    >
      {knew ? <KnewKey {...knew} /> : null}
      <Lately />
      <Skeleton
        data={listed ?? (error ? [] : null)}
        label="Loading the devices"
        sample={Array.from(
          { length: bones },
          (_, n) => sample[n % sample.length]
        ).map((device, n) => ({
          id: `${n}`,
          name: device.name,
          kind: device.kind,
          device: { ...device, key: `${n}` },
        }))}
      >
        {(list) => (
          <Section
            accessory={addButton}
            title={words.section}
            untitled={untitled}
          >
            {list.map(line)}
            {!(list.length || old.length) && (
              <EmptyState detail={words.noneDetail} row title={words.none} />
            )}
            {old.length > 0 && (
              <li className={settingRow}>
                <button
                  aria-expanded={oldOpen}
                  className="flex min-w-0 flex-1 items-center gap-3 self-stretch text-left"
                  onClick={toggleOld}
                  type="button"
                >
                  <Icon
                    className={`text-muted size-[18px] shrink-0 transition-transform duration-150 ${oldOpen ? "rotate-90" : ""}`}
                    name="chevron-right"
                  />
                  <span className="flex min-w-0 flex-col gap-0.5">
                    <span className="truncate text-base font-medium md:text-sm">
                      Not seen lately
                    </span>
                    <span className="text-muted truncate text-sm">
                      {old.length === 1 ? "1 device" : `${old.length} devices`},
                      not seen for 30 days
                    </span>
                  </span>
                </button>
                <button className={danger} onClick={removeOld} type="button">
                  Remove all
                </button>
              </li>
            )}
            {oldOpen
              ? old.map((device) =>
                  line({
                    id: `device:${device.key}`,
                    name: device.name,
                    kind: device.kind,
                    device,
                  })
                )
              : null}
          </Section>
        )}
      </Skeleton>
      {machines ? (
        <>
          <MachineLimits />
          <TerminalAccess />
          <TailscaleSettings />
        </>
      ) : null}
      {adding ? (
        <AddDevice
          checking={checking}
          macs={machines && onRelay === true}
          noRelay={onRelay === false}
          onClose={closeAdd}
          setChecking={setChecking}
        />
      ) : null}
      {removing ? (
        <Confirm
          action="Remove"
          detail={
            removing.you
              ? "This page signs out of Zero. To come back, pair this browser again."
              : removed[removing.kind]
          }
          onClose={stopRemoving}
          run={runRemove}
          title={
            removing.you
              ? "Remove this browser?"
              : `Remove ${removing.name} · ${kindWords[removing.kind]}?`
          }
        />
      ) : null}
      {removingOld ? (
        <Confirm
          action="Remove all"
          detail="None of them was seen for 30 days. They can't reach Zero until you add them again."
          onClose={stopRemovingOld}
          run={runRemoveOld}
          title={
            removingOld.length === 1
              ? "Remove 1 device?"
              : `Remove ${removingOld.length} devices?`
          }
        />
      ) : null}
    </Frame>
  );
}

// A row: a device with its ⋯ (and the same items on right-click), or a Mac's pairing waiting for its check. A component
// of its own: Skullet's Skeleton rewrites the elements it's handed, and the row menu needs its row as it is.
function DeviceLine({
  row,
  check,
  renaming,
  rename,
  save,
  done,
  remove,
}: {
  row: DeviceRow;
  check: (pairing: MacPairing) => void;
  renaming: Edit | null;
  rename: (d: Device, what: Edit) => void;
  save: (d: Device, name: string, what: Edit) => void;
  done: () => void;
  remove: (d: Device) => void;
}) {
  const { device, pairing } = row;
  const saveIt = useCallback(
    (name: string) => device && renaming && save(device, name, renaming),
    [save, device, renaming]
  );
  const checkIt = useCallback(
    () => pairing && check(pairing),
    [check, pairing]
  );
  const items = device && !pairing && (
    <DeviceItems d={device} remove={remove} rename={rename} />
  );
  const line = (
    <li className={settingRow}>
      <Icon
        className="text-muted size-[18px] shrink-0"
        name={kindIcons[row.kind]}
      />
      <div className={rowText}>
        {renaming === "name" && device ? (
          <InlineName
            done={done}
            label={device.you ? "This browser's name" : `${row.name}'s name`}
            save={saveIt}
            value={row.name}
          />
        ) : (
          <span className={`${rowName} truncate`} title={row.name}>
            {row.name}
          </span>
        )}
        {renaming === "ssh" && device ? (
          <InlineName
            clears
            done={done}
            label={`${row.name}'s SSH host`}
            max={255}
            placeholder="user@host, as that machine says"
            save={saveIt}
            value={device.ssh ?? ""}
          />
        ) : (
          <span className="text-muted truncate text-sm">
            {row.detail ?? (row.device ? detail(row.device) : "")}
          </span>
        )}
      </div>
      {pairing ? (
        <button className={control} onClick={checkIt} type="button">
          Check
        </button>
      ) : (
        items && <DeviceMenu items={items} name={row.name} />
      )}
    </li>
  );
  return items ? <RowMenu items={items}>{line}</RowMenu> : line;
}
const DeviceRowLine = memo(DeviceLine);

function DeviceMenu({ name, items }: { name: string; items: ReactNode }) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label={`More for ${name}`}
        className={iconButton}
      >
        <Icon className="size-4" name="dots" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">{items}</DropdownMenuContent>
    </DropdownMenu>
  );
}

function DeviceItems({
  d,
  rename,
  remove,
}: {
  d: Device;
  rename: (d: Device, what: Edit) => void;
  remove: (d: Device) => void;
}) {
  const renameIt = useCallback(() => rename(d, "name"), [rename, d]);
  // A Mac's SSH host: set here, it wins over the one that Mac says (its tasks' Open in and terminal over SSH).
  const sshIt = useCallback(() => rename(d, "ssh"), [rename, d]);
  const removeIt = useCallback(() => remove(d), [remove, d]);
  return (
    <>
      {d.kind === "mac" ? (
        <DropdownMenuItem onClick={sshIt}>
          <Icon name="terminal" />
          SSH host…
        </DropdownMenuItem>
      ) : (
        <DropdownMenuItem onClick={renameIt}>
          <Icon name="pen" />
          Rename
        </DropdownMenuItem>
      )}
      <DropdownMenuItem onClick={removeIt}>
        <Icon name="trash" />
        Remove
      </DropdownMenuItem>
    </>
  );
}

type Edit = "name" | "ssh";
interface Editing {
  device: Device;
  what: Edit;
}

// What a row says under its name: this browser, or whether it's connected now (and when it last was); a Mac's SSH
// host when one is set here.
function detail(d: Device) {
  const said = connection(d);
  return d.ssh ? `${said} · SSH ${d.ssh}` : said;
}

function connection(d: Device) {
  if (d.you) {
    return "This browser";
  }
  const kind = d.kind === "browser" ? `${kindWords.browser} · ` : "";
  if (d.state === "online") {
    return `${kind}${d.via === "relay" ? "Connected through the relay" : "Connected"}`;
  }
  // zerod names every browser "Browser": when it was added tells them apart.
  return d.lastSeen
    ? `${kind}Not connected · seen ${ago(d.lastSeen)}`
    : `${kind}Not connected · added ${ago(d.addedAt)}`;
}

function ago(seconds: number) {
  const minutes = Math.max(0, Math.round((Date.now() / 1000 - seconds) / 60));
  if (minutes < 1) {
    return "just now";
  }
  if (minutes < 60) {
    return `${minutes} min ago`;
  }
  if (minutes < 1440) {
    return `${Math.round(minutes / 60)} h ago`;
  }
  const days = Math.round(minutes / 1440);
  return days === 1 ? "yesterday" : `${days} days ago`;
}

// Add device: a link for one more browser, once, for 5 minutes: its QR code for a phone's camera, the link to
// copy, and the code it asks for. Made again in place once it ends.
// With `macs` (zerod's page on its own machine), Add a Mac too, as the Mac's Add device: a link for the other Mac
// to paste, or the other Mac's link pasted here; then both pages show one code, and the user compares them.
function AddDevice({
  onClose,
  noRelay,
  macs,
  checking,
  setChecking,
}: {
  onClose: () => void;
  noRelay: boolean;
  macs: boolean;
  checking: Check | null;
  setChecking: (pairing: Check | null) => void;
}) {
  // The other Mac took this one's link (its pairing, in `tunnel`): its code to check.
  const pairings = useZero((s) => s.macPairings);
  // Checked as one comes; none opened over the check under way.
  const came = useEffectEvent(() => {
    const first = pairings?.[0];
    if (macs && !checking && first) {
      setChecking({ ...first, listed: true });
    }
  });
  const count = pairings?.length ?? 0;
  useEffect(() => {
    if (count) {
      came();
    }
  }, [count]);
  const again = useCallback(() => setChecking(null), [setChecking]);
  if (checking) {
    return <CheckCode again={again} onClose={onClose} pairing={checking} />;
  }
  return (
    <Offer macs={macs} noRelay={noRelay} onClose={onClose} took={setChecking} />
  );
}

// Not on a relay (or the link refused), zerod's reason stands where the link would be, and a browser extension
// can still be added below.
function Offer({
  onClose,
  noRelay,
  macs,
  took,
}: {
  onClose: () => void;
  noRelay: boolean;
  macs: boolean;
  took: (pairing: Check) => void;
}) {
  const [pair, setPair] = useState<PairLink | null>(null);
  const [left, setLeft] = useState(0);
  const [copied, setCopied] = useState(false);
  const [why, setWhy] = useState<string | null>(() =>
    noRelay ? noRelayAdd : null
  );
  const make = useCallback(
    () =>
      zero.pairBrowser().then(
        (p) => {
          setPair(p);
          return setCopied(false);
        },
        (e: Error) => setWhy(e.message)
      ),
    []
  );
  // One link as the dialog opens, though React runs an effect twice in development.
  const asked = useRef<boolean>(false);
  useEffect(() => {
    if (!(asked.current || why)) {
      asked.current = true;
      make();
    }
  });
  useEffect(() => {
    if (!pair) {
      return;
    }
    const tick = () =>
      setLeft(Math.max(0, Math.round(pair.until - Date.now() / 1000)));
    tick();
    const every = setInterval(tick, 1000);
    return () => clearInterval(every);
  }, [pair]);
  const ended = !!pair && left === 0;
  const openChange = useCallback(
    (open: boolean) => !open && onClose(),
    [onClose]
  );
  const copyLink = useCallback(
    () =>
      pair &&
      // On Zero's hosted relay, the console's own link (zerod's `console`), which opens it joined; else the pair link.
      put(pair.console ?? pair.link).then(
        () => setCopied(true),
        (e: Error) => zero.fail(e.message)
      ),
    [pair]
  );
  const endsIn = ended
    ? "This link ended."
    : `Ends in ${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}`;
  return (
    <Dialog onOpenChange={openChange} open>
      {/* The header and Done stay; the body between them scrolls on a short screen. */}
      <DialogContent className="max-h-[calc(100dvh-32px-env(safe-area-inset-top)-env(safe-area-inset-bottom))] w-[min(440px,calc(100vw-2rem))] gap-0 overflow-hidden p-0">
        <div className="flex flex-col gap-1.5 p-5 pb-4">
          <DialogTitle>Add a device</DialogTitle>
          <DialogDescription>
            Another browser: it can do everything this page does.
          </DialogDescription>
        </div>
        <div className="min-h-0 overflow-y-auto overscroll-contain px-5">
          <div className="flex flex-col gap-4">
            {why ? (
              <p className="text-muted text-[13px] text-pretty" role="alert">
                {why}
              </p>
            ) : (
              <>
                <div className="flex h-[156px] items-start gap-4">
                  <div className="flex size-[136px] shrink-0 items-center justify-center rounded-[10px] bg-white p-2">
                    {pair && !ended && <QrCode text={pair.link} />}
                  </div>
                  <div className="flex min-w-0 flex-col gap-2 text-[13px] text-pretty">
                    <span>On a phone: scan this code with its camera.</span>
                    <span>In another browser: open this link.</span>
                    <button
                      className={`${ghost} -ml-2.5 self-start`}
                      disabled={!pair || ended}
                      onClick={copyLink}
                      type="button"
                    >
                      <Icon
                        className="size-4"
                        name={copied ? "check" : "copy"}
                      />
                      {copied ? "Copied" : "Copy link"}
                    </button>
                  </div>
                </div>
                <div className="flex h-8 items-center justify-between gap-2">
                  <span
                    className="text-muted text-[13px] tabular-nums"
                    role="timer"
                  >
                    {pair ? endsIn : ""}
                  </span>
                  {ended ? (
                    <button className={button} onClick={make} type="button">
                      New link
                    </button>
                  ) : null}
                </div>
              </>
            )}
            {macs ? <AddMac took={took} /> : null}
          </div>
        </div>
        <div className="flex justify-end p-5 pt-4">
          <DialogClose className={button}>Done</DialogClose>
        </div>
      </DialogContent>
    </Dialog>
  );
}

// Add a Mac: this Mac's link for the other one to paste (made as it's copied), or its link pasted here. A Mac linked
// does on this one what this page does (zerod's one level).
function AddMac({ took }: { took: (pairing: Check) => void }) {
  const [link, setLink] = useState<MacLink | null>(null);
  const [copied, setCopied] = useState(false);
  const [pasted, setPasted] = useState("");
  const [taking, setTaking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [making, setMaking] = useState(false);
  // One link until it ends: a new one withdraws the link before it (only the last pairs).
  const live = link && link.until * 1000 > Date.now() + 5000 ? link : null;
  const copy = useCallback(async () => {
    setError(null);
    setMaking(!live);
    try {
      const made = live ?? (await zero.macLink());
      setLink(made);
      await put(made.link);
      setCopied(true);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setMaking(false);
    }
  }, [live]);
  const takes = ZERO_PAIR.test(pasted.trim());
  const take = useCallback(
    async (e: FormEvent) => {
      e.preventDefault();
      if (!takes) {
        return;
      }
      setTaking(true);
      setError(null);
      try {
        const got = await zero.takeMacLink(pasted.trim());
        took({
          id: got.pairing,
          check: got.check,
          name: got.name,
          shares: got.shares,
        });
      } catch (err) {
        setError((err as Error).message);
      } finally {
        setTaking(false);
      }
    },
    [takes, pasted, took]
  );
  const paste = useCallback((e: ChangeEvent<HTMLInputElement>) => {
    setPasted(e.target.value);
    setError(null);
  }, []);
  return (
    <section
      aria-label="Add a machine"
      className="border-line flex flex-col gap-3 border-t pt-4"
    >
      <h3 className="text-sm font-semibold">Add a machine</h3>
      <div className="flex items-center gap-3 text-[13px] text-pretty">
        <span className="min-w-0 flex-1">
          On the other machine: open its page's Settings › Devices › Add device,
          then paste this link.
        </span>
        <button
          className={`${ghost} shrink-0`}
          disabled={making}
          onClick={copy}
          type="button"
        >
          <Icon className="size-4" name={copied ? "check" : "copy"} />
          {copied ? "Copied" : "Copy link"}
        </button>
      </div>
      <form className="flex flex-col gap-2" onSubmit={take}>
        <label className="text-[13px]" htmlFor="mac-link">
          Have a link from another machine?
        </label>
        <div className="flex gap-2">
          <input
            aria-label="Another machine's link"
            autoComplete="off"
            className={field}
            id="mac-link"
            onChange={paste}
            placeholder="Paste its link"
            spellCheck={false}
            value={pasted}
          />
          <button
            className={pasted.trim() ? primary : button}
            disabled={!takes || taking}
            type="submit"
          >
            Next
          </button>
        </div>
        <p
          className="text-red min-h-5 text-[13px]"
          role={error ? "alert" : undefined}
        >
          {error}
        </p>
      </form>
    </section>
  );
}

// Both pages show one code; the user compares them and chooses Add on both. Add answers once both said (linked), or
// refused; Cancel says no, its error not shown (the pairing ends, as asked). Gone from `tunnel` once listed: said.
function CheckCode({
  pairing,
  onClose,
  again,
}: {
  pairing: Check;
  onClose: () => void;
  again: () => void;
}) {
  const pairings = useZero((s) => s.macPairings);
  const [adding, setAdding] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [listed, setListed] = useState(!!pairing.listed);
  const there = pairings?.some((p) => p.id === pairing.id) ?? false;
  useEffect(() => {
    if (there) {
      setListed(true);
    }
  }, [there]);
  const gone = !adding && listed && !there;
  const add = useCallback(async () => {
    setAdding(true);
    setError(null);
    try {
      await zero.confirmMac(pairing.id, true);
      onClose();
    } catch (e) {
      setError((e as Error).message);
      setAdding(false);
    }
  }, [pairing.id, onClose]);
  const cancel = useCallback(() => {
    if (!gone) {
      zero.confirmMac(pairing.id, false).catch(() => undefined);
    }
    onClose();
  }, [gone, pairing.id, onClose]);
  const openChange = useCallback(
    (open: boolean) => !open && cancel(),
    [cancel]
  );
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent className="w-[min(440px,calc(100vw-2rem))]">
        <div className="flex flex-col gap-1.5">
          <DialogTitle>Check the code</DialogTitle>
          <DialogDescription>
            Check that {pairing.name || "the other machine"} shows the same
            code, then choose Add on both machines.
          </DialogDescription>
        </div>
        <figure
          aria-label="The code"
          className="py-3 text-center font-mono text-[28px] font-medium tracking-wide tabular-nums"
        >
          {`${pairing.check.slice(0, 3)} ${pairing.check.slice(3)}`}
        </figure>
        {pairing.shares?.length ? (
          // Linked, the other machine gets this one's keys and logins (zerod copies them): said before Add.
          <p className="text-muted text-[13px] text-pretty">
            {pairing.name || "The other machine"} gets your{" "}
            {LIST.format(pairing.shares)}. Removing a key on any machine removes
            it everywhere.
          </p>
        ) : null}
        <div className="flex items-center justify-between gap-2">
          <span
            className="text-muted min-w-0 text-[13px] text-pretty"
            role={error || gone ? "alert" : "status"}
          >
            <AddingSaid adding={adding} error={error} gone={gone} />
          </span>
          <div className="flex shrink-0 gap-2">
            {gone ? (
              <button className={button} onClick={again} type="button">
                Start again
              </button>
            ) : (
              <>
                {/* On while it waits for the other machine too: Cancel says no there, and is the way out. */}
                <button className={button} onClick={cancel} type="button">
                  Cancel
                </button>
                <button
                  className={primary}
                  disabled={adding}
                  onClick={add}
                  type="button"
                >
                  Add
                </button>
              </>
            )}
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}

// A QR code as one SVG path (no style attributes, so the console's CSP takes it): a square for each dark module.
// Where linking stands: the other machine gone, a refusal, or still waiting for it.
function AddingSaid({
  gone,
  error,
  adding,
}: {
  gone: boolean;
  error: string | null;
  adding: boolean;
}) {
  if (gone) {
    return "The other machine cancelled or ran out of time. Start again on both machines.";
  }
  if (error) {
    return <span className="text-red">{error}</span>;
  }
  return adding ? "Waiting for the other machine…" : "";
}

function QrCode({ text }: { text: string }) {
  const { size, data } = encode(text, { border: 0, ecc: "M" });
  let path = "";
  for (const [y, row] of data.entries()) {
    for (const [x, dark] of row.entries()) {
      if (dark) {
        path += `M${x} ${y}h1v1h-1z`;
      }
    }
  }
  return (
    <svg
      aria-label="QR code of the link"
      className="size-full text-black"
      role="img"
      shapeRendering="crispEdges"
      viewBox={`0 0 ${size} ${size}`}
    >
      <path d={path} fill="currentColor" />
    </svg>
  );
}

// The devices paired or removed in the last minute (zerod tells every device), a line each, the newest first.
function Lately() {
  const notices = useZero((s) => s.deviceNotices) ?? [];
  const [now, setNow] = useState(() => Date.now() / 1000);
  const shown = notices.filter((n) => now - n.at < 60).reverse();
  useEffect(() => {
    if (!shown.length) {
      return;
    }
    const tick = setTimeout(() => setNow(Date.now() / 1000), 1000);
    return () => clearTimeout(tick);
  });
  if (!shown.length) {
    return null;
  }
  return (
    <div className="text-muted flex flex-col gap-1 text-sm" role="status">
      {shown.map((n) => (
        <p key={`${n.at}-${n.change}-${n.name}`}>{said(n)}</p>
      ))}
    </div>
  );
}

const said = (n: DeviceNotice) =>
  `${n.name} (${kindWords[n.kind]}) was ${n.change === "added" ? "added" : "removed"}`;

// After removing a device that joined with the Secret Key: it can join again with it, so a new key keeps it out. A Mac
// took the sign-ins and the Secret Key over the link, and keeps them.
function KnewKey({ name, mac }: { name: string; mac: boolean }) {
  return (
    <p
      className="bg-well flex flex-wrap items-center gap-x-3 gap-y-2 rounded-lg px-3 py-2 text-[13px] text-pretty"
      role="status"
    >
      <span className="min-w-0 flex-1">
        {mac
          ? `${name} keeps the sign-ins and the Secret Key it took. Set a new Secret Key, and sign out of Claude and Codex on ${name}.`
          : `${name} could know your Secret Key, so it can join again with it. Set a new Secret Key to keep it out.`}
      </span>
      <Link className={control} to="/settings/account">
        New Secret Key
      </Link>
    </p>
  );
}

// A device's row for Terminal, allowed or waiting: its words may take two lines.
const allowRow = "flex min-h-[52px] items-center gap-4 py-3";

// Terminal (lib/terminal.ts): a shell on this Mac from a browser elsewhere, allowed per device with its passkey. Opened
// and allowed on its own page; taken back here, no passkey needed.
function TerminalAccess() {
  const devices = useZero((s) => s.devices);
  const waiting = useZero((s) => s.terminalsWaiting) ?? [];
  const through = useZero((s) => s.relayed) ?? false;
  const mine = devices?.find((d) => d.you);
  const allowed = devices?.filter((d) => d.terminal).map((d) => d.name) ?? [];
  const [error, setError] = useState<string | null>(null);
  const forbid = useCallback(() => {
    outcome(
      zero.call("terminalForbid").then(() => zero.loadDevices()),
      "take Terminal access back",
      setError
    );
  }, []);
  // A second party's approval: the page on the Mac as it is; a device elsewhere with its own passkey, each time.
  const approve = useCallback(
    (key: string) => {
      const approving = async () => {
        if (!through) {
          return zero.call("terminalApprove", { key });
        }
        const { challenge } = (await zero.call("terminalChallenge")) as {
          challenge: string;
        };
        const assertion = await provePasskey(challenge);
        return zero.call("terminalApprove", { key, assertion });
      };
      outcome(
        approving().then(() => zero.loadDevices()),
        "approve it",
        setError
      );
    },
    [through]
  );
  const who = allowed.length
    ? `${LIST.format(allowed)} may open a terminal on this Mac, each with its own passkey.`
    : "No device may open a terminal on this Mac.";
  return (
    <Section title="Terminal on this Mac">
      <li className={allowRow}>
        <span className={rowText}>
          <span className="text-base font-medium md:text-sm">{who}</span>
          <span className={rowDetail}>
            {error ??
              (through
                ? "A shell on this Mac, as you. Agents can't open one, and nothing typed in it is kept."
                : "A terminal opens from your other devices, through the relay.")}
          </span>
        </span>
        {mine?.terminal ? (
          <button className={ghost} onClick={forbid} type="button">
            Take back
          </button>
        ) : null}
        {through ? (
          <Link className={button} to="/terminal">
            {mine?.terminal ? "Open" : "Allow…"}
          </Link>
        ) : null}
      </li>
      {waiting.map((w) => (
        <WaitingAllow
          approve={approve}
          can={!through || !!mine?.terminal}
          key={w.key}
          waiting={w}
        />
      ))}
    </Section>
  );
}

// An Allow waiting for a second party: approved on the Mac's page, or from a device that has Terminal.
function WaitingAllow({
  waiting,
  can,
  approve,
}: {
  waiting: { key: string; name: string };
  can: boolean;
  approve: (key: string) => void;
}) {
  const click = useCallback(() => approve(waiting.key), [approve, waiting.key]);
  return (
    <li className={allowRow}>
      <span className={rowText}>
        <span className="text-base font-medium md:text-sm">
          {waiting.name} asks to open terminals on this Mac
        </span>
        <span className={rowDetail}>
          {can
            ? "Approve it only if you asked from that device just now. Here it takes no passkey: script in this page, or an agent with desktop tools, could approve too."
            : "Approve it on the Mac, or from a device that has Terminal."}
        </span>
      </span>
      {can ? (
        <button className={button} onClick={click} type="button">
          Approve
        </button>
      ) : null}
    </li>
  );
}

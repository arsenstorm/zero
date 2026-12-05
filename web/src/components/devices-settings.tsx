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
import { copyWith } from "../lib/copy";
import { type DeviceRow, deviceRows, notSeenLately } from "../lib/network";
import { fenced } from "../lib/parity";
import {
  type Device,
  type DeviceNotice,
  type MacLevel,
  type MacLink,
  type MacPairing,
  outcome,
  type PairLink,
} from "../lib/settings";
import { useShape } from "../lib/shape";
import { errorText, useZero, zero } from "../lib/zero";

import { Confirm } from "./confirm";
import { MachinePage } from "./paste-link";
import { Frame, InlineName, Section } from "./settings";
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
import { button, control, field, ghost, more, primary, radio } from "./ui/look";
import { Skeleton } from "./ui/skeleton";

// To the clipboard, or the page's words for why not (lib/copy.ts's): a Copy that copied nothing never shows Copied.
const put = (text: string) =>
  new Promise<void>((done, no) => {
    copyWith(navigator.clipboard, text, (message) =>
      no(new Error(message))
    ).then(() => done());
  });

const ZERO_PAIR = /^zero:\/\/pair\?\S+/u;

// Over a relay, a browser adds no device and removes only itself (devices.rs): that's for zerod's own machine.
const relayedAdd =
  "Through the relay, this page adds no device. Add one in Zero's page on the machine itself.";
const relayedRemove =
  "Remove other devices in Zero on the machine itself: through the relay, only this browser";
const relayedRename =
  "Rename other devices in Zero on the machine itself: through the relay, only this browser";
const noRelayAdd =
  "Zero isn't on a relay: start it with --relay to add a phone or a browser elsewhere.";

// Until the list comes, Skullet draws two rows in its shape.
// What removing a device does, by its kind (this browser's own says more).
const removed: Record<Device["kind"], string> = {
  mac: "Both machines forget each other, and its tasks leave this list. To link them again, use a new link.",
  phone: "It can't reach Zero until you add it again.",
  extension:
    "Agents can't use this Chrome any more. To add it again, copy a new link in Add device.",
  browser: "It can't reach Zero any more. To add it again, use a new link.",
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

// Settings › Devices: one list of what's linked to zerod: This Mac and the other Macs (on its own page), then the
// browsers and phones paired with it (this browser first); one Add.
export function DevicesSettings() {
  const status = useZero((s) => s.status);
  const devices = useZero((s) => s.devices);
  const pairings = useZero((s) => s.macPairings);
  // A pairing to check, opened from its row (Check…) or as the other Mac takes this one's link while Add is open.
  const [checking, setChecking] = useState<Check | null>(null);
  const through = useZero((s) => s.relayed) ?? false;
  const relayed = fenced(through);
  const onRelay = useZero((s) => s.onRelay);
  const [error, setError] = useState<string | null>(null);
  // A device removed that could know this Mac's Secret Key (it joined with it): said, with the way to keep it out.
  const [knew, setKnew] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<Device | null>(null);
  const [renaming, setRenaming] = useState<Device | null>(null);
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
    // the Mac's page does. Only zerod's page on its own machine links Macs.
    if (relayed) {
      return;
    }
    const read = () => zero.loadMacPairings().catch(() => undefined);
    read();
    const every = setInterval(read, 3000);
    return () => clearInterval(every);
  }, [status, relayed]);
  // Add opens everywhere: with no relay a browser extension still pairs here, and through the relay it says where a
  // device is added.
  const old = devices ? notSeenLately(devices) : [];
  const check = useCallback((p: MacPairing) => {
    setChecking({ ...p, listed: true });
    return setAdding(true);
  }, []);
  const stopRenaming = useCallback(() => setRenaming(null), []);
  const saveName = useCallback((d: Device, name: string) => {
    outcome(zero.renameDevice(d.key, name), "rename it", setError);
  }, []);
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
      (knewKey) => knewKey && setKnew(removing.name),
      (e) =>
        removing.you || zero.fail(`Zero couldn't remove it: ${errorText(e)}`)
    );
    // Its row and its ⋯ go, and focus with them: on to Add device.
    requestAnimationFrame(() =>
      document.querySelector<HTMLElement>("#in-this-network button")?.focus()
    );
  }, [removing]);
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
      relayed={relayed}
      remove={setRemoving}
      rename={setRenaming}
      renaming={renaming?.key === row.device?.key && !!row.device}
      row={row}
      save={saveName}
    />
  );
  // As many rows as the list had the last time (kept in this browser): what loads lands where the bones were.
  // Those not seen lately fold into one row.
  const bones = Number(
    useShape(
      "devices",
      devices &&
        deviceRows(
          devices,
          !relayed,
          relayed ? [] : pairings,
          undefined,
          through
        ).length + (old.length ? 1 : 0),
      "2"
    )
  );
  const listed =
    devices &&
    deviceRows(devices, !relayed, relayed ? [] : pairings, undefined, through);
  return (
    <Frame error={error} title="Devices">
      {knew ? <KnewKey name={knew} /> : null}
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
            accessory={
              <button className={ghost} onClick={add} type="button">
                <Icon className="size-4" name="plus" />
                Add device
              </button>
            }
            title="In this network"
          >
            {list.map(line)}
            {!(list.length || old.length) && (
              <li className="text-muted flex h-[60px] items-center px-4 text-sm md:h-[52px]">
                None yet
              </li>
            )}
            {old.length > 0 && (
              <li className="flex h-[60px] items-center gap-3 pr-2 pl-4 md:h-[52px]">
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
                    <span className="truncate text-[15px] font-medium md:text-sm">
                      Not seen lately
                    </span>
                    <span className="text-muted truncate text-[13px] md:text-xs">
                      {old.length === 1 ? "1 device" : `${old.length} devices`},
                      not seen for 30 days
                    </span>
                  </span>
                </button>
                <button
                  className={ghost}
                  disabled={relayed}
                  onClick={removeOld}
                  title={relayed ? relayedRemove : undefined}
                  type="button"
                >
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
      {adding ? (
        <AddDevice
          checking={checking}
          here={!relayed}
          macs={!relayed && onRelay === true}
          noRelay={onRelay === false}
          onClose={closeAdd}
          relayed={relayed}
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
            removing.you ? "Remove this browser?" : `Remove ${removing.name}?`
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
  relayed,
  check,
  renaming,
  rename,
  save,
  done,
  remove,
}: {
  row: DeviceRow;
  relayed: boolean;
  check: (pairing: MacPairing) => void;
  renaming: boolean;
  rename: (d: Device) => void;
  save: (d: Device, name: string) => void;
  done: () => void;
  remove: (d: Device) => void;
}) {
  const { device, pairing } = row;
  const saveIt = useCallback(
    (name: string) => device && save(device, name),
    [save, device]
  );
  const checkIt = useCallback(
    () => pairing && check(pairing),
    [check, pairing]
  );
  const items = device && !pairing && (
    <DeviceItems d={device} relayed={relayed} remove={remove} rename={rename} />
  );
  const line = (
    <li className="flex h-[60px] items-center gap-3 pr-2 pl-4 md:h-[52px]">
      <Icon
        className="text-muted size-[18px] shrink-0"
        name={kindIcons[row.kind]}
      />
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        {renaming && device ? (
          <InlineName
            done={done}
            label={device.you ? "This browser's name" : `${row.name}'s name`}
            save={saveIt}
            value={row.name}
          />
        ) : (
          <span
            className="truncate text-[15px] font-medium md:text-sm"
            title={row.name}
          >
            {row.name}
          </span>
        )}
        <span className="text-muted truncate text-[13px] md:text-xs">
          {row.detail ?? (row.device ? detail(row.device) : "")}
        </span>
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
      <DropdownMenuTrigger aria-label={`More for ${name}`} className={more}>
        <Icon className="size-4" name="dots" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">{items}</DropdownMenuContent>
    </DropdownMenu>
  );
}

function DeviceItems({
  d,
  relayed,
  rename,
  remove,
}: {
  d: Device;
  relayed: boolean;
  rename: (d: Device) => void;
  remove: (d: Device) => void;
}) {
  const renameIt = useCallback(() => rename(d), [rename, d]);
  const removeIt = useCallback(() => remove(d), [remove, d]);
  return (
    <>
      {d.kind !== "mac" && (
        <DropdownMenuItem
          disabled={relayed && !d.you}
          onClick={renameIt}
          title={relayed && !d.you ? relayedRename : undefined}
        >
          <Icon name="pen" />
          Rename
        </DropdownMenuItem>
      )}
      <DropdownMenuItem
        disabled={relayed && !d.you}
        onClick={removeIt}
        title={relayed && !d.you ? relayedRemove : undefined}
      >
        <Icon name="trash" />
        Remove
      </DropdownMenuItem>
    </>
  );
}

// What a row says under its name: this browser, or whether it's connected now (and when it last was).
function detail(d: Device) {
  if (d.you) {
    return "This browser";
  }
  if (d.state === "online") {
    return d.via === "relay" ? "Connected through the relay" : "Connected";
  }
  // zerod names every browser "Browser": when it was added tells them apart.
  return d.lastSeen
    ? `Not connected · seen ${ago(d.lastSeen)}`
    : `Not connected · added ${ago(d.addedAt)}`;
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

// Add device: a link for one more browser, at Work, once, for 5 minutes: its QR code for a phone's camera, the link to
// copy, and the code it asks for. Made again in place once it ends.
// With `macs` (zerod's page on its own machine), Add a Mac too, as the Mac's Add device: a link for the other Mac
// to paste, or the other Mac's link pasted here; then both pages show one code, and the user compares them.
function AddDevice({
  onClose,
  noRelay,
  macs,
  here,
  relayed,
  checking,
  setChecking,
}: {
  onClose: () => void;
  noRelay: boolean;
  macs: boolean;
  here: boolean;
  relayed: boolean;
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
    <Offer
      here={here}
      macs={macs}
      noRelay={noRelay}
      onClose={onClose}
      relayed={relayed}
      took={setChecking}
    />
  );
}

// Not on a relay (or the link refused), zerod's reason stands where the link would be, and a browser extension
// can still be added below. Through the relay zerod makes no link (devices.rs): said, with where one is made.
function Offer({
  onClose,
  noRelay,
  macs,
  here,
  relayed,
  took,
}: {
  onClose: () => void;
  noRelay: boolean;
  macs: boolean;
  here: boolean;
  relayed: boolean;
  took: (pairing: Check) => void;
}) {
  const [pair, setPair] = useState<PairLink | null>(null);
  const [left, setLeft] = useState(0);
  const [copied, setCopied] = useState(false);
  const [why, setWhy] = useState<string | null>(() => {
    if (relayed) {
      return relayedAdd;
    }
    return noRelay ? noRelayAdd : null;
  });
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
      <DialogContent className="max-h-[calc(100dvh-32px)] w-[min(440px,calc(100vw-2rem))] gap-0 overflow-hidden p-0">
        <div className="flex flex-col gap-1.5 p-5 pb-4">
          <DialogTitle>Add a device</DialogTitle>
          <DialogDescription>
            Another browser, at Work: it can read and run tasks and approve
            commands that run as you on this machine, not add or remove devices.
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
            {here ? <AddExtension /> : <ExtensionElsewhere />}
          </div>
        </div>
        <div className="flex justify-end p-5 pt-4">
          <DialogClose className={button}>Done</DialogClose>
        </div>
      </DialogContent>
    </Dialog>
  );
}

// Chrome's Zero extension: a link copied here, pasted into the extension's Pair page. It links on this machine
// alone, at Work, and makes only a browser's own ops.
function AddExtension() {
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const copy = useCallback(async () => {
    setError(null);
    try {
      await put((await zero.extensionLink()).link);
      setCopied(true);
    } catch (e) {
      setError((e as Error).message);
    }
  }, []);
  return (
    <section
      aria-label="Add a browser extension"
      className="border-line flex flex-col gap-2 border-t pt-4"
    >
      <h3 className="text-sm font-semibold">Add a browser extension</h3>
      <span className="text-muted text-[13px] text-pretty">
        Copy this link, then paste it in the Zero extension's Pair page in
        Chrome. Without a relay, it pairs Chrome on this machine only.
      </span>
      <button
        className={`${ghost} -ml-2.5 self-start`}
        onClick={copy}
        type="button"
      >
        <Icon className="size-4" name={copied ? "check" : "copy"} />
        {copied ? "Copied" : "Copy link"}
      </button>
      {error ? (
        <span className="text-red text-[13px]" role="alert">
          {error}
        </span>
      ) : null}
    </section>
  );
}

// Through the relay (the console): zerod makes an extension's link only for its own page, so no button here. Where
// the link is made, in one line; the address is words, as it opens only on that machine.
function ExtensionElsewhere() {
  return (
    <section
      aria-label="Add a browser extension"
      className="border-line flex flex-col gap-2 border-t pt-4"
    >
      <h3 className="text-sm font-semibold">Add a browser extension</h3>
      <span className="text-muted text-[13px] text-pretty">
        Its link is made on the machine that runs Zero. There, open{" "}
        <MachinePage className="text-[12px]" />, then Settings › Devices › Add
        device, and copy the link under Add a browser extension. Paste it in the
        Zero extension's Pair page in Chrome.
      </span>
    </section>
  );
}

const levels: { id: MacLevel; name: string; detail: string }[] = [
  {
    id: "work",
    name: "Work",
    detail:
      "Read and run tasks on this machine, and approve commands that run as you, outside a task's limits.",
  },
  {
    id: "watch",
    name: "Watch",
    detail: "Read only: it can't start or answer anything.",
  },
];

// Add a Mac: what the other Mac may do on this one (Work or Watch, never Owner), this Mac's link for it to paste (made
// as it's copied, at that level), or its link pasted here (taken at that level).
function AddMac({ took }: { took: (pairing: Check) => void }) {
  const [level, setLevel] = useState<MacLevel>("work");
  const [link, setLink] = useState<(MacLink & { level: MacLevel }) | null>(
    null
  );
  const [copied, setCopied] = useState(false);
  const [pasted, setPasted] = useState("");
  const [taking, setTaking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [making, setMaking] = useState(false);
  // One link until it ends or the level changes: a new one withdraws the link before it (only the last pairs).
  const live =
    link && link.level === level && link.until * 1000 > Date.now() + 5000
      ? link
      : null;
  const copy = useCallback(async () => {
    setError(null);
    setMaking(!live);
    try {
      const made = live ?? { ...(await zero.macLink(level)), level };
      setLink(made);
      await put(made.link);
      setCopied(true);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setMaking(false);
    }
  }, [live, level]);
  // A link already made is withdrawn at once for one at the new level: never a link that grants more than shown.
  const pick = useCallback(
    async (next: MacLevel) => {
      setLevel(next);
      setCopied(false);
      if (!link) {
        return;
      }
      setMaking(true);
      try {
        setLink({ ...(await zero.macLink(next)), level: next });
      } catch (e) {
        setLink(null);
        setError((e as Error).message);
      } finally {
        setMaking(false);
      }
    },
    [link]
  );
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
        const got = await zero.takeMacLink(pasted.trim(), level);
        took({ id: got.pairing, check: got.check, name: got.name });
      } catch (err) {
        setError((err as Error).message);
      } finally {
        setTaking(false);
      }
    },
    [takes, pasted, level, took]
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
      <div className="flex flex-col gap-1.5">
        <div className="flex items-center gap-3">
          <span className="text-muted text-[13px]" id="mac-level">
            It may
          </span>
          {/* As the selector's Effort: a well, the picked one raised; arrows move the pick, as radios do. */}
          <div
            aria-labelledby="mac-level"
            className="bg-hover flex rounded-lg p-0.5"
            role="radiogroup"
          >
            {levels.map((l) => (
              <LevelOption
                key={l.id}
                l={l}
                pick={pick}
                picked={l.id === level}
              />
            ))}
          </div>
        </div>
        {/* Both lines in one cell, the other one hidden: the same height whichever is picked. */}
        <div className="text-muted grid text-[13px]">
          {levels.map((l) => (
            <span
              aria-hidden={l.id !== level}
              className={`text-pretty [grid-area:1/1] ${l.id === level ? "" : "invisible"}`}
              key={l.id}
            >
              {l.detail}
            </span>
          ))}
        </div>
      </div>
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

function LevelOption({
  l,
  picked,
  pick,
}: {
  l: (typeof levels)[number];
  picked: boolean;
  pick: (level: MacLevel) => void;
}) {
  const change = useCallback(() => pick(l.id), [pick, l.id]);
  return (
    <label
      className={`${radio} text-muted hover:text-ink has-checked:bg-page has-checked:text-ink flex h-10 items-center rounded-md px-3 text-[13px] whitespace-nowrap transition-colors duration-150 md:h-7 pointer-coarse:h-10 pointer-coarse:text-[14px]`}
    >
      <input
        checked={picked}
        className="sr-only"
        name="mac-level"
        onChange={change}
        type="radio"
      />
      {l.name}
    </label>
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
  `${n.name} was ${n.change === "added" ? "added" : "removed"}`;

// After removing a device that joined with the Secret Key: it can join again with it, so a new key keeps it out.
function KnewKey({ name }: { name: string }) {
  return (
    <p
      className="bg-well flex flex-wrap items-center gap-x-3 gap-y-2 rounded-lg px-3 py-2 text-[13px] text-pretty"
      role="status"
    >
      <span className="min-w-0 flex-1">
        {name} could know your Secret Key, so it can join again with it. Set a
        new Secret Key to keep it out.
      </span>
      <Link className={control} to="/settings/account">
        New Secret Key
      </Link>
    </p>
  );
}

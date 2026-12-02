import { type FormEvent, type ReactNode, useEffect, useRef, useState } from "react";
import { encode } from "uqr";
import { type DeviceRow, deviceRows } from "../lib/network";
import { type Device, type DeviceNotice, type MacLevel, type MacLink, type MacPairing, type PairLink } from "../lib/settings";
import { useZero, zero } from "../lib/zero";

import { Confirm, Frame, Section } from "./Settings";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle } from "./ui/dialog";
import { RowMenu } from "./ui/context-menu";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { Skeleton } from "./ui/skeleton";
import { button, field, ghost, more, primary } from "./ui/look";

// Over a relay, a browser adds no device and removes only itself (devices.rs): that's for zero-beta's own machine.
const relayedAdd = "Add a device in Zero on the machine itself: not through the relay";
const relayedRemove = "Remove other devices in Zero on the machine itself: through the relay, only this browser";
const relayedRename = "Rename other devices in Zero on the machine itself: through the relay, only this browser";
const noRelayAdd = "Zero isn't on a relay: start it with --relay to add a phone or a browser elsewhere.";

// Until the list comes, Skullet draws two rows in its shape.
const sample: Device[] = ["This browser", "A phone"].map((name, n) => ({ key: `${n}`, name, kind: n ? "phone" : "browser", level: "work", addedAt: 0, state: "online", you: !n }));

// A pairing with another Mac to check: `listed` once `tunnel` has shown it, so its leaving there means it ended.
type Check = MacPairing & { listed?: boolean };

// Settings › Devices: one list of what's linked to zero-beta: This Mac and the other Macs (on its own page), then the
// browsers and phones paired with it (this browser first); one Add.
export function DevicesSettings() {
  const status = useZero((s) => s.status);
  const devices = useZero((s) => s.devices);
  const pairings = useZero((s) => s.macPairings);
  // A pairing to check, opened from its row (Check…) or as the other Mac takes this one's link while Add is open.
  const [checking, setChecking] = useState<Check | null>(null);
  const relayed = useZero((s) => s.relayed) ?? false;
  const onRelay = useZero((s) => s.onRelay);
  const [error, setError] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<Device | null>(null);
  const [renaming, setRenaming] = useState<Device | null>(null);
  useEffect(() => {
    if (status !== "ready") return;
    zero.loadDevices().catch((e: Error) => setError(`Zero couldn't list the devices: ${e.message}`));
    // A Mac's pairing waits on this page's user (it took this one's link, maybe in another tab): read every 3 s, as
    // the Mac's page does. Only zero-beta's page on its own machine links Macs.
    if (zero.state.relayed) return;
    const read = () => zero.loadMacPairings().catch(() => {});
    read();
    const every = setInterval(read, 3000);
    return () => clearInterval(every);
  }, [status, relayed]);
  // With no relay, Add still opens on this machine: a browser extension pairs here without one.
  const off = relayed ? relayedAdd : null;
  const listed = devices && deviceRows(devices, !relayed, relayed ? [] : pairings);
  return (
    <Frame title="Devices" error={error}>
      <Lately />
      <Skeleton data={listed ?? (error ? [] : null)} sample={sample.map((device) => ({ id: device.key, name: device.name, kind: device.kind, device }))} label="Loading the devices">
        {(list) => (
          <Section
            title="In this network"
            accessory={
              <button type="button" disabled={!!off} title={off ?? undefined} onClick={() => setAdding(true)} className={ghost}>
                <Icon name="plus" className="size-4" />
                Add device…
              </button>
            }
          >
            {list.map((row) => (
              <DeviceLine key={row.id} row={row} relayed={relayed} check={(p) => (setChecking({ ...p, listed: true }), setAdding(true))} rename={setRenaming} remove={setRemoving} />
            ))}
            {!list.length && <li className="flex h-[60px] items-center px-4 text-sm text-muted md:h-[52px]">None yet</li>}
          </Section>
        )}
      </Skeleton>
      {adding && (
        <AddDevice
          macs={!relayed && onRelay === true}
          here={!relayed}
          checking={checking}
          setChecking={setChecking}
          onClose={() => (setAdding(false), setChecking(null))}
          noRelay={onRelay === false}
        />
      )}
      {renaming && <Rename device={renaming} onClose={() => setRenaming(null)} />}
      {removing && (
        <Confirm
          title={removing.you ? "Remove this browser?" : `Remove ${removing.name}?`}
          detail={
            removing.you
              ? "This page signs out of Zero. To come back, pair this browser again."
              : removing.kind === "mac"
                ? "Both machines forget each other, and its tasks leave this list. To link them again, use a new link."
                : removing.kind === "phone"
                ? "It can't reach Zero until you add it again."
                : removing.kind === "extension"
                ? "Agents can't use this Chrome any more. To add it again, copy a new link in Add device."
                : "It can't reach Zero any more. To add it again, use a new link."
          }
          action="Remove"
          onClose={() => setRemoving(null)}
          // Removing this browser closes its connection, maybe before the answer: not waited for.
          run={() => (removing.you ? (zero.removeDevice(removing.key).catch(() => {}), Promise.resolve()) : zero.removeDevice(removing.key))}
        />
      )}
    </Frame>
  );
}

// A row: a device with its ⋯ (and the same items on right-click), or a Mac's pairing waiting for its check. A component
// of its own: Skullet's Skeleton rewrites the elements it's handed, and the row menu needs its row as it is.
function DeviceLine({ row, relayed, check, rename, remove }: {
  row: DeviceRow;
  relayed: boolean;
  check: (pairing: MacPairing) => void;
  rename: (d: Device) => void;
  remove: (d: Device) => void;
}) {
  const items = row.device && !row.pairing && <DeviceItems d={row.device} relayed={relayed} rename={rename} remove={remove} />;
  const line = (
    <li className="flex h-[60px] items-center gap-3 pr-2 pl-4 md:h-[52px]">
      <Icon name={row.kind === "phone" ? "mobile" : row.kind === "mac" ? "monitor" : row.kind === "extension" ? "puzzle-piece" : "globe"} className="size-[18px] shrink-0 text-muted" />
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="truncate text-[15px] font-medium md:text-sm" title={row.name}>
          {row.name}
        </span>
        <span className="truncate text-[13px] text-muted md:text-xs">{row.detail ?? (row.device ? detail(row.device) : "")}</span>
      </div>
      {row.pairing ? (
        <button type="button" onClick={() => check(row.pairing!)} className={ghost}>
          Check…
        </button>
      ) : (
        items && <DeviceMenu name={row.name} items={items} />
      )}
    </li>
  );
  return items ? <RowMenu items={items}>{line}</RowMenu> : line;
}

function DeviceMenu({ name, items }: { name: string; items: ReactNode }) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger aria-label={`More for ${name}`} className={more}>
        <Icon name="dots" className="size-4" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">{items}</DropdownMenuContent>
    </DropdownMenu>
  );
}

function DeviceItems({ d, relayed, rename, remove }: { d: Device; relayed: boolean; rename: (d: Device) => void; remove: (d: Device) => void }) {
  return (
    <>
      {d.kind !== "mac" && (
        <DropdownMenuItem disabled={relayed && !d.you} title={relayed && !d.you ? relayedRename : undefined} onClick={() => rename(d)}>
          Rename…
        </DropdownMenuItem>
      )}
      <DropdownMenuItem disabled={relayed && !d.you} title={relayed && !d.you ? relayedRemove : undefined} onClick={() => remove(d)}>
        Remove…
      </DropdownMenuItem>
    </>
  );
}

// What a row says under its name: this browser, or whether it's connected now (and when it last was).
function detail(d: Device) {
  if (d.you) return "This browser";
  if (d.state === "online") return d.via === "relay" ? "Connected through the relay" : "Connected";
  // zero-beta names every browser "Browser": when it was added tells them apart.
  return d.lastSeen ? `Not connected · seen ${ago(d.lastSeen)}` : `Not connected · added ${ago(d.addedAt)}`;
}

function ago(seconds: number) {
  const minutes = Math.max(0, Math.round((Date.now() / 1000 - seconds) / 60));
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  if (minutes < 1440) return `${Math.round(minutes / 60)} h ago`;
  const days = Math.round(minutes / 1440);
  return days === 1 ? "yesterday" : `${days} days ago`;
}

// Add device: a link for one more browser, at Work, once, for 5 minutes: its QR code for a phone's camera, the link to
// copy, and the code it asks for. Made again in place once it ends.
// With `macs` (zero-beta's page on its own machine), Add a Mac too, as the Mac's Add device: a link for the other Mac
// to paste, or the other Mac's link pasted here; then both pages show one code, and the user compares them.
function AddDevice({ onClose, noRelay, macs, here, checking, setChecking }: {
  onClose: () => void;
  noRelay: boolean;
  macs: boolean;
  here: boolean;
  checking: Check | null;
  setChecking: (pairing: Check | null) => void;
}) {
  // The other Mac took this one's link (its pairing, in `tunnel`): its code to check.
  const pairings = useZero((s) => s.macPairings);
  useEffect(() => {
    if (macs && !checking && pairings?.length) setChecking({ ...pairings[0], listed: true });
  }, [pairings?.length]);
  if (checking) return <CheckCode pairing={checking} onClose={onClose} again={() => setChecking(null)} />;
  return <Offer onClose={onClose} noRelay={noRelay} macs={macs} here={here} took={setChecking} />;
}

// Not on a relay (or the link refused), zero-beta's reason stands where the link would be, and a browser extension
// can still be added below.
function Offer({ onClose, noRelay, macs, here, took }: {
  onClose: () => void;
  noRelay: boolean;
  macs: boolean;
  here: boolean;
  took: (pairing: Check) => void;
}) {
  const [pair, setPair] = useState<PairLink | null>(null);
  const [left, setLeft] = useState(0);
  const [copied, setCopied] = useState(false);
  const [why, setWhy] = useState<string | null>(noRelay ? noRelayAdd : null);
  const make = () =>
    zero.pairBrowser().then(
      (p) => (setPair(p), setCopied(false)),
      (e: Error) => setWhy(e.message),
    );
  // One link as the dialog opens, though React runs an effect twice in development.
  const asked = useRef(false);
  useEffect(() => {
    if (!asked.current && !why) (asked.current = true), make();
  });
  useEffect(() => {
    if (!pair) return;
    const tick = () => setLeft(Math.max(0, Math.round(pair.until - Date.now() / 1000)));
    tick();
    const every = setInterval(tick, 1000);
    return () => clearInterval(every);
  }, [pair]);
  const ended = !!pair && left === 0;
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      {/* The header and Done stay; the body between them scrolls on a short screen. */}
      <DialogContent className="max-h-[calc(100dvh-32px)] w-[min(440px,calc(100vw-2rem))] gap-0 overflow-hidden p-0">
        <div className="flex flex-col gap-1.5 p-5 pb-4">
          <DialogTitle>Add a device</DialogTitle>
          <DialogDescription>Another browser, at Work: it can read and run tasks, not add or remove devices.</DialogDescription>
        </div>
        <div className="min-h-0 overflow-y-auto overscroll-contain px-5">
          <div className="flex flex-col gap-4">
            {why ? (
              <p role="alert" className="text-[13px] text-muted text-pretty">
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
                  <span>In another browser: open this link, then type its code.</span>
                  <button
                    type="button"
                    disabled={!pair || ended}
                    onClick={() => navigator.clipboard.writeText(pair!.link).then(() => setCopied(true))}
                    className={`${ghost} -ml-2.5 self-start`}
                  >
                    <Icon name={copied ? "check" : "copy"} className="size-4" />
                    {copied ? "Copied" : "Copy link"}
                  </button>
                  {pair && (
                    <span className="text-muted">
                      Code <span className="font-mono font-medium text-ink tabular-nums">{pair.code}</span>
                    </span>
                  )}
                </div>
              </div>
              <div className="flex h-8 items-center justify-between gap-2">
                <span role="timer" className="text-[13px] text-muted tabular-nums">
                  {!pair ? "" : ended ? "This link ended." : `Ends in ${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}`}
                </span>
                {ended && (
                  <button type="button" onClick={make} className={button}>
                    New link
                  </button>
                )}
              </div>
              </>
            )}
            {macs && <AddMac took={took} />}
            {here && <AddExtension />}
          </div>
        </div>
        <div className="flex justify-end p-5 pt-4">
          <DialogClose className={button}>Done</DialogClose>
        </div>
      </DialogContent>
    </Dialog>
  );
}

// Chrome's Zero beta extension: a link copied here, pasted into the extension's Pair page. It links on this machine
// alone, at Work, and makes only a browser's own ops.
function AddExtension() {
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);
  async function copy() {
    setError(null);
    try {
      await navigator.clipboard.writeText((await zero.extensionLink()).link);
      setCopied(true);
    } catch (e) {
      setError((e as Error).message);
    }
  }
  return (
    <section aria-label="Add a browser extension" className="flex flex-col gap-2 border-t border-line pt-4">
      <h3 className="text-sm font-semibold">Add a browser extension</h3>
      <span className="text-[13px] text-muted text-pretty">Copy this link, then paste it in the Zero beta extension's Pair page in Chrome. Without a relay, it pairs Chrome on this machine only.</span>
      <button type="button" onClick={copy} className={`${ghost} -ml-2.5 self-start`}>
        <Icon name={copied ? "check" : "copy"} className="size-4" />
        {copied ? "Copied" : "Copy link"}
      </button>
      {error && <span role="alert" className="text-[13px] text-red">{error}</span>}
    </section>
  );
}

const levels: { id: MacLevel; name: string; detail: string }[] = [
  { id: "work", name: "Work", detail: "Read and run tasks on this machine." },
  { id: "watch", name: "Watch", detail: "Read only: it can't start or answer anything." },
];

// Add a Mac: what the other Mac may do on this one (Work or Watch, never Owner), this Mac's link for it to paste (made
// as it's copied, at that level), or its link pasted here (taken at that level).
function AddMac({ took }: { took: (pairing: Check) => void }) {
  const [level, setLevel] = useState<MacLevel>("work");
  const [link, setLink] = useState<(MacLink & { level: MacLevel }) | null>(null);
  const [copied, setCopied] = useState(false);
  const [pasted, setPasted] = useState("");
  const [taking, setTaking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [making, setMaking] = useState(false);
  // One link until it ends or the level changes: a new one withdraws the link before it (only the last pairs).
  const live = link && link.level === level && link.until * 1000 > Date.now() + 5000 ? link : null;
  async function copy() {
    setError(null);
    setMaking(!live);
    try {
      const made = live ?? { ...(await zero.macLink(level)), level };
      setLink(made);
      await navigator.clipboard.writeText(made.link);
      setCopied(true);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setMaking(false);
    }
  }
  // A link already made is withdrawn at once for one at the new level: never a link that grants more than shown.
  async function pick(next: MacLevel) {
    setLevel(next);
    setCopied(false);
    if (!link) return;
    setMaking(true);
    try {
      setLink({ ...(await zero.macLink(next)), level: next });
    } catch (e) {
      setLink(null);
      setError((e as Error).message);
    } finally {
      setMaking(false);
    }
  }
  const takes = /^zero:\/\/pair\?\S+/.test(pasted.trim());
  async function take(e: FormEvent) {
    e.preventDefault();
    if (!takes) return;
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
  }
  return (
    <section aria-label="Add a machine" className="flex flex-col gap-3 border-t border-line pt-4">
      <h3 className="text-sm font-semibold">Add a machine</h3>
      <div className="flex flex-col gap-1.5">
        <div className="flex items-center gap-3">
          <span id="mac-level" className="text-[13px] text-muted">
            It may
          </span>
          {/* As the selector's Effort: a well, the picked one raised; arrows move the pick, as radios do. */}
          <div
            role="radiogroup"
            aria-labelledby="mac-level"
            onKeyDown={(e) => {
              if (!["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(e.key)) return;
              e.preventDefault();
              const next = level === "work" ? "watch" : "work";
              pick(next);
              e.currentTarget.querySelector<HTMLElement>(`[data-level=${next}]`)?.focus();
            }}
            className="flex rounded-lg bg-hover p-0.5"
          >
            {levels.map((l) => (
              <button
                key={l.id}
                type="button"
                role="radio"
                data-level={l.id}
                aria-checked={l.id === level}
                tabIndex={l.id === level ? 0 : -1}
                onClick={() => l.id !== level && pick(l.id)}
                className="h-10 rounded-md px-3 text-[13px] whitespace-nowrap md:h-7 text-muted transition-colors duration-150 hover:text-ink aria-checked:bg-page aria-checked:text-ink aria-checked:shadow-[0_0_0_0.5px_var(--menu-stroke),0_1px_2px_rgb(0_0_0/0.08)] pointer-coarse:h-10 pointer-coarse:text-[14px]"
              >
                {l.name}
              </button>
            ))}
          </div>
        </div>
        {/* Both lines in one cell, the other one hidden: the same height whichever is picked. */}
        <div className="grid text-[13px] text-muted">
          {levels.map((l) => (
            <span key={l.id} aria-hidden={l.id !== level} className={`[grid-area:1/1] text-pretty ${l.id === level ? "" : "invisible"}`}>
              {l.detail}
            </span>
          ))}
        </div>
      </div>
      <div className="flex items-center gap-3 text-[13px] text-pretty">
        <span className="min-w-0 flex-1">On the other machine: open its page's Settings › Devices › Add device, then paste this link.</span>
        <button type="button" onClick={copy} disabled={making} className={`${ghost} shrink-0`}>
          <Icon name={copied ? "check" : "copy"} className="size-4" />
          {copied ? "Copied" : "Copy link"}
        </button>
      </div>
      <form onSubmit={take} className="flex flex-col gap-2">
        <label htmlFor="mac-link" className="text-[13px]">
          Have a link from another machine?
        </label>
        <div className="flex gap-2">
          <input
            id="mac-link"
            aria-label="Another machine's link"
            placeholder="Paste its link"
            value={pasted}
            onChange={(e) => (setPasted(e.target.value), setError(null))}
            autoComplete="off"
            spellCheck={false}
            className={field}
          />
          <button type="submit" disabled={!takes || taking} className={pasted.trim() ? primary : button}>
            Next
          </button>
        </div>
        <p role={error ? "alert" : undefined} className="min-h-5 text-[13px] text-red">
          {error}
        </p>
      </form>
    </section>
  );
}

// Both pages show one code; the user compares them and chooses Add on both. Add answers once both said (linked), or
// refused; Cancel says no, its error not shown (the pairing ends, as asked). Gone from `tunnel` once listed: said.
function CheckCode({ pairing, onClose, again }: { pairing: Check; onClose: () => void; again: () => void }) {
  const pairings = useZero((s) => s.macPairings);
  const [adding, setAdding] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [listed, setListed] = useState(!!pairing.listed);
  const there = pairings?.some((p) => p.id === pairing.id) ?? false;
  useEffect(() => {
    if (there) setListed(true);
  }, [there]);
  const gone = !adding && listed && !there;
  async function add() {
    setAdding(true);
    setError(null);
    try {
      await zero.confirmMac(pairing.id, true);
      onClose();
    } catch (e) {
      setError((e as Error).message);
      setAdding(false);
    }
  }
  const cancel = () => {
    if (!gone) zero.confirmMac(pairing.id, false).catch(() => {});
    onClose();
  };
  return (
    <Dialog open onOpenChange={(open) => !open && cancel()}>
      <DialogContent className="w-[min(440px,calc(100vw-2rem))]">
        <div className="flex flex-col gap-1.5">
          <DialogTitle>Check the code</DialogTitle>
          <DialogDescription>Check that {pairing.name || "the other machine"} shows the same code, then choose Add on both machines.</DialogDescription>
        </div>
        <p aria-label="The code" className="py-3 text-center font-mono text-[28px] font-medium tracking-wide tabular-nums">
          {`${pairing.check.slice(0, 3)} ${pairing.check.slice(3)}`}
        </p>
        <div className="flex items-center justify-between gap-2">
          <span role={error || gone ? "alert" : "status"} className="min-w-0 text-[13px] text-pretty text-muted">
            {gone ? "The other machine cancelled or ran out of time. Start again on both machines." : error ? <span className="text-red">{error}</span> : adding ? "Waiting for the other machine…" : ""}
          </span>
          <div className="flex shrink-0 gap-2">
            {gone ? (
              <button type="button" onClick={again} className={button}>
                Start again
              </button>
            ) : (
              <>
                <button type="button" disabled={adding} onClick={cancel} className={button}>
                  Cancel
                </button>
                <button type="button" disabled={adding} onClick={add} className={primary}>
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
function QrCode({ text }: { text: string }) {
  const { size, data } = encode(text, { border: 0, ecc: "M" });
  let path = "";
  data.forEach((row, y) =>
    row.forEach((dark, x) => {
      if (dark) path += `M${x} ${y}h1v1h-1z`;
    }),
  );
  return (
    <svg role="img" aria-label="QR code of the link" viewBox={`0 0 ${size} ${size}`} shapeRendering="crispEdges" className="size-full text-black">
      <path d={path} fill="currentColor" />
    </svg>
  );
}

// The devices paired or removed in the last minute (zero-beta tells every device), a line each, the newest first.
function Lately() {
  const notices = useZero((s) => s.deviceNotices) ?? [];
  const [now, setNow] = useState(() => Date.now() / 1000);
  const shown = notices.filter((n) => now - n.at < 60).reverse();
  useEffect(() => {
    if (!shown.length) return;
    const tick = setTimeout(() => setNow(Date.now() / 1000), 1000);
    return () => clearTimeout(tick);
  });
  if (!shown.length) return null;
  return (
    <div role="status" className="flex flex-col gap-1 text-sm text-muted">
      {shown.map((n) => (
        <p key={`${n.at}-${n.change}-${n.name}`}>{said(n)}</p>
      ))}
    </div>
  );
}

const said = (n: DeviceNotice) => `${n.name} was ${n.change === "added" ? "added" : "removed"}`;

function Rename({ device, onClose }: { device: Device; onClose: () => void }) {
  const [name, setName] = useState(device.name);
  const [error, setError] = useState<string | null>(null);
  async function submit(e: FormEvent) {
    e.preventDefault();
    try {
      await zero.renameDevice(device.key, name.trim());
      onClose();
    } catch (err) {
      setError(`Zero couldn't rename it: ${(err as Error).message}`);
    }
  }
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="w-[min(400px,calc(100vw-2rem))]">
        <form onSubmit={submit} className="flex flex-col gap-4">
          <DialogTitle>Rename {device.you ? "this browser" : device.name}</DialogTitle>
          <input data-1p-ignore aria-label="Name" value={name} onChange={(e) => setName(e.target.value)} maxLength={64} autoComplete="off" className={field} />
          {error && (
            <p role="alert" className="text-sm text-red">
              {error}
            </p>
          )}
          <div className="flex justify-end gap-2">
            <DialogClose type="button" className={button}>
              Cancel
            </DialogClose>
            <button type="submit" disabled={!name.trim() || name.trim() === device.name} className={primary}>
              Save
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

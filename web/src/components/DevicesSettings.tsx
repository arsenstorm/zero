import { type FormEvent, useEffect, useRef, useState } from "react";
import { encode } from "uqr";
import type { Device, DeviceNotice, PairLink } from "../lib/settings";
import { useZero, zero } from "../lib/zero";
import { primary } from "./Later";
import { button, Confirm, Frame, field, ghost, more, Section } from "./Settings";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle } from "./ui/dialog";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { Skeleton } from "./ui/skeleton";

// Over a relay, a browser adds no device and removes only itself (devices.rs): that's for zero-beta's own machine.
const relayedAdd = "Add a device in Zero on the Mac itself: not through the relay";
const relayedRemove = "Remove other devices in Zero on the Mac itself: through the relay, only this browser";
const relayedRename = "Rename other devices in Zero on the Mac itself: through the relay, only this browser";
const noRelayAdd = "zero-beta isn't on a relay: start it with --relay to add a browser elsewhere";

// Until the list comes, Skullet draws two rows in its shape.
const sample: Device[] = ["This browser", "A phone"].map((name, n) => ({ key: `${n}`, name, kind: n ? "phone" : "browser", level: "work", addedAt: 0, state: "online", you: !n }));

// Settings › Devices: one list of the browsers and phones paired with zero-beta (this browser first), one Add.
export function DevicesSettings() {
  const status = useZero((s) => s.status);
  const devices = useZero((s) => s.devices);
  const relayed = useZero((s) => s.relayed) ?? false;
  const onRelay = useZero((s) => s.onRelay);
  const [error, setError] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  // zero-beta's refusal when it isn't on a relay: Add stays off with it.
  const [noRelay, setNoRelay] = useState<string | null>(null);
  const [removing, setRemoving] = useState<Device | null>(null);
  const [renaming, setRenaming] = useState<Device | null>(null);
  useEffect(() => {
    if (status === "ready") zero.loadDevices().catch((e: Error) => setError(`Zero couldn't list the devices: ${e.message}`));
  }, [status]);
  const off = relayed ? relayedAdd : onRelay === false ? noRelayAdd : noRelay;
  const listed = devices && [...devices].sort((a, b) => Number(b.you) - Number(a.you));
  return (
    <Frame title="Devices" error={error}>
      <Lately />
      <Skeleton data={listed ?? (error ? [] : null)} sample={sample} label="Loading the devices">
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
            {list.map((d) => (
              <li key={d.key} className="flex h-[60px] items-center gap-3 pr-2 pl-4 md:h-[52px]">
                <Icon name={d.kind === "phone" ? "mobile" : "globe"} className="size-[18px] shrink-0 text-muted" />
                <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                  <span className="truncate text-[15px] font-medium md:text-sm" title={d.name}>
                    {d.name}
                  </span>
                  <span className="truncate text-[13px] text-muted md:text-xs">{detail(d)}</span>
                </div>
                <DropdownMenu>
                  <DropdownMenuTrigger aria-label={`More for ${d.name}`} className={more}>
                    <Icon name="dots" className="size-4" />
                  </DropdownMenuTrigger>
                  <DropdownMenuContent align="end">
                    <DropdownMenuItem disabled={relayed && !d.you} title={relayed && !d.you ? relayedRename : undefined} onClick={() => setRenaming(d)}>
                      Rename…
                    </DropdownMenuItem>
                    <DropdownMenuItem disabled={relayed && !d.you} title={relayed && !d.you ? relayedRemove : undefined} onClick={() => setRemoving(d)}>
                      Remove…
                    </DropdownMenuItem>
                  </DropdownMenuContent>
                </DropdownMenu>
              </li>
            ))}
            {!list.length && <li className="flex h-[60px] items-center px-4 text-sm text-muted md:h-[52px]">None yet</li>}
          </Section>
        )}
      </Skeleton>
      {adding && <AddDevice onClose={() => setAdding(false)} refused={(why) => (setNoRelay(why), setAdding(false), setError(why))} />}
      {renaming && <Rename device={renaming} onClose={() => setRenaming(null)} />}
      {removing && (
        <Confirm
          title={removing.you ? "Remove this browser?" : `Remove ${removing.name}?`}
          detail={
            removing.you
              ? "This page signs out of zero-beta. To come back, pair this browser again."
              : removing.kind === "phone"
                ? "It can't reach zero-beta until you add it again."
                : "It can't reach zero-beta any more. To add it again, use a new link."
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
function AddDevice({ onClose, refused }: { onClose: () => void; refused: (why: string) => void }) {
  const [pair, setPair] = useState<PairLink | null>(null);
  const [left, setLeft] = useState(0);
  const [copied, setCopied] = useState(false);
  const make = () =>
    zero.pairBrowser().then(
      (p) => (setPair(p), setCopied(false)),
      (e: Error) => refused(e.message),
    );
  // One link as the dialog opens, though React runs an effect twice in development.
  const asked = useRef(false);
  useEffect(() => {
    if (!asked.current) (asked.current = true), make();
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
      <DialogContent className="w-[min(440px,calc(100vw-2rem))]">
        <div className="flex flex-col gap-1.5">
          <DialogTitle>Add a device</DialogTitle>
          <DialogDescription>Another browser, at Work: it can read and run tasks, not add or remove devices.</DialogDescription>
        </div>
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
        <div className="flex items-center justify-between gap-2">
          <span role="timer" className="text-[13px] text-muted tabular-nums">
            {!pair ? "" : ended ? "This link ended." : `Ends in ${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}`}
          </span>
          <div className="flex gap-2">
            {ended && (
              <button type="button" onClick={make} className={button}>
                New link
              </button>
            )}
            <DialogClose className={button}>Done</DialogClose>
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
          <input aria-label="Name" value={name} onChange={(e) => setName(e.target.value)} maxLength={64} autoComplete="off" className={field} />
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

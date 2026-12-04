import { Link } from "@tanstack/react-router";
import {
  type ChangeEvent,
  type FormEvent,
  memo,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import {
  defaultBrowser,
  firstOf,
  extensions as inOrder,
  moved,
  siteOf,
} from "../lib/browsers";
import { useBrowsersRead } from "../lib/on-browsers";
import { fenced } from "../lib/parity";
import type { Device } from "../lib/settings";
import { useShape } from "../lib/shape";
import { errorText, useZero, zero } from "../lib/zero";
import { Frame, Row, Section, Switch } from "./settings";
import { RowMenu } from "./ui/context-menu";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { field, ghost, more } from "./ui/look";
import { Skeleton } from "./ui/skeleton";

// Settings › Browsers, as the Mac's: the browsers agents use (here, the Zero extensions paired in Devices), whether
// pages' dialogs are answered for them, and the sites no task may open, in every browser (browser.rs settings). The
// side panel and the Mac's own Chrome, Firefox and Safari setup are Zero.app's. zerod saves these only from its
// own page: through the relay they're read-only, as clearing a blocked site from afar would open it to agents.

// `order`: the paired extensions' keys, the default first; absent until the user picks one (job 3).
interface Kept {
  blocked: string[];
  dialogs: boolean;
  order?: string[];
}
interface Attached {
  connected?: boolean;
  id: string;
  name: string;
  version: string;
}

const sample: Device = {
  key: "x",
  name: "Chrome on this Mac",
  kind: "extension",
  level: "work",
  addedAt: 0,
  state: "online",
  you: false,
};
const readOnly =
  "Change this in Zero on the machine itself: browser settings aren't changed through the relay";

const extension = (d: Device) => d.kind === "extension";
const connected = (a: Attached) => a.connected !== false;

export function BrowsersSettings() {
  const relayed = useZero((s) => fenced(s.relayed));
  // What the page read the last time it was open, drawn at once while it reads again.
  const [kept, setKept] = useState<Kept | null>(
    () => zero.answered<Kept>("browserSettings") ?? null
  );
  const [extensions, setExtensions] = useState<Device[] | null>(
    () => zero.answered<Device[]>("devices")?.filter(extension) ?? null
  );
  const [attached, setAttached] = useState<Attached[]>(
    () => zero.answered<Attached[]>("browsers")?.filter(connected) ?? []
  );
  const [error, setError] = useState<string | null>(null);
  // A read refused is said and asked again with the others, so the page's bones are never there for good.
  const unread = useRef<boolean>(true);
  // Which extensions are connected now: read again when zerod says its browsers changed.
  useBrowsersRead(() => {
    if (unread.current) {
      zero.readKept<Kept>("browserSettings").then(
        (k) => {
          unread.current = false;
          setKept(k);
          return setError(null);
        },
        (e) =>
          setError(`Zero couldn't read the browser settings: ${errorText(e)}`)
      );
    }
    zero.readKept<Device[]>("devices").then(
      (d) => setExtensions(d.filter(extension)),
      () => setExtensions([])
    );
    zero.readKept<Attached[]>("browsers").then(
      (b) => setAttached(b.filter(connected)),
      () => undefined
    );
  });

  // Over what was read: the page's rows are drawn from it once loaded, never from the bones.
  const save = useCallback(
    async (given: Partial<Kept>) => {
      if (!kept) {
        return;
      }
      const next = { ...kept, ...given };
      setKept(next);
      try {
        await zero.call("saveBrowserSettings", { browser: next });
        setError(null);
      } catch (e) {
        setKept(kept);
        setError(`Zero couldn't save it: ${errorText(e)}`);
      }
    },
    [kept]
  );
  const saveOrder = useCallback((order: string[]) => save({ order }), [save]);
  const saveDialogs = useCallback(
    (dialogs: boolean) => save({ dialogs }),
    [save]
  );
  const saveBlocked = useCallback(
    (blocked: string[]) => save({ blocked }),
    [save]
  );

  // Unread, nothing to change: saving a list never read would clear the blocked sites.
  const loaded = kept && extensions ? { kept, extensions } : null;
  // As many rows as each list had the last time (kept in this browser): what loads lands where the bones were.
  const bones = Number(useShape("browsers", extensions?.length, "1"));
  const blockedBones = Number(useShape("blocked", kept?.blocked.length, "1"));
  return (
    <Frame error={error} title="Browsers">
      <Skeleton
        data={loaded}
        label="Loading the browsers"
        sample={{
          kept: {
            blocked: Array.from(
              { length: blockedBones },
              (_, n) => `bank-${n}.com`
            ),
            dialogs: false,
          },
          extensions: Array.from({ length: bones }, (_, n) => ({
            ...sample,
            key: `x${n}`,
          })),
        }}
      >
        {({ kept: k, extensions: list }) => (
          // Frame's gap between sections, as Skullet wraps them in its own box.
          <div className="flex flex-col gap-8">
            <Section
              accessory={
                <Link className={ghost} to="/settings/devices">
                  <Icon className="size-4" name="plus" />
                  Add in Devices
                </Link>
              }
              title="Agents' browsers"
            >
              {list.length ? (
                inOrder(list, k.order).map((d, at, ordered) => (
                  <BrowserRow
                    at={at}
                    attached={attached}
                    browser={d}
                    isDefault={
                      defaultBrowser(
                        ordered,
                        k.order,
                        attached.map((a) => a.id)
                      )?.key === d.key
                    }
                    key={d.key}
                    order={saveOrder}
                    ordered={ordered}
                    relayed={relayed}
                  />
                ))
              ) : (
                <li className="text-muted flex h-[60px] items-center px-4 text-sm md:h-[52px]">
                  None yet
                </li>
              )}
            </Section>
            <ChromeExtension />
            <Section title="Dialogs">
              <Row
                detail="Alerts and prompts answer at once; the agent is told."
                title="Replace pages' dialogs in agents' tabs"
              >
                <span className="bg-well text-muted rounded-full px-2 py-0.5 text-xs font-medium">
                  Experimental
                </span>
                <Switch
                  disabled={relayed}
                  label="Replace pages' dialogs in agents' tabs"
                  on={k.dialogs}
                  onChange={saveDialogs}
                  title={relayed ? readOnly : undefined}
                />
              </Row>
            </Section>
            <BlockedSites
              relayed={!!relayed}
              save={saveBlocked}
              sites={k.blocked}
            />
          </div>
        )}
      </Skeleton>
    </Frame>
  );
}

// A paired extension: whether it's connected, whether new tasks use it, and its menu to order it.
function BrowserRow({
  browser: d,
  at,
  ordered,
  attached,
  isDefault,
  relayed,
  order,
}: {
  browser: Device;
  at: number;
  ordered: Device[];
  attached: Attached[];
  isDefault: boolean;
  relayed?: boolean;
  order: (keys: string[]) => void;
}) {
  const on = attached.find((a) => a.id === d.key);
  const makeDefault = useCallback(
    () => order(firstOf(ordered, d.key)),
    [order, ordered, d.key]
  );
  const moveUp = useCallback(
    () => order(moved(ordered, d.key, -1)),
    [order, ordered, d.key]
  );
  const moveDown = useCallback(
    () => order(moved(ordered, d.key, 1)),
    [order, ordered, d.key]
  );
  const items = (
    <>
      {!isDefault && (
        <DropdownMenuItem
          disabled={relayed}
          onClick={makeDefault}
          title={relayed ? readOnly : undefined}
        >
          <Icon name="circle-check" />
          Make default
        </DropdownMenuItem>
      )}
      <DropdownMenuItem
        disabled={relayed || at === 0}
        onClick={moveUp}
        title={relayed ? readOnly : undefined}
      >
        <Icon name="arrow-up" />
        Move up
      </DropdownMenuItem>
      <DropdownMenuItem
        disabled={relayed || at === ordered.length - 1}
        onClick={moveDown}
        title={relayed ? readOnly : undefined}
      >
        <Icon className="rotate-180" name="arrow-up" />
        Move down
      </DropdownMenuItem>
    </>
  );
  const row = (
    <Row
      detail={
        on
          ? `Connected${on.version ? ` · Zero ${on.version}` : ""}`
          : "Not connected"
      }
      title={d.name}
    >
      {/* With two or more, which one new tasks use, and the order they're tried in: in each row's menu. */}
      {ordered.length > 1 && isDefault && (
        <span
          className="bg-well text-muted shrink-0 rounded-full px-2 py-0.5 text-xs font-medium"
          title="New tasks use it unless you pick another"
        >
          Default
        </span>
      )}
      <span
        aria-hidden
        className={`size-2 shrink-0 rounded-full ${on ? "bg-green" : "bg-ink/20"} ${ordered.length > 1 ? "" : "mr-2"}`}
      />
      {ordered.length > 1 && (
        <DropdownMenu>
          <DropdownMenuTrigger
            aria-label={`More for ${d.name}`}
            className={more}
          >
            <Icon className="size-4" name="dots" />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">{items}</DropdownMenuContent>
        </DropdownMenu>
      )}
    </Row>
  );
  // With one browser, nothing to order: no menu.
  return ordered.length > 1 ? <RowMenu items={items}>{row}</RowMenu> : row;
}

// The sites no task may open, in every browser: one a row, removed from its row, added from the last.
function BlockedSites({
  sites,
  relayed,
  save,
}: {
  sites: string[];
  relayed: boolean;
  save: (sites: string[]) => void;
}) {
  const [adding, setAdding] = useState("");
  const [wrong, setWrong] = useState(false);
  const add = useCallback(
    (e: FormEvent) => {
      e.preventDefault();
      // Its host, as zerod matches it: "https://bank.com/login" and "bank.com" are one site. What is no host stays
      // in the field, marked.
      const site = siteOf(adding);
      if (!site) {
        return setWrong(!!adding.trim());
      }
      setAdding("");
      if (!sites.includes(site)) {
        save([...sites, site]);
      }
    },
    [adding, sites, save]
  );
  const unblock = useCallback(
    (site: string) => save(sites.filter((s) => s !== site)),
    [sites, save]
  );
  const type = useCallback((e: ChangeEvent<HTMLInputElement>) => {
    setAdding(e.target.value);
    setWrong(false);
  }, []);
  const wrongTip = wrong ? "A site's name, such as bank.com" : undefined;
  return (
    <Section title="Blocked sites">
      {sites.map((site) => (
        <BlockedRow
          key={site}
          relayed={relayed}
          site={site}
          unblock={unblock}
        />
      ))}
      <li className="flex min-h-[60px] items-center px-2 md:min-h-[52px]">
        <form className="flex-1" onSubmit={add}>
          <input
            aria-invalid={wrong}
            aria-label="Add a site"
            autoComplete="off"
            className={`${field} aria-[invalid=true]:border-red w-full`}
            data-1p-ignore
            disabled={relayed}
            onChange={type}
            placeholder="Add a site, such as bank.com"
            spellCheck={false}
            title={relayed ? readOnly : wrongTip}
            value={adding}
          />
        </form>
      </li>
    </Section>
  );
}

function BlockedLine({
  site,
  relayed,
  unblock,
}: {
  site: string;
  relayed: boolean;
  unblock: (site: string) => void;
}) {
  const click = useCallback(() => unblock(site), [unblock, site]);
  return (
    <Row title={site}>
      <button
        aria-label={`Unblock ${site}`}
        className="text-muted hover:bg-hover hover:text-ink flex size-11 items-center justify-center rounded-lg transition-colors duration-150 disabled:opacity-40 md:size-8"
        disabled={relayed}
        onClick={click}
        title={relayed ? readOnly : "Unblock it"}
        type="button"
      >
        <Icon className="size-4" name="xmark" />
      </button>
    </Row>
  );
}
const BlockedRow = memo(BlockedLine);

// zerod's own Chrome extension, as a file to load unpacked (extensionZip, Watch): its version, Download, and the
// steps to load and pair it. The extension's popup sends the user here when zerod has a newer one.
interface Zip {
  data: string;
  id: string;
  name: string;
  version: string;
}
// Read once a page load: the file is large, and Skullet draws the section twice (its sample, then the page).
let zipOnce: Promise<Zip> | null = null;

function ChromeExtension() {
  const status = useZero((s) => s.status);
  const relayed = useZero((s) => fenced(s.relayed));
  const [zip, setZip] = useState<Zip | null>(null);
  const [off, setOff] = useState<string | null>(null);
  useEffect(() => {
    if (status !== "ready") {
      return;
    }
    zipOnce ??= zero.call("extensionZip") as Promise<Zip>;
    zipOnce.then(setZip, (e) => {
      zipOnce = null;
      setOff(errorText(e));
    });
  }, [status]);
  const download = useCallback(() => {
    if (!zip) {
      return;
    }
    const bytes = Uint8Array.from(atob(zip.data), (c) => c.charCodeAt(0));
    const link = document.createElement("a");
    link.href = URL.createObjectURL(
      new Blob([bytes], { type: "application/zip" })
    );
    link.download = zip.name;
    link.click();
    // Later, not at once: Safari can drop a download whose address is revoked straight after the click.
    setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
  }, [zip]);
  const code = "rounded bg-well px-1 font-mono text-[12px] text-ink";
  // A non-breaking space until it's read: the row keeps its height.
  const offTitle = off ? "Not in this Zero" : "\u00a0";
  return (
    <Section title="Zero for Chrome">
      <Row
        detail={off ?? (zip ? zip.name : "\u00a0")}
        title={zip ? `Version ${zip.version}` : offTitle}
      >
        <button
          className={`${ghost} mr-1`}
          disabled={!zip}
          onClick={download}
          type="button"
        >
          Download
        </button>
      </Row>
      <li className="px-4 py-3">
        <ol className="text-muted flex list-decimal flex-col gap-1.5 pl-5 text-[13px] leading-5 text-pretty">
          <li>Download it with the button above, and unzip it.</li>
          <li>
            Open <span className={code}>chrome://extensions</span> and turn on
            Developer mode.
          </li>
          <li>Click Load unpacked, and pick the unzipped folder.</li>
          <li>
            Make sure its ID is{" "}
            <span className={`${code} break-all`}>
              {zip?.id ?? "jodbblimebolpomichflhefciboopife"}
            </span>
            .
          </li>
          <li>
            Pair it:{" "}
            {relayed ? (
              // Through the relay the link can't be made (devices.rs): where it is, as words; the address in two
              // parts, as the build refuses a dev server's address in the page by this shape.
              <>
                on the machine that runs Zero, open{" "}
                <span className={`${code} select-all`}>
                  {"http://zero.localhost"}
                  {":47300"}
                </span>
                , then Settings › Devices
              </>
            ) : (
              <>
                open{" "}
                <Link
                  className="text-ink font-medium underline decoration-dashed underline-offset-4"
                  to="/settings/devices"
                >
                  Settings › Devices
                </Link>
              </>
            )}
            , click Add device, and Copy link under Add a browser extension.
            Paste the link in the extension's Pair page in Chrome.
          </li>
        </ol>
      </li>
    </Section>
  );
}

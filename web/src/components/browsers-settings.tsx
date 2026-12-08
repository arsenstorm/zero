import { Link } from "@tanstack/react-router";
import {
  type ChangeEvent,
  type FormEvent,
  memo,
  useCallback,
  useEffect,
  useState,
} from "react";
import { inApp } from "../lib/app-shell";
import {
  defaultBrowser,
  firstOf,
  extensions as inOrder,
  moved,
  siteOf,
} from "../lib/browsers";
import { useBrowsersRead } from "../lib/on-browsers";
import type { Device } from "../lib/settings";
import { useShape } from "../lib/shape";
import { errorText, useZero, zero } from "../lib/zero";
import { EmptyState } from "./empty-state";
import { Frame, Row, Section, Switch } from "./settings";
import { RowMenu } from "./ui/context-menu";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { field, ghost, iconButton, propertyLink, tag } from "./ui/look";
import { Skeleton } from "./ui/skeleton";

// Settings › Browsers, as the Mac's: the browsers agents use (here, the Zero extensions paired in Devices), whether
// pages' dialogs are answered for them, and the sites no task may open, in every browser (browser.rs settings). The
// side panel and the Mac's own Chrome, Firefox and Safari setup are Zero.app's.

// `order`: the paired extensions' keys, the default first; absent until the user picks one (job 3).
interface Kept {
  blocked: string[];
  dialogs: boolean;
  /** The browsers agents may only read in: never click, type or navigate (by id, as `browsers` rows). */
  lookOnly?: string[];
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
const extension = (d: Device) => d.kind === "extension";
const LOOK_HINT =
  "Agents read everything in the tabs you give them, links and tokens included, and can use it elsewhere. Look only stops them acting, not reading.";
// zerod couldn't read the settings file: every browser is Look only, and saving is refused (its words say why).
const ALL = "*";
const connected = (a: Attached) => a.connected !== false;

export function BrowsersSettings() {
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
  // Read again whenever zerod says its browsers changed: which are connected, and the settings, as zerod may turn a
  // browser's Look only on by itself (one paired again that kept it). A read refused is said and asked again then.
  useBrowsersRead(() => {
    zero.readKept<Kept>("browserSettings").then(
      (k) => {
        setKept(k);
        return setError(null);
      },
      (e) =>
        setError(`Zero couldn't read the browser settings: ${errorText(e)}`)
    );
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
      // Look only is saved per browser (saveLook): never the whole list from here.
      const { lookOnly: _, ...rest } = next;
      try {
        await zero.call("saveBrowserSettings", { browser: rest });
        setError(null);
      } catch (e) {
        setKept(kept);
        setError(`Zero couldn't save it: ${errorText(e)}`);
      }
    },
    [kept]
  );
  const saveOrder = useCallback((order: string[]) => save({ order }), [save]);
  // One browser's Look only, merged by zerod per id (saving the whole list could undo another device's change).
  const saveLook = useCallback(
    async (id: string, on: boolean) => {
      if (!kept) {
        return;
      }
      const was = kept;
      const look = new Set(kept.lookOnly ?? []);
      if (on) {
        look.add(id);
      } else {
        look.delete(id);
      }
      setKept({ ...kept, lookOnly: [...look] });
      try {
        const back = (await zero.call("saveBrowserSettings", {
          browser: { lookOnly: { [id]: on } },
        })) as Kept | undefined;
        if (back) {
          setKept(back);
        }
        setError(null);
      } catch (e) {
        setKept(was);
        setError(`Zero couldn't save it: ${errorText(e)}`);
      }
    },
    [kept]
  );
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
                    look={saveLook}
                    lookOnly={
                      !!(
                        k.lookOnly?.includes(d.key) || k.lookOnly?.includes(ALL)
                      )
                    }
                    order={saveOrder}
                    ordered={ordered}
                  />
                ))
              ) : (
                <EmptyState
                  detail={
                    inApp
                      ? "Add a Chrome from Zero on a computer for agents to work in."
                      : "Add a Chrome in Devices for agents to work in."
                  }
                  row
                  title="No browsers yet"
                />
              )}
            </Section>
            {/* The iPhone app can't install an extension. */}
            {inApp ? null : <ChromeExtension />}
            <Section title="Dialogs">
              <Row
                detail="Alerts and prompts answer at once; the agent is told."
                title="Replace pages' dialogs in agents' tabs"
              >
                <span className={`${tag} text-muted`}>Experimental</span>
                <Switch
                  label="Replace pages' dialogs in agents' tabs"
                  on={k.dialogs}
                  onChange={saveDialogs}
                />
              </Row>
            </Section>
            <BlockedSites save={saveBlocked} sites={k.blocked} />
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
  lookOnly,
  look,
  order,
}: {
  browser: Device;
  at: number;
  ordered: Device[];
  attached: Attached[];
  isDefault: boolean;
  lookOnly: boolean;
  look: (id: string, on: boolean) => void;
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
  const toggleLook = useCallback(
    () => look(d.key, !lookOnly),
    [look, d.key, lookOnly]
  );
  const items = (
    <>
      <DropdownMenuItem onClick={toggleLook}>
        <Icon name="eye" />
        {lookOnly ? "Let agents act" : "Look only"}
      </DropdownMenuItem>
      {!isDefault && (
        <DropdownMenuItem onClick={makeDefault}>
          <Icon name="circle-check" />
          Make default
        </DropdownMenuItem>
      )}
      {ordered.length > 1 && (
        <>
          <DropdownMenuItem disabled={at === 0} onClick={moveUp}>
            <Icon name="arrow-up" />
            Move up
          </DropdownMenuItem>
          <DropdownMenuItem
            disabled={at === ordered.length - 1}
            onClick={moveDown}
          >
            <Icon className="rotate-180" name="arrow-up" />
            Move down
          </DropdownMenuItem>
        </>
      )}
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
      {lookOnly ? (
        <span
          className="bg-well text-muted shrink-0 rounded-full px-2 py-0.5 text-xs font-medium"
          title={LOOK_HINT}
        >
          Look only
        </span>
      ) : null}
      {/* With two or more, which one new tasks use, and the order they're tried in: in each row's menu. */}
      {ordered.length > 1 && isDefault && (
        <span
          className={`${tag} text-muted shrink-0`}
          title="New tasks use it unless you pick another"
        >
          Default
        </span>
      )}
      <span
        aria-hidden
        className={`size-2 shrink-0 rounded-full ${on ? "bg-green" : "bg-ink/20"}`}
      />
      {
        <DropdownMenu>
          <DropdownMenuTrigger
            aria-label={`More for ${d.name}`}
            className={iconButton}
          >
            <Icon className="size-4" name="dots" />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">{items}</DropdownMenuContent>
        </DropdownMenu>
      }
    </Row>
  );
  // With one browser, nothing to order: no menu.
  return ordered.length > 1 ? <RowMenu items={items}>{row}</RowMenu> : row;
}

// The sites no task may open, in every browser: one a row, removed from its row, added from the last.
function BlockedSites({
  sites,
  save,
}: {
  sites: string[];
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
        <BlockedRow key={site} site={site} unblock={unblock} />
      ))}
      <li className="flex min-h-[60px] items-center px-2 md:min-h-[52px]">
        <form className="flex-1" onSubmit={add}>
          <input
            aria-invalid={wrong}
            aria-label="Add a site"
            autoComplete="off"
            className={`${field} aria-[invalid=true]:border-red w-full`}
            data-1p-ignore
            onChange={type}
            placeholder="Add a site, such as bank.com"
            spellCheck={false}
            title={wrongTip}
            value={adding}
          />
        </form>
      </li>
    </Section>
  );
}

function BlockedLine({
  site,
  unblock,
}: {
  site: string;
  unblock: (site: string) => void;
}) {
  const click = useCallback(() => unblock(site), [unblock, site]);
  // zerod couldn't read its settings file: every site is blocked, and nothing here can change it until it can.
  if (site === ALL) {
    return <Row title="Every site (settings file unreadable)" />;
  }
  return (
    <Row title={site}>
      <button
        aria-label={`Unblock ${site}`}
        className={iconButton}
        onClick={click}
        title="Unblock it"
        type="button"
      >
        <Icon className="size-4" name="xmark" />
      </button>
    </Row>
  );
}
const BlockedRow = memo(BlockedLine);

// zerod's own Chrome extension, as a file to load unpacked (extensionZip): its version, Download, and the
// steps to load and pair it. The extension's popup sends the user here when zerod has a newer one.
interface Zip {
  data: string;
  id: string;
  name: string;
  version: string;
}
// Read once a page load: the file is large, and Skullet draws the section twice (its sample, then the page).
let zipOnce: Promise<Zip> | null = null;
// Where Zero's install keeps Zero for Chrome on its Mac: a folder that never moves, updated in place.
const FOLDER = "~/.local/share/zero/chrome";

function ChromeExtension() {
  const status = useZero((s) => s.status);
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
  // On the Mac Zero runs on (its own page, not through the relay): the extension's fixed folder, which updates itself.
  // A Chrome on another machine still loads the download.
  const here = useZero((s) => !s.relayed);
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
          {here ? null : (
            <li>Download it with the button above, and unzip it.</li>
          )}
          <li>
            Open <span className={code}>chrome://extensions</span> and turn on
            Developer mode.
          </li>
          {here ? (
            <li>
              Click Load unpacked, and pick{" "}
              <span className={`${code} break-all`}>{FOLDER}</span> (in the
              picker, press ⌘⇧G and paste the path). Once only: it updates
              itself from there.
            </li>
          ) : (
            <li>Click Load unpacked, and pick the unzipped folder.</li>
          )}
          <li>
            Make sure its ID is{" "}
            <span className={`${code} break-all`}>
              {zip?.id ?? "jodbblimebolpomichflhefciboopife"}
            </span>
            .
          </li>
          <li>
            Pair it: open{" "}
            <Link className={`text-ink ${propertyLink}`} to="/settings/devices">
              Settings › Devices
            </Link>
            , click Add device, and Copy link under Add a browser extension.
            Paste the link in the extension's Pair page in Chrome.
          </li>
        </ol>
      </li>
    </Section>
  );
}

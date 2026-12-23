import { Link } from "@tanstack/react-router";
import {
  type ChangeEvent,
  type FormEvent,
  type MouseEvent,
  memo,
  type PointerEvent,
  type TouchEvent,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { inApp } from "../lib/app-shell";
import {
  defaultBrowser,
  dropped,
  firstOf,
  extensions as inOrder,
  landing,
  moved,
  shift,
  siteOf,
  sum,
} from "../lib/browsers";
import { copyWith } from "../lib/copy";
import { useBrowsersRead } from "../lib/on-browsers";
import type { Device } from "../lib/settings";
import { useShape } from "../lib/shape";
import { taskTo } from "../lib/task-url";
import { errorText, useZero, zero } from "../lib/zero";
import { EmptyState } from "./empty-state";
import { Frame, Row, Section, Switch } from "./settings";
import { RowMenu } from "./ui/context-menu";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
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
  field,
  ghost,
  iconButton,
  rowDetail,
  rowName,
  rowText,
  tag,
  wordLink,
} from "./ui/look";
import { Skeleton } from "./ui/skeleton";

// Settings › Browsers, as the Mac's: the Chromes agents use (the Zero extensions paired here), whether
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
// A task the user let act in a Look only browser (its card's Allow for this task), until it ends or is taken back.
interface Grant {
  session: string;
  task: string;
}
interface Attached {
  connected?: boolean;
  granted?: Grant[];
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
  "Agents read everything in the tabs you give them, links and tokens included, and can use it elsewhere. Look only stops them acting, not reading. Turning it on or off takes back the tasks you let act.";
// What a task let act in a Look only Chrome still can't do (zerod refuses browser_js and browser_upload under a grant).
const GRANT_LIMIT = "no scripts or uploads";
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
    () => zero.answered<Attached[]>("browsers") ?? []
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
      (b) => setAttached(b),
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
  // A task's grant taken back (zerod: the user's op alone): gone from its row at once, back with zerod's words if refused.
  const ungrant = useCallback(
    async (browser: string, session: string) => {
      const was = attached;
      setAttached(
        attached.map((a) =>
          a.id === browser
            ? { ...a, granted: a.granted?.filter((g) => g.session !== session) }
            : a
        )
      );
      try {
        await zero.call("saveBrowserSettings", {
          browser: { ungrant: { session, browser } },
        });
        setError(null);
      } catch (e) {
        setAttached(was);
        setError(`Zero couldn't take it back: ${errorText(e)}`);
      }
    },
    [attached]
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
              accessory={inApp ? null : <AddChrome />}
              title="Agents' Chromes"
            >
              {list.length ? (
                <Chromes
                  attached={attached}
                  kept={k}
                  list={list}
                  look={saveLook}
                  order={saveOrder}
                  ungrant={ungrant}
                />
              ) : (
                <EmptyState
                  detail={
                    inApp
                      ? "Add a Chrome from Zero on a computer for agents to work in."
                      : "Add a Chrome for agents to work in."
                  }
                  row
                  title="No Chromes yet"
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

// A drag under way: the row taken (`from`, at `y0`), the place it would land (`to`), how far it is from its own place
// (`dy`); `landing` once let go, as it glides into the place before the order is saved.
interface Drag {
  dy: number;
  from: number;
  key: string;
  landing?: boolean;
  to: number;
  y0: number;
}
const LAND_MS = 150;

// The Chromes in the order agents try them. A row's handle drags it to another place (mouse or finger), Use first
// takes it to the top, and its ⋯ menu's Move up and Move down do it from the keyboard.
function Chromes({
  list,
  kept: k,
  attached,
  look,
  order,
  ungrant,
}: {
  list: Device[];
  kept: Kept;
  attached: Attached[];
  look: (id: string, on: boolean) => void;
  order: (keys: string[]) => void;
  ungrant: (browser: string, session: string) => void;
}) {
  const ordered = inOrder(list, k.order);
  const first = defaultBrowser(
    ordered,
    k.order,
    attached.filter(connected).map((a) => a.id)
  )?.key;
  const [drag, setDrag] = useState<Drag | null>(null);
  // The rows' heights as the drag began, in their order.
  const heights = useRef<number[]>([]);
  // The row Use first moved, lit a moment.
  const [lit, setLit] = useState<string | null>(null);
  // Just after Use first, another row is under the pointer: its controls wait a moment, so a second click lands nowhere.
  const [settling, setSettling] = useState(false);
  useEffect(() => {
    if (!lit) {
      return;
    }
    const off = setTimeout(() => setLit(null), 2400);
    return () => clearTimeout(off);
  }, [lit]);
  useEffect(() => {
    if (!settling) {
      return;
    }
    const off = setTimeout(() => setSettling(false), 700);
    return () => clearTimeout(off);
  }, [settling]);
  // Let go: in its place once it's glided there, and the order saved if it moved.
  useEffect(() => {
    if (!drag?.landing) {
      return;
    }
    const off = setTimeout(() => {
      if (drag.to !== drag.from) {
        order(dropped(ordered, drag.from, drag.to));
      }
      setDrag(null);
    }, LAND_MS);
    return () => clearTimeout(off);
  }, [drag, order, ordered]);

  const putFirst = useCallback(
    (key: string, row: HTMLElement) => {
      order(firstOf(ordered, key));
      setLit(key);
      setSettling(true);
      // Its Use first is gone with the move: the focus goes with the row, to its ⋯.
      requestAnimationFrame(() =>
        row
          .querySelector<HTMLElement>("[data-more]")
          ?.focus({ preventScroll: true })
      );
    },
    [order, ordered]
  );
  const grab = useCallback(
    (key: string, e: PointerEvent<HTMLElement>) => {
      if (e.button !== 0 || drag) {
        return;
      }
      const rows =
        e.currentTarget
          .closest("ul")
          ?.querySelectorAll<HTMLElement>("[data-chrome]") ?? [];
      heights.current = [...rows].map((r) => r.getBoundingClientRect().height);
      const from = ordered.findIndex((d) => d.key === key);
      e.currentTarget.setPointerCapture(e.pointerId);
      setDrag({ key, from, to: from, y0: e.clientY, dy: 0 });
    },
    [drag, ordered]
  );
  const follow = useCallback(
    (e: PointerEvent<HTMLElement>) => {
      if (!drag || drag.landing) {
        return;
      }
      const h = heights.current;
      const above = sum(h.slice(0, drag.from));
      // Within the card: from its top to its bottom.
      const dy = Math.min(
        Math.max(e.clientY - drag.y0, -above),
        sum(h) - above - h[drag.from]
      );
      setDrag({ ...drag, dy, to: landing(h, drag.from, dy) });
    },
    [drag]
  );
  const letGo = useCallback(() => {
    if (!drag || drag.landing) {
      return;
    }
    setDrag({
      ...drag,
      dy: shift(heights.current, drag.from, drag.to, drag.from),
      landing: true,
    });
  }, [drag]);
  const cancel = useCallback(() => setDrag(null), []);

  return ordered.map((d, at) => {
    let offset: number | undefined;
    if (drag) {
      offset =
        at === drag.from && !drag.landing
          ? drag.dy
          : shift(heights.current, drag.from, drag.to, at);
    }
    return (
      <BrowserRow
        at={at}
        attached={attached}
        browser={d}
        cancel={cancel}
        follow={follow}
        grab={grab}
        held={drag?.key === d.key && !drag.landing}
        isFirst={first === d.key}
        key={d.key}
        letGo={letGo}
        lit={lit === d.key}
        look={look}
        lookOnly={!!(k.lookOnly?.includes(d.key) || k.lookOnly?.includes(ALL))}
        offset={offset}
        order={order}
        ordered={ordered}
        putFirst={putFirst}
        settling={settling}
        taken={drag?.key === d.key}
        ungrant={ungrant}
        unread={!!k.lookOnly?.includes(ALL)}
      />
    );
  });
}

// A Chrome: whether it's connected and new tasks use it; its handle, Use first and Look only in the open, its ⋯ (and
// the same items on right-click) to order it from the keyboard.
function BrowserRow({
  browser: d,
  at,
  ordered,
  attached,
  isFirst,
  lookOnly,
  unread,
  look,
  order,
  putFirst,
  lit,
  settling,
  offset,
  taken,
  held,
  grab,
  follow,
  letGo,
  cancel,
  ungrant,
}: {
  browser: Device;
  at: number;
  ordered: Device[];
  attached: Attached[];
  isFirst: boolean;
  lookOnly: boolean;
  unread: boolean;
  look: (id: string, on: boolean) => void;
  order: (keys: string[]) => void;
  putFirst: (key: string, row: HTMLElement) => void;
  lit: boolean;
  settling: boolean;
  /** How far the row is moved while a drag is under way (undefined: none is). */
  offset: number | undefined;
  /** The row dragged, `held` until let go. */
  taken: boolean;
  held: boolean;
  grab: (key: string, e: PointerEvent<HTMLElement>) => void;
  follow: (e: PointerEvent<HTMLElement>) => void;
  letGo: () => void;
  cancel: () => void;
  ungrant: (browser: string, session: string) => void;
}) {
  const seen = attached.find((a) => a.id === d.key);
  const on = seen && connected(seen) ? seen : undefined;
  const many = ordered.length > 1;
  const moveUp = useCallback(
    () => order(moved(ordered, d.key, -1)),
    [order, ordered, d.key]
  );
  const moveDown = useCallback(
    () => order(moved(ordered, d.key, 1)),
    [order, ordered, d.key]
  );
  const toggleLook = useCallback(
    (to: boolean) => look(d.key, to),
    [look, d.key]
  );
  const first = useCallback(
    (e: MouseEvent<HTMLButtonElement>) => {
      const row = e.currentTarget.closest("li");
      if (row) {
        putFirst(d.key, row);
      }
    },
    [putFirst, d.key]
  );
  const items = (
    <>
      <DropdownMenuItem disabled={at === 0} onClick={moveUp}>
        <Icon name="arrow-up" />
        Move up
      </DropdownMenuItem>
      <DropdownMenuItem disabled={at === ordered.length - 1} onClick={moveDown}>
        <Icon className="rotate-180" name="arrow-up" />
        Move down
      </DropdownMenuItem>
    </>
  );
  const line = (
    <li
      className={`flex min-h-[60px] scroll-mt-6 flex-wrap items-center gap-x-3 py-2 md:min-h-[52px] ${motionOf(taken, held, offset)} ${lit ? "lit" : ""}`}
      data-chrome={d.key}
      style={offset ? { transform: `translateY(${offset}px)` } : undefined}
    >
      {many ? (
        <Grip
          cancel={cancel}
          follow={follow}
          grab={grab}
          held={held}
          id={d.key}
          letGo={letGo}
        />
      ) : null}
      <span
        aria-hidden
        className={`size-2 shrink-0 rounded-full ${on ? "bg-green" : "bg-ink/20"}`}
      />
      <div className={rowText}>
        <span className="flex min-w-0 items-center gap-2">
          <span
            className={`${rowName} text-pretty max-md:wrap-anywhere md:truncate`}
          >
            {d.name}
          </span>
          {many && isFirst ? (
            <span
              className={`${tag} text-muted shrink-0`}
              title="New tasks use it unless you pick another"
            >
              Used first
            </span>
          ) : null}
        </span>
        <span
          className={`${rowDetail} leading-[18px] text-pretty md:leading-4`}
        >
          {on
            ? `Zero for Chrome · Connected${on.version ? ` · Zero ${on.version}` : ""}`
            : "Zero for Chrome · Not connected"}
        </span>
      </div>
      <div
        className={`flex shrink-0 items-center gap-3 max-md:basis-full max-md:pt-1 ${many ? "max-md:pl-14" : "max-md:pl-5"} ${settling ? "pointer-events-none" : ""}`}
      >
        {many && !isFirst ? (
          <button className={control} onClick={first} type="button">
            Use first
          </button>
        ) : null}
        <span
          className="text-muted flex items-center gap-2 text-[13px] max-md:ml-auto"
          title={
            unread
              ? "Zero couldn't read its settings file: every Chrome is Look only until it can."
              : LOOK_HINT
          }
        >
          Look only
          <Switch
            disabled={unread}
            label={`Look only for ${d.name}`}
            on={lookOnly}
            onChange={toggleLook}
          />
        </span>
        {many ? (
          <DropdownMenu>
            <DropdownMenuTrigger
              aria-label={`More for ${d.name}`}
              className={`${iconButton} -mr-2`}
              data-more
            >
              <Icon className="size-4" name="dots" />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">{items}</DropdownMenuContent>
          </DropdownMenu>
        ) : null}
      </div>
      {lookOnly ? (
        <Grants
          browser={d}
          granted={seen?.granted}
          many={many}
          ungrant={ungrant}
        />
      ) : null}
    </li>
  );
  // With one Chrome, nothing to order: no menu.
  return many ? <RowMenu items={items}>{line}</RowMenu> : line;
}

// The tasks the user let act in this Look only Chrome, under its row (zerod clears them as its switch turns).
function Grants({
  browser,
  granted,
  many,
  ungrant,
}: {
  browser: Device;
  granted: Grant[] | undefined;
  many: boolean;
  ungrant: (browser: string, session: string) => void;
}) {
  if (!granted?.length) {
    return null;
  }
  return (
    <ul
      aria-label={`Tasks let act in ${browser.name}`}
      className={`flex basis-full flex-col pb-1 ${many ? "pl-14 md:pl-12" : "pl-5"}`}
    >
      {granted.map((g) => (
        <GrantLine
          browser={browser.key}
          grant={g}
          key={g.session}
          ungrant={ungrant}
        />
      ))}
    </ul>
  );
}

// A task the user let act in this Look only Chrome: its name, to its task, and Take back.
function GrantLine({
  browser,
  grant,
  ungrant,
}: {
  browser: string;
  grant: Grant;
  ungrant: (browser: string, session: string) => void;
}) {
  const takeBack = useCallback(
    () => ungrant(browser, grant.session),
    [ungrant, browser, grant.session]
  );
  return (
    <li className="flex min-h-11 items-center gap-3 md:min-h-9">
      {/* What a grant leaves barred, as zerod's card says it: wrapped on a phone rather than cut. */}
      <span className="text-muted min-w-0 flex-1 py-1 text-[13px] text-pretty wrap-anywhere">
        Let act:{" "}
        <Link className={wordLink} {...taskTo(grant.session)}>
          {grant.task}
        </Link>
        {" · "}
        {GRANT_LIMIT}
      </span>
      <button
        aria-label={`Take back: ${grant.task}`}
        className={control}
        onClick={takeBack}
        type="button"
      >
        Take back
      </button>
    </li>
  );
}

// Taken: above the others, at the pointer; the others glide to make room, and the taken one into its place once let
// go. Before and after a drag, no glide: the order saved draws each row where it was.
const glide =
  "transition-transform duration-150 ease-out motion-reduce:transition-none";
function motionOf(taken: boolean, held: boolean, offset: number | undefined) {
  if (taken) {
    return `relative z-10 bg-raised shadow-float ${held ? "" : glide}`;
  }
  return offset === undefined ? "" : glide;
}

// A row's handle: pressed and moved (a mouse or a finger), it drags its row; the keyboard's way is the row's ⋯.
function Grip({
  id,
  held,
  grab,
  follow,
  letGo,
  cancel,
}: {
  id: string;
  held: boolean;
  grab: (key: string, e: PointerEvent<HTMLElement>) => void;
  follow: (e: PointerEvent<HTMLElement>) => void;
  letGo: () => void;
  cancel: () => void;
}) {
  const take = useCallback(
    (e: PointerEvent<HTMLElement>) => grab(id, e),
    [grab, id]
  );
  // The row menu's long press isn't the handle's: a finger on it drags.
  const keepTouch = useCallback(
    (e: TouchEvent<HTMLElement>) => e.stopPropagation(),
    []
  );
  return (
    <span
      aria-hidden
      className={`text-faint hover:text-muted -ml-2 flex h-11 w-8 shrink-0 touch-none items-center justify-center select-none md:h-8 md:w-6 ${held ? "cursor-grabbing" : "cursor-grab"}`}
      onLostPointerCapture={letGo}
      onPointerCancel={cancel}
      onPointerDown={take}
      onPointerMove={follow}
      onPointerUp={letGo}
      onTouchStart={keepTouch}
      title="Drag to change the order"
    >
      <Icon className="size-4 rotate-90" name="dots" />
    </span>
  );
}

// Add a Chrome: a link copied here, pasted in Zero for Chrome's Pair page in that Chrome. It links on this machine
// alone, and makes only a browser's own ops.
function AddChrome() {
  const [open, setOpen] = useState(false);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const show = useCallback(() => {
    setCopied(false);
    setError(null);
    setOpen(true);
  }, []);
  const copy = useCallback(async () => {
    setError(null);
    try {
      const { link } = await zero.extensionLink();
      await copyWith(navigator.clipboard, link, (said) => {
        throw new Error(said);
      });
      setCopied(true);
    } catch (e) {
      setError(errorText(e));
    }
  }, []);
  return (
    <>
      <button className={ghost} onClick={show} type="button">
        <Icon className="size-4" name="plus" />
        Add a Chrome
      </button>
      {open ? (
        <Dialog onOpenChange={setOpen} open>
          <DialogContent className="w-[min(440px,calc(100vw-2rem))]">
            <div className="flex flex-col gap-1.5">
              <DialogTitle>Add a Chrome</DialogTitle>
              <DialogDescription>
                Copy this link, then paste it in Zero for Chrome's Pair page in
                that Chrome. Without a relay, it pairs a Chrome on this machine
                only.
              </DialogDescription>
            </div>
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
            <DialogFooter>
              <DialogClose className={button}>Done</DialogClose>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      ) : null}
    </>
  );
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
      <li className="flex min-h-[52px] items-center py-3">
        <form className="flex-1" onSubmit={add}>
          <input
            aria-invalid={wrong}
            aria-label="Add a site"
            autoComplete="off"
            className={`${field} aria-[invalid=true]:border-red w-full`}
            data-1p-ignore
            onChange={type}
            placeholder="A site, like example.com"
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
          className={button}
          disabled={!zip}
          onClick={download}
          type="button"
        >
          <Icon className="size-4" name="download" />
          Download
        </button>
      </Row>
      <li className="border-t-0! pb-3">
        <ol className="text-faint flex list-decimal flex-col gap-1.5 pl-5 text-sm leading-5 text-pretty">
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
            Pair it: click Add a Chrome above, Copy link, and paste the link in
            the extension's Pair page in Chrome.
          </li>
        </ol>
      </li>
    </Section>
  );
}

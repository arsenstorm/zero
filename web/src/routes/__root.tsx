/// <reference types="vite/client" />

import {
  createRootRoute,
  HeadContent,
  Link,
  Outlet,
  Scripts,
  useRouter,
  useRouterState,
} from "@tanstack/react-router";
import {
  lazy,
  type ReactNode,
  Suspense,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { EmptyState, emptyAction } from "../components/empty-state";
import { InboxSidebar } from "../components/inbox-sidebar";
import { MacBand, TitleSlot, useBand } from "../components/mac-band";
import { SavedForLater } from "../components/notice";
import { PhoneBar } from "../components/phone-bar";
import { Rail } from "../components/rail";
import { SideColumn } from "../components/side-column";
import { Sidebar } from "../components/sidebar";
import { Splash } from "../components/splash";
import { TapReason } from "../components/tap-reason";
import { TerminalBand } from "../components/terminal-band";
import { PageMenu } from "../components/ui/context-menu";
import { laterIcons } from "../components/ui/icon";
import {
  SidebarHeader,
  SidebarProvider,
  SidebarTitle,
} from "../components/ui/sidebar";
import { skeletonsIn } from "../components/ui/skeleton";
import { TooltipProvider } from "../components/ui/tooltip";
import { UpdatePill } from "../components/update-pill";
import { GO_TO, inApp, useAppShell } from "../lib/app-shell";
import { closeDrawer, useDrawer } from "../lib/drawer";
import { focusFell } from "../lib/keyboard";
import { keys, pressed } from "../lib/keys";
import { useNotifications } from "../lib/notify";
import { rereadView } from "../lib/order";
import { Places } from "../lib/places";
import { cameOn } from "../lib/relabel";
import { ADDING, LATER } from "../lib/remote";
import { useNarrow } from "../lib/stack";
import { forgetCodes } from "../lib/task-path";
import { useTips } from "../lib/tips-start";
import { useZero, zero } from "../lib/zero";
import css from "../styles.css?url";

const BUILD: string | undefined = import.meta.env.VITE_ZERO_BUILD;

export const Route = createRootRoute({
  head: () => ({
    meta: [
      { charSet: "utf-8" },
      {
        name: "viewport",
        content: "width=device-width, initial-scale=1, viewport-fit=cover",
      },
      { name: "color-scheme", content: "light dark" },
      // iOS underlines what it takes for an e-mail, a phone number, an address or a date in plain text (the account
      // page's "Signed in" and its e-mail): none of it is a link here.
      {
        name: "format-detection",
        content: "telephone=no, email=no, address=no, date=no",
      },
      { title: "Zero" },
      // The build's commit (apps/console/build.sh) in the first load: deploy-console.yml's check finds it there.
      ...(BUILD ? [{ name: "zero-build", content: BUILD }] : []),
    ],
    links: [{ rel: "stylesheet", href: css }],
  }),
  // The icons home's first screen doesn't draw come as the app starts; any other page waits for them, so none comes late.
  loader: ({ location }) =>
    location.pathname === "/" ? undefined : laterIcons,
  shellComponent: Shell,
  component: Root,
  notFoundComponent: NoPage,
});

// An address no page has (a link mistyped, a page since removed): said in the page's place, with the way on.
function NoPage() {
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="No such page" />
      <EmptyState
        detail="Nothing in Zero is at this address."
        title="No such page"
      >
        <Link className={emptyAction} to="/">
          Go to the tasks
        </Link>
      </EmptyState>
    </div>
  );
}

function Shell({ children }: { children: ReactNode }) {
  return (
    // data-theme is public/theme.js's, set before React hydrates.
    <html lang="en" suppressHydrationWarning>
      <head>
        {/* First: public/guard.js hears a file of the page's own that fails to load, from here on. */}
        {/* biome-ignore lint/performance/noSyncScripts: runs before the first paint, so a missing file never leaves a blank page; inline, the console's script policy refuses it (allowed by the user, 2026-12-04) */}
        <script src="/guard.js" />
        {/* biome-ignore lint/performance/noSyncScripts: sets the theme before the first paint, so a reload never flashes; inline, the console's script policy refuses it (allowed by the user, 2026-12-04) */}
        <script src="/theme.js" />
        <HeadContent />
      </head>
      <body className="mac:selection:bg-(--selection)">
        {children}
        {/* Prerendered: the first paint, until the first data is in. */}
        <Splash />
        <Scripts />
      </body>
    </html>
  );
}

// Zero's own menu on a right-click anywhere, the pairing and account pages too (ui/context-menu.tsx).
function Root() {
  return (
    <PageMenu>
      <App />
    </PageMenu>
  );
}

// The pairing page's code comes only to a browser that isn't paired, under the splash as it fades.
const Pairing = lazy(() =>
  import("../components/pairing").then((m) => ({ default: m.Pairing }))
);

// Go to (⌘K): its code read at idle with the pages' (App), else on the first ask.
const goToCode = () => import("../components/go-to");
const GoToPalette = lazy(goToCode);

// ⌘K (Ctrl+K) anywhere but where it means something already: a field that handles it itself (the pad editor's link)
// has taken it by then. Zero for Mac's View › Go To opens it always (lib/mac-only.ts).
function GoTo() {
  const [open, setOpen] = useState(false);
  const close = useCallback(() => setOpen(false), []);
  useEffect(() => {
    const show = () => setOpen(true);
    const key = (e: KeyboardEvent) => {
      if (!e.defaultPrevented && pressed(e, keys.goTo.chord)) {
        e.preventDefault();
        show();
      }
    };
    addEventListener("keydown", key);
    addEventListener(GO_TO, show);
    return () => {
      removeEventListener("keydown", key);
      removeEventListener(GO_TO, show);
    };
  }, []);
  return open ? (
    <Suspense fallback={null}>
      <GoToPalette onClose={close} />
    </Suspense>
  ) : null;
}

// The Add screen for a machine this tab just paired with by a link (components/add-machine.tsx): its code only then.
// Read once the link is up: the pairing (lib/remote.ts relayPaired) marks the tab as zero.connect takes the link.
const AddMachine = lazy(() => import("../components/add-machine"));

// The iPhone app's Share to Zero sheet: its code only in the app.
const ShareSheet = lazy(() => import("../components/share-sheet"));

// Settings' sidebar comes with its page's code, not in the first load: until it's here, the
// sidebar's frame and title hold its place.
const SettingsSidebar = lazy(() =>
  import("../components/settings").then((m) => ({ default: m.SettingsSidebar }))
);
function SidebarFrame({ title }: { title: string }) {
  return (
    <SideColumn label={title}>
      <SidebarHeader>
        <SidebarTitle>{title}</SidebarTitle>
      </SidebarHeader>
    </SideColumn>
  );
}

// Tab starts from the page: its start set at the page, the focus left on the body as it was (keys that act on the
// page from the body, as Return in a rewind, go on working).
function toPage() {
  const page = document.querySelector<HTMLElement>("#page");
  page?.focus({ preventScroll: true });
  page?.blur();
}

// Once a page load, the link up and the first screen drawn: the linked Macs the signed-in account hasn't got are
// attached (lib/account.ts attachOnLoad), so each can take a shared sign-in's lease. Its code read only then.
let attached = false;
function useAttachLinked() {
  const ready = useZero((s) => s.status === "ready");
  useEffect(() => {
    if (!ready || attached) {
      return;
    }
    // A link that drops within the 3 s tries again on the next one.
    const later = setTimeout(() => {
      attached = true;
      import("../lib/account").then((a) => a.attachOnLoad());
      // Machines an Add couldn't reach: linked now, if both are connected.
      if (localStorage.getItem(LATER)) {
        import("../components/add-machine").then((a) => a.laterOnLoad());
      }
    }, 3000);
    return () => clearTimeout(later);
  }, [ready]);
}

// The page in on a machine, maybe another linked one than before (failover, or a reload after it): what it keeps by
// task id rewritten to that machine's ids (lib/relabel.ts), the opened rows read again, and the page open taken to its
// task's address there.
function useMoved() {
  const on = useZero((s) => s.on);
  const router = useRouter();
  useEffect(() => {
    if (!on) {
      return;
    }
    const { path, relabeled } = cameOn(
      localStorage,
      sessionStorage,
      on,
      location.pathname
    );
    // Codes resolved there name their tasks by that machine's ids.
    forgetCodes();
    if (relabeled) {
      rereadView();
    }
    if (path !== location.pathname) {
      router.history.replace(path + location.search + location.hash);
    }
  }, [on, router]);
}

function App() {
  const status = useZero((s) => s.status);
  // Drawn only once mounted: hydrating the shell prerendered at "/", the router's hooks kept that path on a deep link.
  // And once Skullet is in (ui/skeleton.tsx), under the splash, which waits for it too; zerod's link comes up meanwhile.
  const [mounted, setMounted] = useState(false);
  const router = useRouter();
  useNotifications();
  useAppShell();
  useTips();
  useMoved();
  useAttachLinked();
  // Zero for Mac's band and the slot in it where the page's title bar draws (components/mac-band.tsx).
  const band = useBand();
  const [slot, setSlot] = useState<HTMLElement | null>(null);
  const inbox = useRouterState({
    select: (s) => s.location.pathname.startsWith("/inbox"),
  });
  const settings = useRouterState({
    select: (s) => s.location.pathname.startsWith("/settings"),
  });
  // The account's own page needs no Mac: a confirm or reset link opens it in a browser that has never paired. Nor does
  // /diag, which checks a browser that can't pair, nor /link, which pairs it by zero login's code.
  const account = useRouterState({
    select: (s) => ["/account", "/diag", "/link"].includes(s.location.pathname),
  });
  const home = useRouterState({ select: (s) => s.location.pathname === "/" });
  const narrow = useNarrow();
  const drawer = useDrawer();
  useEffect(() => {
    zero.connect();
    let gone = false;
    skeletonsIn.then(() => !gone && setMounted(true));
    return () => {
      gone = true;
    };
  }, []);
  // Every page's code once the first screen is in and the page is idle, so no click waits for a file: zerod serves
  // them uncached, and over the relay one is a round trip with the old page held. Not in the first load's budget.
  // The lists the rail's pages open on as well: kept from then on (their events read them again), so Later,
  // Scratchpads and Loops draw them at once, not a skeleton for a round trip.
  const ready = status === "ready";
  // Kept once seen: the screen takes the mark off as it adds, and stays until it is closed.
  const [adding, setAdding] = useState(false);
  useEffect(() => {
    if (ready && sessionStorage.getItem(ADDING)) {
      setAdding(true);
    }
  }, [ready]);
  useEffect(() => {
    if (!ready) {
      return;
    }
    (window.requestIdleCallback ?? ((run: () => void) => setTimeout(run, 1)))(
      () => {
        for (const route of Object.values(router.routesById)) {
          router.loadRouteChunk(route)?.catch(() => undefined);
        }
        goToCode().catch(() => undefined);
        for (const read of [zero.laterList, zero.padsList, zero.loopsList]) {
          read().catch(() => undefined);
        }
      }
    );
  }, [ready, router]);
  // The drawer closes as a page opens, and on Escape.
  useEffect(() => {
    const away = router.subscribe("onBeforeNavigate", closeDrawer);
    const esc = (e: KeyboardEvent) => e.key === "Escape" && closeDrawer();
    addEventListener("keydown", esc);
    return () => {
      away();
      removeEventListener("keydown", esc);
    };
  }, [router]);
  // One screen pixel in CSS pixels (0.8 at 125% zoom, 0.5 on a 2x screen), for what must sit on the screen's grid.
  useEffect(() => {
    const set = () =>
      document.documentElement.style.setProperty(
        "--dpx",
        `${1 / devicePixelRatio}px`
      );
    set();
    addEventListener("resize", set);
    return () => removeEventListener("resize", set);
  }, []);
  // The focus fallen off the page (the button that opened a dialog went with its page, a row was deleted): Tab goes on
  // from the page, not from the rail again. As a page comes, and as a dialog or a menu is taken out of the document.
  // Only once something on the page has had the focus: a page just loaded starts at its first stop, the skip link.
  const held = useRef<boolean>(false);
  useEffect(() => {
    const had = () => {
      held.current = true;
    };
    document.addEventListener("focusin", had);
    return () => document.removeEventListener("focusin", had);
  }, []);
  useEffect(() => {
    const land = () =>
      setTimeout(() => held.current && focusFell(document) && toPage(), 100);
    let timer: ReturnType<typeof setTimeout> | undefined;
    const came = router.subscribe("onResolved", (e) => {
      if (e.pathChanged) {
        timer = land();
      }
    });
    const closed = new MutationObserver(
      (changes) => changes.some((c) => c.removedNodes.length) && land()
    );
    closed.observe(document.body, { childList: true });
    return () => {
      clearTimeout(timer);
      came();
      return closed.disconnect();
    };
  }, [router]);
  if (!mounted) {
    return null;
  }
  if (account) {
    return <Outlet />;
  }
  if (status === "pairing") {
    return (
      <Suspense fallback={null}>
        <Pairing />
      </Suspense>
    );
  }
  // The sidebar for where the page is: Settings', the Inbox's, else the tasks'. A phone has the tasks' on every page,
  // as a drawer over it (lib/drawer.ts).
  let side = <Sidebar />;
  if (settings && !narrow) {
    side = (
      <Suspense fallback={<SidebarFrame title="Settings" />}>
        <SettingsSidebar />
      </Suspense>
    );
  } else if (inbox && !narrow) {
    side = <InboxSidebar />;
  }
  return (
    <TooltipProvider>
      <TitleSlot.Provider value={band ? slot : null}>
        {/* On a wider screen, one flat surface: the outer rail, the sidebar and the page side by side, hairlines between
          them; in Zero for Mac right under its band. The Inbox and Settings have sidebars of their own. */}
        {/* A phone on its side: clear of the notch and the corners at either end. */}
        <SidebarProvider className="group/app flex h-dvh pr-[env(safe-area-inset-right)] pl-[env(safe-area-inset-left)]">
          {/* The first Tab stop, seen only while focused: past the rail and the sidebar (some twenty stops) to the page. */}
          <button
            className="bg-knob text-on-knob shadow-float sr-only rounded-lg text-sm font-medium focus-visible:not-sr-only focus-visible:fixed focus-visible:top-2 focus-visible:left-2 focus-visible:z-50 focus-visible:px-3 focus-visible:py-1.5 max-md:hidden"
            onClick={toPage}
            type="button"
          >
            Skip to the page
          </button>
          {band ? (
            <Suspense fallback={null}>
              <MacBand slot={setSlot} />
            </Suspense>
          ) : null}
          <Rail />
          <Places />
          <div className="relative flex min-w-0 flex-1 md:overflow-hidden">
            {side}
            {/* The drawer's wash: a tap on the page beside it closes it. */}
            <button
              aria-hidden={!drawer}
              aria-label="Close the sidebar"
              className={`bg-wash fixed inset-0 z-40 transition-opacity duration-300 md:hidden ${drawer ? "" : "pointer-events-none opacity-0"}`}
              onClick={closeDrawer}
              tabIndex={-1}
              type="button"
            />
            <main
              className="bg-page relative min-w-0 flex-1 outline-none"
              id="page"
              tabIndex={-1}
            >
              <Outlet />
            </main>
          </div>
        </SidebarProvider>
        {/* Above the list's pills (52 px, 16 from the foot). On a wider screen home draws its own (NewTask); any other
          page a task was saved from (its row's menu) has it at its foot. */}
        {/* A phone's list: between its foot's two pills (New task ends 148 px in, the other starts 113 from the right).
          ponytail: under 350 px wide it touches them; place it over the pills if such a phone matters. */}
        {home && (
          <UpdatePill className="fixed bottom-[calc(28px+env(safe-area-inset-bottom))] left-[calc(50%+18px)] -translate-x-1/2 md:hidden" />
        )}
        <SavedForLater
          className={`fixed bottom-[calc(80px+env(safe-area-inset-bottom))] left-1/2 z-40 -translate-x-1/2 md:bottom-6 ${home ? "md:hidden" : ""}`}
        />
        <TapReason />
        {adding ? (
          <Suspense fallback={null}>
            <AddMachine />
          </Suspense>
        ) : null}
        <TerminalBand />
        <GoTo />
        {inApp ? (
          <Suspense fallback={null}>
            <ShareSheet />
          </Suspense>
        ) : null}
      </TitleSlot.Provider>
    </TooltipProvider>
  );
}

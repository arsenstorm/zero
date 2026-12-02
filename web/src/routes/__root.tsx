/// <reference types="vite/client" />
import { createRootRoute, HeadContent, Outlet, Scripts, useRouter, useRouterState } from "@tanstack/react-router";
import { type ReactNode, useEffect, useState } from "react";
import { InboxSidebar } from "../components/InboxSidebar";
import { LoopsSidebar } from "../components/Loops";
import { SavedForLater } from "../components/Notice";
import { PadsSidebar } from "../components/Pads";
import { Pairing } from "../components/Pairing";
import { Rail } from "../components/Rail";
import { SettingsSidebar } from "../components/Settings";
import { Sidebar } from "../components/Sidebar";
import { Splash } from "../components/Splash";
import { PageMenu } from "../components/ui/context-menu";
import { SidebarProvider } from "../components/ui/sidebar";
import { TooltipProvider } from "../components/ui/tooltip";
import { useNotifications } from "../lib/notify";
import { useZero, zero } from "../lib/zero";
import css from "../styles.css?url";

export const Route = createRootRoute({
  head: () => ({
    meta: [
      { charSet: "utf-8" },
      { name: "viewport", content: "width=device-width, initial-scale=1, viewport-fit=cover" },
      { name: "color-scheme", content: "light dark" },
      { title: "Zero" },
    ],
    links: [{ rel: "stylesheet", href: css }],
  }),
  shellComponent: Shell,
  component: Root,
});

function Shell({ children }: { children: ReactNode }) {
  return (
    // data-theme is public/theme.js's, set before React hydrates.
    <html lang="en" suppressHydrationWarning>
      <head>
        <script src="/theme.js" />
        <HeadContent />
      </head>
      <body>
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

function App() {
  const status = useZero((s) => s.status);
  // Drawn only once mounted: hydrating the shell prerendered at "/", the router's hooks kept that path on a deep link.
  const [mounted, setMounted] = useState(false);
  const router = useRouter();
  useNotifications();
  const inbox = useRouterState({ select: (s) => s.location.pathname.startsWith("/inbox") });
  const settings = useRouterState({ select: (s) => s.location.pathname.startsWith("/settings") });
  const pads = useRouterState({ select: (s) => s.location.pathname.startsWith("/pads") });
  const loops = useRouterState({ select: (s) => s.location.pathname.startsWith("/loops") });
  // The account's own page needs no Mac: a confirm or reset link opens it in a browser that has never paired.
  const account = useRouterState({ select: (s) => s.location.pathname === "/account" });
  useEffect(() => {
    setMounted(true);
    zero.connect();
    // New task's code ahead of the click, so its page is there at once (NewTask carries words typed before it is).
    router.preloadRoute({ to: "/new" }).catch(() => {});
  }, [router]);
  if (!mounted) return null;
  if (account) return <Outlet />;
  if (status === "pairing") return <Pairing />;
  // On a phone one pane at a time: the list at home (its page marks itself `data-home`), else the page open.
  return (
    <TooltipProvider>
      {/* On a wider screen, the Mac's window: the outer rail, then the sidebar and the page in one card under a 38 px
          strip (a task's title shows there, PhoneBar), 4 px from the other edges. The Inbox, Settings, Scratchpads and Loops have sidebars of their own. */}
      <SidebarProvider className="group/app flex h-dvh md:pr-1 md:pb-1">
        <Rail />
        <div className="flex min-w-0 flex-1 md:mt-[38px] md:overflow-hidden md:rounded-xl md:border md:border-stroke">
          {settings ? <SettingsSidebar /> : inbox ? <InboxSidebar /> : pads ? <PadsSidebar /> : loops ? <LoopsSidebar /> : <Sidebar />}
          <main className="min-w-0 flex-1 bg-page max-md:group-has-[[data-home]]/app:hidden">
            <Outlet />
          </main>
        </div>
      </SidebarProvider>
      {/* Above the list's Settings row (44 px, 8 from the foot). */}
      <SavedForLater className="fixed bottom-[calc(60px+env(safe-area-inset-bottom))] left-1/2 z-40 -translate-x-1/2 md:hidden" />
    </TooltipProvider>
  );
}

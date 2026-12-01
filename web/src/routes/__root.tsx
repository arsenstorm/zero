/// <reference types="vite/client" />
import { createRootRoute, HeadContent, Outlet, Scripts, useRouter, useRouterState } from "@tanstack/react-router";
import { type ReactNode, useEffect, useState } from "react";
import { InboxSidebar } from "../components/InboxSidebar";
import { Pairing } from "../components/Pairing";
import { Rail } from "../components/Rail";
import { SettingsSidebar } from "../components/Settings";
import { Sidebar } from "../components/Sidebar";
import { SidebarProvider, SidebarTrigger } from "../components/ui/sidebar";
import { TooltipProvider } from "../components/ui/tooltip";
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
  component: App,
});

function Shell({ children }: { children: ReactNode }) {
  return (
    <html lang="en">
      <head>
        <HeadContent />
      </head>
      <body>
        {children}
        <Scripts />
      </body>
    </html>
  );
}

function App() {
  const status = useZero((s) => s.status);
  // Drawn only once mounted: hydrating the shell prerendered at "/", the router's hooks kept that path on a deep link.
  const [mounted, setMounted] = useState(false);
  const router = useRouter();
  const inbox = useRouterState({ select: (s) => s.location.pathname.startsWith("/inbox") });
  const settings = useRouterState({ select: (s) => s.location.pathname.startsWith("/settings") });
  useEffect(() => {
    setMounted(true);
    zero.connect();
    // New task's code ahead of the click, so its page is there at once (NewTask carries words typed before it is).
    router.preloadRoute({ to: "/new" }).catch(() => {});
  }, [router]);
  if (!mounted) return null;
  if (status === "pairing") return <Pairing />;
  // On a phone one pane at a time: the list at home (its page marks itself `data-home`), else the page open.
  return (
    <TooltipProvider>
      {/* On a wider screen, the Mac's window: the outer rail, then the sidebar and the page in one card under a 38 px
          strip (a task's title shows there, PhoneBar), 4 px from the other edges. The Inbox and Settings have sidebars of their own. */}
      <SidebarProvider className="group/app flex h-dvh md:pr-1 md:pb-1">
        <Rail />
        {/* In the strip, at the card's left: the sidebar's trigger, as Codex's title bar has it. */}
        <SidebarTrigger className="fixed top-[5px] left-[54px] z-30 max-md:hidden" />
        <div className="flex min-w-0 flex-1 md:mt-[38px] md:overflow-hidden md:rounded-xl md:border md:border-stroke">
          {settings ? <SettingsSidebar /> : inbox ? <InboxSidebar /> : <Sidebar />}
          <main className="min-w-0 flex-1 bg-page max-md:group-has-[[data-home]]/app:hidden">
            <Outlet />
          </main>
        </div>
      </SidebarProvider>
    </TooltipProvider>
  );
}

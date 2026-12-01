/// <reference types="vite/client" />
import { createRootRoute, HeadContent, Outlet, Scripts, useRouter } from "@tanstack/react-router";
import { type ReactNode, useEffect, useState } from "react";
import { Pairing } from "../components/Pairing";
import { Sidebar } from "../components/Sidebar";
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
      <div className="group/app flex h-dvh">
        <Sidebar />
        <main className="min-w-0 flex-1 bg-page md:my-2 md:mr-2 md:rounded-xl md:shadow-card max-md:group-has-[[data-home]]/app:hidden">
          <Outlet />
        </main>
      </div>
    </TooltipProvider>
  );
}

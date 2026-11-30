/// <reference types="vite/client" />
import { createRootRoute, HeadContent, Outlet, Scripts, useRouterState } from "@tanstack/react-router";
import { type ReactNode, useEffect } from "react";
import { Pairing } from "../components/Pairing";
import { Sidebar } from "../components/Sidebar";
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
  const path = useRouterState({ select: (s) => s.location.pathname });
  useEffect(() => zero.connect(), []);
  if (status === "pairing") return <Pairing />;
  // On a phone one pane at a time: the list at home, the page once a task or New task is open.
  const page = path === "/" ? "home" : "page";
  return (
    <div data-page={page} className="group/app flex h-dvh">
      <Sidebar />
      <main className="min-w-0 flex-1 bg-page md:my-2 md:mr-2 md:rounded-xl md:shadow-card max-md:group-data-[page=home]/app:hidden">
        <Outlet />
      </main>
    </div>
  );
}

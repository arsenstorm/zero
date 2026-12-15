import { createRouter, type ErrorComponentProps } from "@tanstack/react-router";
import { useCallback } from "react";
import { EmptyState, emptyAction } from "./components/empty-state";
import { PhoneBar } from "./components/phone-bar";
import { stackSlide } from "./lib/stack";
import { routeTree } from "./routeTree.gen";

// A page that threw: said in the page's own place, the bar and the list still there, with the one way on.
function Broken({ error }: ErrorComponentProps) {
  const reload = useCallback(
    () =>
      window.zeroGuard?.missing(
        error instanceof Error ? error.message : String(error)
      )
        ? window.zeroGuard.reload()
        : location.reload(),
    [error]
  );
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="Something went wrong" />
      <EmptyState
        detail={error instanceof Error ? error.message : String(error)}
        role="alert"
        title="This page couldn't be shown"
      >
        {/* A file gone: the reload that reads past the cache (a cached copy of a missing file would come back). */}
        <button className={emptyAction} onClick={reload} type="button">
          Reload
        </button>
      </EmptyState>
    </div>
  );
}

export function getRouter() {
  return createRouter({
    routeTree,
    scrollRestoration: false,
    // A link's page code (and the root's loader) from the moment the pointer rests on it or it takes the focus, in
    // case the click comes before the idle load (__root.tsx) has it.
    defaultPreload: "intent",
    // Another machine's task, `<id>@<machine>`, keeps its @ in its address (lib/task-path.ts).
    pathParamsAllowedCharacters: ["@"],
    defaultErrorComponent: Broken,
    // In the iPhone app, a page slides in over its list and back out (lib/stack.ts); elsewhere none.
    defaultViewTransition: stackSlide(),
  });
}

// A page's code gone from the server (a new version published since this one loaded) is public/guard.js's: it reads
// the page again past the cache and reloads once, then draws a plain page.
declare global {
  interface Window {
    zeroGuard?: { missing: (message: string) => boolean; reload: () => void };
  }
}

declare module "@tanstack/react-router" {
  interface Register {
    router: ReturnType<typeof getRouter>;
  }
}

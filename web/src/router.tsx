import { createRouter, type ErrorComponentProps } from "@tanstack/react-router";
import { PhoneBar } from "./components/PhoneBar";
import { primary } from "./components/ui/look";
import { routeTree } from "./routeTree.gen";

// A page that threw: said in the page's own place, the bar and the list still there, with the one way on.
function Broken({ error }: ErrorComponentProps) {
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="Something went wrong" />
      <div role="alert" className="flex flex-1 flex-col items-center justify-center gap-3 px-6 pb-16 text-center">
        <div className="flex flex-col items-center gap-0.5">
          <h2 className="text-[15px] font-medium md:text-sm">This page couldn't be shown</h2>
          <p className="max-w-[320px] text-[13px] text-pretty wrap-anywhere text-muted">{error instanceof Error ? error.message : String(error)}</p>
        </div>
        <button type="button" onClick={() => location.reload()} className={primary}>
          Reload
        </button>
      </div>
    </div>
  );
}

export function getRouter() {
  return createRouter({ routeTree, scrollRestoration: false, defaultPreload: false, defaultErrorComponent: Broken });
}

// A page's code gone from the server (a new version published since this one loaded): load the new one, once.
if (typeof window !== "undefined")
  addEventListener("vite:preloadError", () => {
    // Not twice in a row: a page that is truly gone would reload for ever.
    if (Date.now() - Number(sessionStorage.getItem("zero.reloaded")) < 10_000) return;
    sessionStorage.setItem("zero.reloaded", String(Date.now()));
    location.reload();
  });

declare module "@tanstack/react-router" {
  interface Register {
    router: ReturnType<typeof getRouter>;
  }
}

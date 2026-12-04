// The page's guard against its own files going missing (a new build published while this one is open, or an old page
// kept by a cache): a script, the stylesheet or a lazy chunk that fails to load never leaves a blank page. The first
// failure reads the page and the failed files again past the cache, then reloads once; one more within a minute draws a
// plain page with the words, what tripped it (small, grey) and a Reload button. It trips only on a file of the page's own
// that is really gone (read again: not found, or answered with HTML); any other error is the app's to show. A classic script with a stable name, loaded before everything: it
// needs no chunk, and the console's CSP takes it (no inline script, no style attribute: styles are set from here).
// At the script's top, so made once; named for the page, as a classic script's names are shared with theme.js.
const GUARD_MISSING =
  /dynamically imported module|module script|Importing a module script failed|Unable to preload CSS/iu;
const GUARD_URL = /https?:\/\/\S+/gu;
// The console's hosts, whose /refresh drops the site's cached files.
const GUARD_CONSOLE = /(?:^|\.)withzero\.dev$/u;
(() => {
  const KEY = "zero.guard";
  const AGAIN = 60_000;
  const last = () => {
    try {
      return Number(sessionStorage.getItem(KEY)) || 0;
    } catch {
      return 0;
    }
  };
  // False where the browser keeps nothing: no reload then, or it could go on for ever.
  const mark = () => {
    try {
      sessionStorage.setItem(KEY, String(Date.now()));
      return sessionStorage.getItem(KEY) !== null;
    } catch {
      return false;
    }
  };
  // One of this page's own built files (/assets/…), as an absolute address; else null.
  const asset = (address) => {
    try {
      const url = new URL(String(address), location.href);
      return url.origin === location.origin &&
        url.pathname.startsWith("/assets/")
        ? url.href
        : null;
    } catch {
      return null;
    }
  };
  // A reload past every cache, never a loop: the console's /refresh drops the site's cached files (Clear-Site-Data,
  // never storage) and sends back to the page; elsewhere (zerod's own page) the page asked with a query no cache has.
  const fresh = () => {
    if (GUARD_CONSOLE.test(location.hostname)) {
      location.replace("/refresh");
      return;
    }
    location.replace(
      `${location.pathname}?fresh=${Date.now()}${location.hash}`
    );
  };
  // Whether one of the page's own files is really gone: read again past the cache, not found or answered as HTML (a
  // missing file served as the app's page). A read that fails (offline) doesn't say it's gone.
  const gone = (file) =>
    fetch(file, { cache: "reload" }).then(
      (answer) =>
        !answer?.ok ||
        String(answer.headers?.get?.("content-type") ?? "").includes("html"),
      () => false
    );

  let handled = false;
  // `kind`: what tripped it, said on the plain page (no page text, only the kind and the file's path).
  function failed(files, kind) {
    if (handled || files.length === 0) {
      return;
    }
    handled = true;
    Promise.all(files.map(gone)).then((answers) => {
      const missing = files.filter((_, n) => answers[n]);
      // Not gone: another error, the app's own to show; the guard stays out of it.
      if (missing.length === 0) {
        handled = false;
        return;
      }
      if (Date.now() - last() < AGAIN || !mark()) {
        return plain(missing, kind);
      }
      fresh();
    });
  }

  // The plain page: over everything, put back if the app's own drawing takes it away.
  function plain(files, kind) {
    const dark = document.documentElement.dataset.theme === "dark";
    const set = (element, style) => Object.assign(element.style, style);
    const page = document.createElement("div");
    page.setAttribute("role", "alert");
    set(page, {
      position: "fixed",
      inset: "0",
      zIndex: "2147483647",
      display: "flex",
      flexDirection: "column",
      alignItems: "center",
      justifyContent: "center",
      gap: "12px",
      padding: "24px",
      textAlign: "center",
      font: "15px/1.5 system-ui, sans-serif",
      background: dark ? "#161616" : "#f4f4f4",
      color: dark ? "#ededed" : "#1a1a1a",
    });
    const title = document.createElement("h1");
    title.textContent = "Zero couldn't load this page";
    set(title, { font: "600 17px/1.4 system-ui, sans-serif", margin: "0" });
    const words = document.createElement("p");
    words.textContent =
      "A new version of Zero was published, and this page's files are gone. Reload to get the new version. What you typed in a task is kept.";
    set(words, { margin: "0", maxWidth: "360px", opacity: "0.7" });
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = "Reload";
    set(button, {
      font: "500 15px/1 system-ui, sans-serif",
      height: "44px",
      padding: "0 18px",
      border: "0",
      borderRadius: "10px",
      cursor: "pointer",
      background: dark ? "#ededed" : "#1a1a1a",
      color: dark ? "#161616" : "#ffffff",
    });
    // What tripped it, for the user to pass on: the kind and the file's path, nothing of the page.
    const detail = document.createElement("p");
    const path = (file) => {
      try {
        return new URL(file).pathname;
      } catch {
        return String(file);
      }
    };
    detail.textContent = `${kind}: ${files.map(path).join(", ")}`;
    set(detail, {
      margin: "0",
      maxWidth: "360px",
      font: "12px/1.4 ui-monospace, monospace",
      opacity: "0.45",
      overflowWrap: "anywhere",
    });
    // The user's Reload starts afresh: the guard's mark goes, so this is never a loop of plain pages.
    button.addEventListener("click", () => {
      button.disabled = true;
      button.textContent = "Reloading…";
      try {
        sessionStorage.removeItem(KEY);
      } catch {
        // Nothing kept: nothing to clear.
      }
      fresh();
    });
    page.append(title, words, button, detail);
    const show = () =>
      page.isConnected || document.documentElement.append(page);
    show();
    try {
      new MutationObserver(show).observe(document.documentElement, {
        childList: true,
      });
    } catch {
      // No observer here: the page is shown once, as it is.
    }
    button.focus();
  }

  const named = (message) =>
    (String(message).match(GUARD_URL) ?? []).map(asset).filter(Boolean);
  // A script or stylesheet tag of the page's own that didn't load (a missing file answered as HTML is refused too).
  addEventListener(
    "error",
    (event) => {
      const tag = event.target;
      const file =
        tag && (tag.tagName === "SCRIPT" || tag.tagName === "LINK")
          ? asset(tag.src || tag.href)
          : null;
      if (file) {
        failed([file], tag.tagName === "SCRIPT" ? "Script" : "Stylesheet");
      }
    },
    true
  );
  // A stylesheet that "loaded" with no rule in it: a missing one answered as HTML, which a browser takes without an
  // error where the answer doesn't forbid it.
  const hollow = (tag) => {
    if (tag?.tagName !== "LINK" || tag.rel !== "stylesheet") {
      return;
    }
    const file = asset(tag.href);
    try {
      if (file && tag.sheet && tag.sheet.cssRules.length === 0) {
        failed([file], "Empty stylesheet");
      }
    } catch {
      // Another origin's sheet can't be read: not one of the page's own.
    }
  };
  // On the document: a tag's load event never reaches the window.
  document.addEventListener("load", (event) => hollow(event.target), true);
  // Those in before this script ran: React puts the stylesheet first in the head, and a script waits for it.
  try {
    document.querySelectorAll('link[rel="stylesheet"]').forEach(hollow);
  } catch {
    // Nothing to check before the first paint: the load listener above still hears them.
  }
  // A lazy chunk (Vite's own event), and an import nobody caught.
  addEventListener("vite:preloadError", (event) =>
    failed(named(event.payload?.message), "Lazy file")
  );
  addEventListener("unhandledrejection", (event) => {
    const message = event.reason?.message;
    if (message && GUARD_MISSING.test(message)) {
      failed(named(message), "Import");
    }
  });
  // For the app's own error screen: whether an error is a file gone, and the reload that reads past the cache.
  window.zeroGuard = {
    missing: (message) => GUARD_MISSING.test(String(message)),
    reload: () => {
      try {
        sessionStorage.removeItem(KEY);
      } catch {
        // Nothing kept: nothing to clear.
      }
      fresh();
    },
  };
})();

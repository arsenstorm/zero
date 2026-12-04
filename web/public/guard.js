// The page's guard against its own files going missing (a new build published while this one is open, or an old page
// kept by a cache): a script, the stylesheet or a lazy chunk that fails to load never leaves a blank page. The first
// failure reads the page and the failed files again past the cache, then reloads once; one more within a minute draws a
// plain page with the words and a Reload button. A classic script with a stable name, loaded before everything: it
// needs no chunk, and the console's CSP takes it (no inline script, no style attribute: styles are set from here).
// At the script's top, so made once; named for the page, as a classic script's names are shared with theme.js.
const GUARD_MISSING =
  /dynamically imported module|module script|Importing a module script failed|Unable to preload CSS/iu;
const GUARD_URL = /https?:\/\/\S+/gu;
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
  // The page and the failed files read again past the cache (a cached copy of a missing file is HTML), then the reload.
  // Bounded: a read that hangs doesn't hold the reload.
  const reload = (files) => {
    let gone = false;
    const go = () => {
      if (gone) {
        return;
      }
      gone = true;
      location.reload();
    };
    setTimeout(go, 4000);
    try {
      Promise.all(
        [location.href, ...files].map((file) =>
          fetch(file, { cache: "reload" }).catch(() => undefined)
        )
      ).then(go, go);
    } catch {
      go();
    }
  };

  let handled = false;
  function failed(files) {
    if (handled) {
      return;
    }
    handled = true;
    if (Date.now() - last() < AGAIN || !mark()) {
      return plain(files);
    }
    reload(files);
  }

  // The plain page: over everything, put back if the app's own drawing takes it away.
  function plain(files) {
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
    button.addEventListener("click", () => {
      button.disabled = true;
      button.textContent = "Reloading…";
      mark();
      reload(files);
    });
    page.append(title, words, button);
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
        failed([file]);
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
        failed([file]);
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
    failed(named(event.payload?.message))
  );
  addEventListener("unhandledrejection", (event) => {
    const message = event.reason?.message;
    if (message && GUARD_MISSING.test(message)) {
      failed(named(message));
    }
  });
  // For the app's own error screen: whether an error is a file gone, and the reload that reads past the cache.
  window.zeroGuard = {
    missing: (message) => GUARD_MISSING.test(String(message)),
    reload: () => {
      mark();
      return reload([]);
    },
  };
})();

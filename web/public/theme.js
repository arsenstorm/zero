// Appearance (Settings › General), kept in this browser: put on <html> before the first paint, so a reload never
// flashes. Light, dark, or the system's, followed as it changes; a change in another tab or in Settings applies at once.
(() => {
  const dark = matchMedia("(prefers-color-scheme: dark)");
  const apply = () => {
    let kept = null;
    try {
      kept = localStorage.getItem("zero.appearance");
    } catch {
      // Storage refused (a private window, a policy): the system's appearance.
    }
    const theme =
      kept === "light" || kept === "dark"
        ? kept
        : dark.matches
          ? "dark"
          : "light";
    const html = document.documentElement;
    // Only when it differs: the observer below hears every write.
    if (html.dataset.theme !== theme) {
      html.dataset.theme = theme;
    }
    // The page's own canvas too: until the stylesheet is in, it is the system's (the meta), dark under a light theme.
    if (html.style.colorScheme !== theme) {
      html.style.colorScheme = theme;
    }
  };
  apply();
  // React redraws <html> without them after an error screen: put back, or the page turns light.
  new MutationObserver(apply).observe(document.documentElement, {
    attributes: true,
    attributeFilter: ["data-theme", "style"],
  });
  dark.addEventListener("change", apply);
  addEventListener("storage", apply);
  addEventListener("zero-appearance", apply);
})();

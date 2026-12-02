// Appearance (Settings › General), kept in this browser: put on <html> before the first paint, so a reload never
// flashes. Light, dark, or the system's, followed as it changes; a change in another tab or in Settings applies at once.
(() => {
  const dark = matchMedia("(prefers-color-scheme: dark)");
  const apply = () => {
    let kept = null;
    try {
      kept = localStorage.getItem("zero.appearance");
    } catch {}
    document.documentElement.dataset.theme = kept === "light" || kept === "dark" ? kept : dark.matches ? "dark" : "light";
  };
  apply();
  dark.addEventListener("change", apply);
  addEventListener("storage", apply);
  addEventListener("zero-appearance", apply);
})();

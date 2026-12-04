import { useSyncExternalStore } from "react";

// Appearance, kept per browser; public/theme.js applies it to <html> (data-theme) before the first paint, and again on
// the "zero-appearance" event sent here.
export type Appearance = "system" | "light" | "dark";
const KEY = "zero.appearance";

export const appearances: [string, Appearance][] = [
  ["System", "system"],
  ["Light", "light"],
  ["Dark", "dark"],
];

export function appearanceOf(): Appearance {
  const kept = localStorage.getItem(KEY);
  return kept === "light" || kept === "dark" ? kept : "system";
}

export function setAppearance(appearance: Appearance) {
  if (appearance === "system") {
    localStorage.removeItem(KEY);
  } else {
    localStorage.setItem(KEY, appearance);
  }
  dispatchEvent(new Event("zero-appearance"));
}

// The theme in use, light or dark, for what draws its own colours (diffs).
export function useTheme(): "light" | "dark" {
  return useSyncExternalStore(
    (changed) => {
      const watch = new MutationObserver(changed);
      watch.observe(document.documentElement, {
        attributes: true,
        attributeFilter: ["data-theme"],
      });
      return () => watch.disconnect();
    },
    () =>
      document.documentElement.dataset.theme === "dark" ? "dark" : "light",
    () => "light"
  );
}

// What this browser is called in zerod's Devices: "Browser on System", from the user agent. No version and no other
// detail, so the name says what it is and nothing that tells one person's browser from another's.
export function browserName(agent: string): string {
  const browser = /Edg(e|A|iOS)?\//u.test(agent)
    ? "Edge"
    : /OPR\//u.test(agent)
      ? "Opera"
      : /Firefox\/|FxiOS\//u.test(agent)
        ? "Firefox"
        : /Chrome\/|CriOS\//u.test(agent)
          ? "Chrome"
          : /Safari\//u.test(agent)
            ? "Safari"
            : "Browser";
  const system = /iPhone|iPad|iPod/u.test(agent)
    ? "iOS"
    : /Android/u.test(agent)
      ? "Android"
      : /Mac OS X|Macintosh/u.test(agent)
        ? "macOS"
        : /Windows/u.test(agent)
          ? "Windows"
          : /CrOS/u.test(agent)
            ? "ChromeOS"
            : /Linux/u.test(agent)
              ? "Linux"
              : "";
  return system ? `${browser} on ${system}` : browser;
}

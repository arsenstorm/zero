const EDGE = /Edg(?<variant>e|A|iOS)?\//u;
const OPERA = /OPR\//u;
const FIREFOX_FXIOS = /Firefox\/|FxiOS\//u;
const CHROME_CRIOS = /Chrome\/|CriOS\//u;
const SAFARI = /Safari\//u;
const IPHONE_IPAD_IPOD = /iPhone|iPad|iPod/u;
const ANDROID = /Android/u;
const MAC_OS_X_MACINTOSH = /Mac OS X|Macintosh/u;
const WINDOWS = /Windows/u;
const CROS = /CrOS/u;
const LINUX = /Linux/u;
// The first that matches names it: Edge and Opera say Chrome too, Chrome says Safari.
const BROWSERS: [RegExp, string][] = [
  [EDGE, "Edge"],
  [OPERA, "Opera"],
  [FIREFOX_FXIOS, "Firefox"],
  [CHROME_CRIOS, "Chrome"],
  [SAFARI, "Safari"],
];
const SYSTEMS: [RegExp, string][] = [
  [IPHONE_IPAD_IPOD, "iOS"],
  [ANDROID, "Android"],
  [MAC_OS_X_MACINTOSH, "macOS"],
  [WINDOWS, "Windows"],
  [CROS, "ChromeOS"],
  [LINUX, "Linux"],
];
const named = (list: [RegExp, string][], agent: string) =>
  list.find(([pattern]) => pattern.test(agent))?.[1];

// What this browser is called in zerod's Devices: "Browser on System", from the user agent. No version and no other
// detail, so the name says what it is and nothing that tells one person's browser from another's.
// Zero for Mac's window around the page (lib/app-shell's inMac) is named as the app.
export function browserName(agent: string): string {
  if (agent.includes("ZeroMac/")) {
    return "Zero for Mac";
  }
  const browser = named(BROWSERS, agent) ?? "Browser";
  const system = named(SYSTEMS, agent);
  return system ? `${browser} on ${system}` : browser;
}

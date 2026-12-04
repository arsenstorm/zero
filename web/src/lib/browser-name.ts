const EDG_E_A_IOS = /Edg(?<variant>e|A|iOS)?\//u;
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

// What this browser is called in zerod's Devices: "Browser on System", from the user agent. No version and no other
// detail, so the name says what it is and nothing that tells one person's browser from another's.
export function browserName(agent: string): string {
  const browser = EDG_E_A_IOS.test(agent)
    ? "Edge"
    : OPERA.test(agent)
      ? "Opera"
      : FIREFOX_FXIOS.test(agent)
        ? "Firefox"
        : CHROME_CRIOS.test(agent)
          ? "Chrome"
          : SAFARI.test(agent)
            ? "Safari"
            : "Browser";
  const system = IPHONE_IPAD_IPOD.test(agent)
    ? "iOS"
    : ANDROID.test(agent)
      ? "Android"
      : MAC_OS_X_MACINTOSH.test(agent)
        ? "macOS"
        : WINDOWS.test(agent)
          ? "Windows"
          : CROS.test(agent)
            ? "ChromeOS"
            : LINUX.test(agent)
              ? "Linux"
              : "";
  return system ? `${browser} on ${system}` : browser;
}

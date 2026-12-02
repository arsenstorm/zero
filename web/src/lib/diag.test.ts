import { expect, test } from "bun:test";
import { host } from "./diag";

test("a browser is named by its user agent, and an app hosting WebKit on iOS is told from Safari", () => {
  const iphone = (tail: string) => `Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) ${tail}`;
  expect(host(iphone("CriOS/138.0.7204.156 Mobile/15E148 Safari/604.1"))).toBe("Chrome on iOS: a WKWebView host");
  expect(host(iphone("FxiOS/141.0 Mobile/15E148 Safari/605.1.15"))).toBe("Firefox on iOS: a WKWebView host");
  expect(host(iphone("Version/18.5 Mobile/15E148 Safari/604.1"))).toBe("Safari on iOS: not a WKWebView host");
  expect(host(iphone("Mobile/15E148"))).toBe("An iOS app's web view: a WKWebView host");
  // iPadOS asks for the desktop site: a Mac's user agent, with Mobile/.
  expect(host("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1")).toBe("Safari on iOS: not a WKWebView host");
  expect(host("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36")).toBe("Not iOS: not a WKWebView host");
});

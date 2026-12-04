import { expect, test } from "bun:test";
import { fromPage } from "./door";

test("web-live's door opens for the dev page alone", () => {
  expect(
    fromPage(
      { host: "zero.localhost:5189", origin: "http://zero.localhost:5189" },
      5189
    )
  ).toBe(true);
  // Another site's page in the same Chrome, a socket that names no origin, another name or port for the dev server.
  expect(
    fromPage(
      { host: "zero.localhost:5189", origin: "https://example.com" },
      5189
    )
  ).toBe(false);
  expect(fromPage({ host: "zero.localhost:5189" }, 5189)).toBe(false);
  expect(
    fromPage({ host: "localhost:5189", origin: "http://localhost:5189" }, 5189)
  ).toBe(false);
  expect(
    fromPage(
      { host: "zero.localhost:5190", origin: "http://zero.localhost:5190" },
      5189
    )
  ).toBe(false);
  expect(
    fromPage(
      {
        host: "evil.zero.localhost:5189",
        origin: "http://zero.localhost:5189",
      },
      5189
    )
  ).toBe(false);
});

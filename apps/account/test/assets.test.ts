import { env } from "cloudflare:test";
import { expect, test } from "vitest";
import app from "../src/index";

// The console's files, as Cloudflare's answer them: one that is there, and the page's HTML for every other path
// (not_found_handling = "single-page-application").
const files = {
  fetch: async (request: Request) => {
    const path = new URL(request.url).pathname;
    if (path === "/assets/index-abc123.js") {
      return new Response("export {}", {
        headers: {
          "cache-control": "public, max-age=0, must-revalidate",
          "content-type": "text/javascript",
        },
      });
    }
    if (path === "/version.json") {
      return Response.json({ build: "1a2b3c4d" });
    }
    return new Response("<!doctype html>", {
      headers: { "content-type": "text/html" },
    });
  },
};

const get = (path: string, assets: unknown = files) =>
  app.fetch(new Request(`https://localhost${path}`), {
    ...env,
    ASSETS: assets,
  });

test("a hashed file a newer build removed is a 404, never the page's HTML", async () => {
  const missing = await get("/assets/index-old999.js");
  expect(missing.status).toBe(404);
  expect(missing.headers.get("content-type")).not.toContain("html");
  expect(missing.headers.get("cache-control")).toBe("no-store");
});

test("a hashed file that is there is kept for good", async () => {
  const found = await get("/assets/index-abc123.js");
  expect(found.status).toBe(200);
  expect(await found.text()).toBe("export {}");
  expect(found.headers.get("content-type")).toBe("text/javascript");
  expect(found.headers.get("cache-control")).toBe(
    "public, max-age=31536000, immutable"
  );
});

test("/version.json names the build, is never kept and never HTML", async () => {
  const version = await get("/version.json");
  expect(await version.json()).toEqual({ build: "1a2b3c4d" });
  expect(version.headers.get("cache-control")).toBe("no-store");

  // A build from before the file: the files answer with the page.
  const none = await get("/version.json", {
    fetch: async () =>
      new Response("<!doctype html>", {
        headers: { "content-type": "text/html" },
      }),
  });
  expect(none.headers.get("content-type")).toContain("application/json");
  expect(await none.json()).toEqual({ build: null });
  expect(none.headers.get("cache-control")).toBe("no-store");
});

test("/refresh clears the site's cache only, then goes to the page", async () => {
  const refresh = await get("/refresh");
  expect(refresh.status).toBe(303);
  expect(refresh.headers.get("location")).toBe("/");
  expect(refresh.headers.get("clear-site-data")).toBe('"cache"');
  expect(refresh.headers.get("cache-control")).toBe("no-store");
});

test("the iPhone app's association file is JSON naming the app, never the page's HTML", async () => {
  const file = await get("/.well-known/apple-app-site-association");
  expect(file.status).toBe(200);
  expect(file.headers.get("content-type")).toContain("application/json");
  expect(await file.json()).toEqual({
    webcredentials: { apps: ["K667TL7H29.com.arsen.zero.ios"] },
  });
});

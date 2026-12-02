# Zero's web UI

The page that zero-beta serves. You can work on it without cargo and without zerod.

## Run it

| Command | What it runs | Page |
|---|---|---|
| `make web` | The mock (`mock/server.ts`) and Vite's dev server | http://zero.localhost:5199 |
| `make web-live` | Vite's dev server, against the installed zero-beta (port 47300) | http://zero.localhost:5189 |

- Both reload the page when you save a file.
- Both run from the main checkout or from a git worktree of it. A worktree uses the main checkout's `node_modules` and
  `../zero-private`. You do not install anything.
- To use another port, set `WEB_PORT`, for example `WEB_PORT=5299 make web`. The mock then uses `WEB_PORT - 1`.
- To use another zero-beta, set `ZERO_URL`, for example `ZERO_URL=http://127.0.0.1:47391 make web-live`.
- To stop, press Ctrl-C. This stops the dev server and the mock.
- In the browser, use the name `zero.localhost`. Under `make web-live`, the page does not connect from another name.
- The mock answers every op that the pages send. `src/lib/mock.test.ts` fails when a page sends an op that the mock
  does not have. If it fails, add the op to `mock/server.ts`.

## Pair the page

- `make web`: type the code `483920`.
- `make web-live`: the page is a new browser for zero-beta, so it pairs one time. Get a new code from zero-beta: restart
  it (the page shows the command), then read the code (`cat ~/.zero-beta/code`).

## What is different under `make web-live`

The dev server shows zero-beta's own name and origin to zero-beta. It does this only for its own page. It refuses a
socket or a pairing from any other page with 403, before zero-beta gets it. zerod is not changed.

- All ops work, also the ones that zero-beta keeps for its own page on its own machine: sign-in keys, the Slack token,
  MCP approvals, storage clears and the Chrome extension. The dev server is on 127.0.0.1, so these values do not leave
  the machine.
- The page has its own pairing, its own key and its own browser storage. These are not the same as the ones of
  zero-beta's page at http://zero.localhost:47300.
- Add device (`pairBrowser`) works only when zero-beta runs with `--relay`. This is the same on zero-beta's page.
- The dev server does not send the headers that zero-beta adds to its page (`frame-ancestors 'none'`, `no-referrer`,
  `no-store`).
- Known cost: while `make web-live` runs, its port is a second door to zero-beta for local processes that hold a
  paired device's key. Stop it when you do not use it.

A production build never holds the dev page's origin. `bun run build` fails if it does.

# Zero

A Mac workspace for coding agents (Codex, Claude Code, OpenCode): a Rust daemon, `zerod`, owns the sessions; a Swift app
is their UI and the inbox where agents reach the user. `docs/workspace.md` has the architecture.

## Layout

- `crates/zerod`: the daemon on `~/.zero/zerod.sock`. Sessions and their adapters (`claude.rs`, `codex.rs`, `acp.rs`),
  the board, the inbox, scratchpads (`pads.rs`, `mcp.rs`), folder snapshots for rewind (`snapshots.rs`), graceful restart.
- `apps/macos/Sources/ZeroCore`: the app's model and its client of zerod (`Zerod.swift`, `Workspace.swift`).
- `apps/macos/Sources/ZeroApp`: the UI, a file per topic. The window: `WorkspaceView.swift` (window, rail),
  `TasksSidebar.swift`, `TaskView.swift`, `ConversationView.swift`, `Composer.swift`, `TaskDetails.swift` (details
  pane); `Timeline.swift` (a conversation's blocks, rail, scrollbar). The control bar: `PillView.swift` (the bar),
  `InboxView.swift` (its panel), `InboxController.swift`, `CardView.swift` (the ask cards). The app: `ZeroApp.swift`
  (entry point), `AppDelegate.swift` (launch, menus, hot key), `InboxPanel.swift`, `WorkspaceWindow.swift`,
  `SelectorPanel.swift`, `Settings.swift`.
- `apps/macos/Sources/zero`: the CLI agents use (the `zero-full` program): `main.swift` parses the arguments and
  dispatches, one file per topic (Asks, Hooks, Sessions, Board, Follow, Later, Watch). `apps/macos/Sources/ZeroFront`:
  `zero` itself, Darwin only, so the commands called most (note, done, withdraw, status, prompt, issue, send) start in
  a third of the time; it runs zero-full for everything else, and a change to one of those commands is made in both.
  `plugin/`: Claude Code's plugin for Zero.

## Working on it

- Work on `main`; no branches. Commit only when the user says, one line each: `type(scope): message` under 72
  characters, no body or trailers (scopes in use: `zerod`, `app`). Pushing also needs their word.
- zerod is test first: write the failing test in `crates/zerod/tests/integration/` (one test program: a new file
  there is a `mod` in its `main.rs`, never a test file of its own, as each program costs seconds to start), then the
  code. A test that waits out one of zerod's timers runs on paused time (`#[tokio::test(start_paused = true)]`):
  the whole program runs in seconds, and one real 4-minute wait once made it 4 minutes. Swift UI isn't unit tested;
  `ZeroCore` is (`apps/macos/Tests/ZeroCoreTests`).
- zerod's Rust checks run on compute, not the Mac: `sh scripts/test-remote.sh test -p zerod -- <filter>`,
  `sh scripts/test-remote.sh clippy -p zerod --all-targets [--features standalone] -- -D warnings`, and
  `sh scripts/test-remote.sh all` (fmt, Clippy and both suites, as CI has them) once before handing work over. No
  lock, no `taskpolicy`; any number of worktrees at once (3 build at a time, the others wait). The lead doesn't run a
  worker's `all` again: CI's `zerod (Rust)` job decides; the `Mac` workflow is advisory.
- On the Mac, cargo runs only for what Linux can't check: code or tests under `target_os = "macos"` (`git diff main
  --name-only -- crates | xargs grep -l 'target_os = "macos"'` names a file: both Clippy builds and those files' test
  modules), and builds to install (`make standalone`, `make install`). One at a time, always at low load, day and
  night: `lockf /tmp/zero-cargo.lock taskpolicy -b nice -n 19 cargo … -j 4` (background QoS keeps it on the
  efficiency cores: at full speed a build froze the user's game, mouse and screen, 2026-12-05); `make` and `bun`
  builds the same way (`taskpolicy -b nice -n 19 …`). Never `LOW=` on a make target (it drops `taskpolicy`), never
  `CARGO_INCREMENTAL=0` (a rebuild takes 3 times as long). One target dir per worktree, kept between runs.
  Targeted tests unless a full run is asked for. Never Playwright or any headless Chromium (the user, 2026-12-01): check with
  unit tests, type checks and builds; a check that needs a browser uses Zero's browser_ tools or is left to the user.
- Zero's browser_ tools work in the one Chrome the user has open: browser_tabs first, reuse the task's tab, open a tab
  only if it has none, close the tabs it opened; never a new window, another Chrome instance or profile.
- Before installing: `sh scripts/test-remote.sh all`, and `swift test --package-path apps/macos` when the app changed.
- Where the cut was made (`scripts/switch-to-beta.sh`: `~/.zero-old` exists), Zero is the daemon `make standalone` builds:
  `ZERO_RESTART=1 sh scripts/install-zerod.sh build-beta`: it installs, restarts zerod gracefully and prints whatever
  the restart didn't carry over (`zerod restart`). `make install`
  refuses there: the Mac app is retired, and its zerod would start on the new Zero's folder. The rest of this item is
  for a Mac that still runs the app.
- `make install` builds, installs `/Applications/Zero.app` and reopens it where the user was (their drafts are kept).
  When zerod changed, it restarts zerod gracefully: turns under way finish their running command, pause, and carry on
  under the new zerod. You run inside zerod, so after installing a zerod change your own turn is paused and you're
  told to carry on: that's expected.
- The UI can't be seen from here: say what changed and ask the user to look. Never drive their mouse or keyboard.
- Unsure how something renders or behaves? Log to a file (not `NSLog`: the system log redacts it as `<private>`), have
  the user reproduce it, read the file, then take the logging out.

## Testing a UI change yourself: Zero Dev

Zero Dev is Zero built for testing beside the user's own, in `build-dev/`: its own bundle id (`com.arsen.zero.dev`),
zerod (`--features dev`, its HOME in `~/.zero-dev/home`), state (`~/.zero-dev`) and Zero Browser. It has no Keychain,
LaunchAgent, control bar, hot key or phones, opens no link outside itself, and never takes focus. It can't reach the
user's Zero or zerod, nor they it. One exception, for mesh checks (the user, 2026-11-30): with `mesh.devRelay` in its
settings, its zerod registers a relay id of its own on the user's relay, so two Zero Devs can link.

- `make e2e`: builds Zero Dev, runs its checks (`DevE2E.swift`), stops it and prints `build-dev/e2e/results.md`. The
  checks drive Zero Dev's own window with events posted to its own queue, never the user's mouse or keyboard. For a UI
  change, add a check there that clicks or types where the user would, and reads back what changed.
- `make dev` builds and starts it in the background; `make dev-stop` stops it and its zerod.
- Nothing may appear on the user's screen. Menus, panels, sheets and popovers are windows of their own and show over
  every app, whatever window they belong to. Check them by their model, never by opening them: a page's menu gives its
  items to `PageQuestions.devMenuPick`, and no selector opens while the harness drives. Zero Dev's window stays off
  every display under `--e2e` (`DevWindow`), and the last check fails if any of its windows was on one. If something
  can only be checked on screen, leave that check to the user.
- A one-off probe that touches AppKit (a window, accessibility, window order) runs through
  `apps/macos/scripts/probe.sh file.swift`, never on its own: it keeps every window the probe makes off every display
  and stops it activating. macOS moves a window placed off-screen back onto a display, so placing it away isn't enough.
- What leaves Zero is caught in a dev build: a link opened (`LinearLinks.left`), the open panel (`PageQuestions.devFiles`),
  downloads (`~/.zero-dev/downloads`). Keep new ways out behind `DevBuild.on` the same way.
- Never build a dev zerod or app into the shared build folders: `make install` copies from them into the user's Zero.
  The scripts use `build-dev/cargo` and `build-dev/swift`.
- Still ask the user to look at how it renders: the checks prove behaviour, not looks.

## Rules

- Zero is a general tool: no one team's specifics in code, prompts or docs. A team's workflow is
  evidence for general mechanisms (places commands, attributes), not features. Agent-facing text says "the user".
- Zero keeps the CLIs' sign-ins (`signins.rs`: values in the Keychain, a Codex account's in the home Codex keeps it
  in) and hands each CLI the chosen one as it starts, in the form that CLI reads. It never calls providers' services
  itself (the CLIs make every call), and never logs or prints a sign-in. A sign-in that is a value alone (a Claude
  Code token, an API key) is kept on every linked Mac: `peerSignIns` (tunnel.rs) carries it zerod to zerod over
  their link, end to end, never on the socket or in `FORWARD`. A rotating login (a Claude /login, a Codex ChatGPT login) is kept whole on every linked machine, carried the same
  way, and refreshed by one machine at a time: the holder of its lease (`lease.rs`), which the account server's
  witness grants by epoch and generation (apps/account `/zero/lease`). Only the holder's CLI folder has the refresh
  token; every other folder has the access token alone, and a machine that loses the lease takes the refresh token
  out of its folder and restarts that login's CLIs before they call again. Without the witness (no answer), a
  machine takes the lease only after five minutes of its holder's silence; a witness that answers (a 403 included)
  is always obeyed (build-dev/mesh/signins-shared.md). The standalone touches the Keychain
  only for Claude Code's item of an account folder of its own (`vault::claude_item`, `vault::write_claude_item`):
  it reads it, and writes the login into it or takes the refresh token out of it as the lease moves, always through
  `/usr/bin/security`, the tool Claude Code writes it with and that the item trusts, so macOS asks nothing (checked
  on a scratch item, 2026-12-16), as Claude Code keeps a Mac's /login only there. Use the `claude` CLI
  (stream-json), never the Agent SDK with a subscription.
- Integrations' tokens (and their write switches) live in zerod's own Keychain item (`vault.rs`), never in a file.
  An op only the user makes (answering, settings, sign-ins, connections) goes in `APP_ONLY` (server.rs): zerod
  makes it only for Zero.app, by its signature (`peer.rs`).
- Never commit `~/.zero/asks.jsonl` or anything from `~/.zero`; never print secrets.
- Don't change the user's OpenCode permission config unasked.

## How the user likes the UI

- Codex and the control bar are the references. One of everything: one scrollbar (`thinScrollbar()`), one selector
  (Zero's own, `SelectorView`), one card for an ask (`CardView`; `flat` inside other surfaces, never a card in a card).
- Zero's own popovers and cards, not native ones (slow, animated): drawn in place, instant.
- Nucleo icons only (the UI family at 18 px; fetch missing ones with the Nucleo tools). The apps' live in the private
  `zero-private` repo (`icons/macos`, `icons/ios`; `make` and `apps/ios/icons.sh` take them from `../zero-private`),
  never in this one; builds without it draw Lucide's. A new icon goes into zero-private and gets its closest Lucide
  icon in `apps/macos/scripts/lucide.txt` (then `sh apps/macos/scripts/lucide.sh`). The site's are in this repo:
  Nucleo's licence caps it at 100 distinct icons (listed in THIRD_PARTY_LICENSES).
- Lines an agent is responsible for (a worker's report, another task's message, its own steps through `zero` and its
  wake-ups) take Nucleo's pixel family instead, and only they: one mapping (ZeroCore's `AgentIcons`), each icon
  `px-<name>` with its Lucide fallback. `PixelIcon` draws one at its own 24 px grid, rasterized once and never
  smoothed: 12 pt on the Mac, 16 pt on 3x iPhones. Zero's own lines, asks and approvals keep the UI family.
- Concentric corners: an inner radius plus its inset equals the outer radius. `compositingGroup()` before `shadow`
  on a stack (otherwise every row in it casts a shadow).
- Links in properties: medium weight on a dashed underline, no icon, no blue. States as pills.
- Nothing jumps: fixed heights for live rows, placeholders that keep their space.

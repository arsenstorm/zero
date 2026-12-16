# zerod's web protocol

The browser talks to `zerod serve` the way a paired phone talks to zerod: the same JSON ops and events
(`crates/zerod/src/server.rs`, `server/connection.rs`), over one WebSocket. This file is what the web UI needs of it.

## Where

- `zerod serve` listens on 127.0.0.1, port 47300 (`--port N` for another; `--port 0` picks a free one). The page
  is at `http://zero.localhost:<port>`: browsers resolve `*.localhost` to loopback themselves, and it is a secure
  context, as 127.0.0.1 is. It prints that URL and a pairing code.
- One name, because the browser's key is bound to the page's origin. A page asked for on `127.0.0.1:<port>` or
  `localhost:<port>` gets a 302 to the same path on `zero.localhost:<port>` (never a 301: browsers keep those).
- It serves the UI's static files at `/` (any path without a file falls back to `/index.html`, for client routes),
  `GET /pair` and `POST /pair`, and the WebSocket at `/ws`.
- Every request must say `Host: zero.localhost:<port>`, `127.0.0.1:<port>` or `localhost:<port>`. `POST /pair` must
  say `Origin: http://zero.localhost:<port>`. `/ws` takes that origin and, for a tab still open from before the name,
  the old two. Anything else gets 403: another name, a look-alike (`xzero.localhost`), a trailing dot, another port.

## The browser's key

At pairing, the browser makes a key pair with WebCrypto: ECDSA, curve P-256, the private key **not extractable**
(`generateKey({name: "ECDSA", namedCurve: "P-256"}, false, ["sign"])`). It keeps the `CryptoKey` in IndexedDB
(database `zero`, store `keys`, key `browser`). The private key never leaves the browser, and nothing secret is sent
or stored anywhere else. zerod keeps only the public key, as the browser's device.

- The public key goes as base64 of `exportKey("raw", publicKey)`: the uncompressed point, 65 bytes.
- A signature is base64 of what `sign({name: "ECDSA", hash: "SHA-256"}, privateKey, message)` returns: r and s, 64
  bytes.

## Pairing, once per browser

```
POST /pair            {"code": "483 920", "key": "<public key>", "name": "Safari on macOS"}
                      (spaces and dashes in the code are ignored; name: the browser and system, optional)
200                   {"paired": true}
400                   {"error": "That isn't a P-256 public key."}   (no try used)
403                   {"error": "That code isn't right."}          (a try used; 5 wrong tries burn the code)
410                   {"error": "That code was used or has expired. Start zerod serve again for a new one."}
```

The code is 6 digits, works once, and expires 10 minutes after `serve` printed it. Keep the key only once the answer
is 200. A code is made only when zerod starts. For a new one, the user restarts zerod; the unpaired page
shows them how, read from `GET /pair`:

```
GET /pair             200 {"restart": "echo '{\"op\":\"restart\"}' | nc -U ~/.zero/zerod.sock",
                           "code": "cat ~/.zero/code"}
```

`restart` is the exact command for this zerod's socket (a graceful restart, however it was started), and `code`
reads the code file it was started with, or is `null` when it has none: then the code is in zerod's output. The
answer never holds a code, and asking makes none. Show both commands, each with Copy, under the code field.

## The connection

Open `ws://<same host>/ws`. zerod sends a fresh challenge first, one per connection:

```json
{"event": "challenge", "challenge": "<64 hex chars>"}
```

The browser signs this message, UTF-8, three lines joined by `\n`, no newline at the end:

```
zero web auth v1
<location.origin, as the page's Origin header says it: http://127.0.0.1:47300>
<the challenge>
```

and sends, as its first message:

```json
{"op": "auth", "key": "<public key>", "signature": "<signature>"}
```

Answered `{"event": "authed"}`, or `{"event": "refused", "error": "…"}` and the socket closes. Refused: no
signature, a signature over another challenge or for another origin, a key never paired (or removed), a malformed key
or signature. On a refusal, drop the kept key and pair again. Nothing else is answered before `authed`.

The origin is in the signed message, so each name is its own origin, with its own IndexedDB: a browser paired on
`127.0.0.1` before the name pairs once more on `zero.localhost` (its old device stays listed until removed). A browser
paired with a secret (before keys) pairs again.

After that, every message is one JSON object, as a text frame.

- A request: `{"id": 1, "op": "list", …fields}`. Use your own ids (numbers or strings).
- Its answer: `{"id": 1, "ok": true, "result": …}` or `{"id": 1, "ok": false, "error": "words for the user"}`.
- An event, unasked: `{"event": "…", …}`.

The browser has Work: it reads, speaks to, starts and stops tasks, and answers asks and approvals. It also has
`signIns`, `mcpServers` (values hidden) and `setPermissions`, as a phone does. In zerod it also has:

- the sign-in ops: `claudeToken`, `codexSignIn`, `signInCode`, `deleteSignIn` and `defaultSignIn`;
- settings: `configure`;
- workspaces: `saveWorkspace`, `deleteWorkspace` and `reorderWorkspaces`;
- MCP servers: `saveMcpServer`, `deleteMcpServer` and `reloadMcpServer`;
- connections: `connectLinear` (its OAuth page's URL back), `disconnectLinear`, `disconnectSlack` and `refreshSlack`;
- Accounts and Git: `readUsage` (`null`: each account's usage is read again, then a `signins` event), `accountActivity`
  (`{"hours", "accounts"}`), `gitAccount` (`args: {"login"}` → `{"login", "name", "email"}`), `gitCheck`
  (`args: {"login"}` → `{"title"}`), `gitTokenStatus` (`{"configured": false}` in zerod: it keeps no token);
- `mcpSignIn` (`args: {"server", "cwd"?}` → `{"page"}`): the server's sign-in page as a link to open. Claude Code
  hears the page's answer on this Mac, so the sign-in finishes only in a browser on this Mac;
- `restart` (`{"restarting": true}`): zerod starts again as it was started, on the same port, and prints a new
  code. The page's connection closes: connect again. Paired browsers and phones stay paired, as they do when
  zerod is stopped and started. `args: {"fresh": true}` is refused;
- a task's files (below);
- adding a browser and the devices paired (below);
- linking another zerod as a Mac (below), on the loopback bridge only;
- the Zero account's signatures: `accountStatement` and `accountSecretKey` (below).

- values typed in the page: `saveSignIn` with an API key, `connectSlack` with a pasted token, `claudeSignIn` (below).

None of these carries a value typed in or answers one, except the typed ones, which cross only the loopback bridge.
Still refused: a key in `codexSignIn`, and the mesh (`mesh`, `machines`, …). A refusal is
answered `{"ok": false, "error": "<op> isn't open to this device: …"}`. zerod's own agents never make any of
these: their `zero` reaches a socket that refuses them.

### Adding a browser, and the devices paired

| Op | Fields | Result |
|---|---|---|
| `pairBrowser` | | `{"link", "code", "until" (seconds), "console"}`: a new pair link for another browser, at Work, once, for 5 minutes, as `serve --relay` prints (`console`: the console's URL for it, `null` off Zero's relay). Only in zerod's page on its own machine (the loopback bridge): over a relay it is refused, "Add a device in zerod's page on its own machine". Without `--relay` it is refused: "zerod isn't on a relay: …" |
| `devices` | | `[{"key", "name", "kind": "browser" \| "phone", "level", "addedAt" (seconds), "state": "online" \| "offline", "via"?, "lastSeen"?, "you"}]`: the browsers and phones paired with zerod; `you` is the one asking. On the loopback bridge, the linked Macs too (`"kind": "mac"`, below); through a relay, never a Mac |
| `renameDevice` | `key`, `name` | `null`, and a `devices` event. A browser or phone only, never a Mac. Over a relay a browser renames only itself (`you`); another is refused, "Rename another device in zerod's page on its own machine". On the loopback bridge, any. The name is kept as plain text: words one space apart, no control or invisible format characters, at most 64 characters; nothing left is refused, "A device's name is plain text, up to 64 characters" |
| `removeDevice` | `key` | `null`, and a `devices` event. A browser or phone; on the loopback bridge a linked Mac too, and that Mac forgets this one as well (both can link again). Removed, its connection closes. Over a relay a browser removes only itself (`you`); another is refused as `pairBrowser` is. Removing `you` ends this page's pairing: the connection closes, and the answer may not arrive |

### Linking another zerod (a Mac)

Two zerods link as two Macs in Zero do: each then lists the other's tasks (Other Macs, below). Only in zerod's
page on its own machine, on both machines: the loopback bridge. Through a relay each op is refused, "<op> isn't open
to this device: …", and an agent's `zero` makes none. The fields are under `args`, as Zero.app sends them. Both
zerods must be on a relay zerod reaches (`--relay`): one on this machine, or `wss://relay.withzero.dev`.

| Op | Fields (`args`) | Result |
|---|---|---|
| `pairCode` | `kind: "mac"`, `level` (`"watch"` or `"work"`, else `"work"`) | `{"link", "code", "until" (seconds)}`: a link for the other zerod, once, for 5 minutes. `level` is what the other Mac may do here. A new `pairCode` withdraws the link before it: only the last one pairs. Another `kind`, or none, is refused: "zerod's page makes a code for a Mac only: …". `"owner"` is refused: "A Mac linked in zerod's page is at Watch or Work, never Owner" |
| `pairWith` | `link` (the other's `pairCode` link), `level` (as `pairCode`) | `{"pairing", "check", "name"}`: linked to the other zerod, nothing kept yet. `level` is what that Mac may do here. A link on a relay zerod doesn't reach is refused ("zerod reaches only a relay on this machine …"); a used or expired code, "The other Mac refused the code: …" |
| `tunnel` | | `{"pairings": [{"id", "name", "check"}]}`: the pairings waiting on this page's user, on both sides: the side that made the code finds its pairing here (poll it while the code is shown); the side that entered it sees its `pairWith` answer's `pairing` as `id`. A pairing leaves both sides' lists once it is saved, cancelled or 5 minutes old |
| `pairConfirm` | `pairing` (`pairing` or `id` above), `ok` (`true` Pair, `false` Cancel) | The other Mac, as kept here (`{"key", "name", "kind": "mac", "level", …}`), once both pages said Pair; a `devices` event. Show the check code on both pages and ask the user to compare them before Pair. Either Cancel, or 5 minutes: refused, and neither keeps the other. The answer waits for the other page's user |

The check code is the pairing's proof: the same on both pages only if no one is between the two zerods. Nothing
says Pair for the user.

### The Zero account

What only this Mac signs for the account server (account.rs; build-dev/web/accounts-1b.md has the bytes and the
vectors). A change of a sign-in method is the website's own: this Mac signs none, and `signAccountChange` is refused
like any op zerod doesn't have (brief-accounts-2.md). A paired browser at Work, on the bridge and over a relay; refused on every socket, agents' included.
`origin` is `https://console.withzero.dev`, or `http://localhost:<port>` or
`http://127.0.0.1:<port>` (1 to 65535, nothing after it). A challenge or digest is 64 lowercase hex characters.

| Op | Fields | Result |
|---|---|---|
| `accountStatement` | `origin`, `email` (3 to 254 characters, one `@`, no space; lowercased), `challenge` | `{"signing", "noise", "relay", "mac", "challenge", "signature"}`: send it unchanged as `X-Zero-Machine` (JSON). Refused without `--relay`: "zerod isn't on a relay". Over the relay, for another e-mail than the account this Mac keeps a Secret Key for: only with the user's Allow (below), else "This Mac is in another Zero account: not allowed on this Mac" |
| `accountSecretKey` | `admit` (base64, 32 bytes), `endorsement` (base64, 64 bytes), `email` (the account's, as for `accountStatement`) | `null`: kept with `email` (replacing any before) when the endorsement checks under `admit` for this Mac's network (its `signing` key). The inbox gets a notice. One that doesn't check is refused and nothing is kept. Over the relay, the first at once; a replacing one only with the user's Allow (below) |

`signing` is the same key on every start (the mesh's own, kept in zerod's home); it is never the tunnel's key.
An e-mail is lowercased as JavaScript's `toLowerCase()` does it (Unicode's default, a final sigma included), and
nothing else: `Ünïcödé.ΟΔΥΣΣΕΑΣ@Example.COM` is `ünïcödé.οδυσσεας@example.com`. The Worker's tests and zerod's check
the same vector (account.rs `the_vectors_sign_as_the_account_worker_checks`).

**The user's Allow.** Another account's statement and a Secret Key in place of one are made through the relay only
once the user allows it on this machine. The op stays open while zerod puts an ask in the inbox: kind `approve`, title `Allow
<what>?`, the device, the account (the one this Mac is in) and the change in its body, options `Allow` and `Don't
allow`, and `onThisMachine: true`. It closes in 5 minutes. Only zerod's page on the loopback bridge (or Zero.app) answers
it: `choose`, `answerAsk`, `reply`, `deliver` and `takeBack` on it through the relay answer "Answer it in zerod's
page on its own machine". Show it there read-only with that sentence. Allow signs, and the op answers as above.
Don't allow answers "<What>: not allowed on this Mac" ("A new Secret Key: …" or "This Mac is in another Zero
account: …"); no answer in 5 minutes, "<What>: no one allowed it on this Mac within 5 minutes". On the loopback bridge every op signs at once.

### Joining by the Secret Key or a member's approval

A signed-in browser joins one of the account's Macs it isn't paired with (accounts-plan.md section 3, this build's form
in 3c): by the Secret Key (3a) or by a member's approval (3b). The relay's `/phone/<mac>` socket and its frames, as a
pair link's; Noise XX with the browser as the initiator. Take `signing`, `noise`, `relay` and `mac` from the account's
list, and trust none of it until message 2 checks. Signed bytes are as everywhere here: the context's length (1 byte),
the context, the 32-byte `network`, then each field as its UTF-8 length (4 bytes, big-endian) and its bytes.

| Message | 3a, by the Secret Key | 3b, by a member's approval |
|---|---|---|
| 1, the browser's payload | the 16 bytes `zero join key v1` | the 16 bytes `zero join ask v1` |
| 2, the Mac's payload | `{"network", "machine"}` | the same |
| 3, the browser's payload | `{"name", "proof"}` | `{"name"}` |
| then, the Mac's first line | `{"joined": {"level": "work", "endorsement"}}` | `{"joined": {"level": "work"}}`, once a member admits it |

- `network`: the Mac's signing key (base64, 32 bytes). Check it is the list's `signing`.
- `machine`: the Mac's signature by `network` (base64, 64 bytes), context `zero join machine`, over two fields: the
  Mac's Noise key (base64) and the browser's ephemeral key of message 1 (base64). Check it, and check the Mac's Noise
  key (the handshake's remote static) is the list's `noise`. Any check fails: close, send nothing more.
- `name`: the page's name for itself (its browser and system), kept as plain text, as a pair link's hello.
- `proof` (P): the admit key's signature (base64, 64 bytes), context `zero secret key join`, over three fields:
  SHA-256 of `zero join proof v1` and the handshake hash after message 2 is read (base64), the browser's own Noise key
  (base64), and `name`. The admit key is derived from the typed Secret Key (section 2), signs P inside the Noise wasm
  and is zeroed there; neither it nor that hash leaves the wasm.
- `endorsement` (E): check it under the admit public key, context `zero secret key`, over one field, the admit public
  key (base64), for the `network` message 2 gave (the list's), before using anything the Mac sent. E made for
  another of the user's Macs doesn't check. It doesn't check: close.
- 3b's code: SHA-256 of `zero join code v1` and the handshake hash once message 3 is written, read as eight
  big-endian u32s; the first below 4,294,000,000, mod 1,000,000, zero-padded to six digits. None below (about 1 in
  10^29): the join fails on both sides. Show it large; the member types it on their side.
- The handshake hash binds message 1's payload: a relay that swaps `key` for `ask` only lands the browser in the
  approval path, which still needs the member to type the code.
- The Noise wasm (web/noise) does all of the above: `noise_join_start`, `noise_join_second`, `noise_join_third`,
  `noise_join_code`, `noise_join_endorsed`; no other export signs or gives a hash. The typed key's bytes and
  the admit key are zeroized in it. Its tests and zerod's check one known-answer vector.
- Joined, the browser is a paired browser at Work: it calls ops on the same link, and later links as a paired browser
  does (a hello with its name and `kind: "browser"`, no code). The Mac's inbox gets a notice, `A browser joined this
  Mac`, and every paired device the `device` event (`added`).

**Refused** is always the Mac closing, nothing said. 3a: this Mac keeps no Secret Key (closed after message 1), or P
doesn't check. 3b: a request is open on this Mac already (closed after message 1). Both: 10 asks and failed proofs
in the past hour (closed after message 1). 3b also:
the member refuses; no one answers in 5 minutes; or the browser leaves (its ask is withdrawn). Zero's own build
ignores message 1's payload, as before: neither join is served there.

**Known limit:** anyone with the Mac's relay address can use the hour's 10, by asks or by failed proofs, and so block
both ways of joining for up to an hour. Pairing by a pair link on the Mac's own page still works.

**The ask** (3b): kind `approve`, title `A browser asks to join`, options `Admit…` and `Refuse`, `onThisMachine:
false`. Its body names the browser and says to type the code its page shows. It shows no code: the member types the
code from the browser's page, so a page whose handshake isn't with this Mac never matches. Admit is `answerAsk {ask,
option: 0, text: "<code>"}` (spaces ignored); `choose` option 0, or another code, answers "Type the code the
browser's page shows to admit it" and the ask stays open. A paired browser at Work answers it through the relay, or
the page on the loopback bridge. It closes in 5 minutes.

### What zerod doesn't defend against

zerod's own agents run as the same user as zerod. They can read the code file and the sign-ins' values
(`zerod/signins-secrets.json`, `slack.json`), and they can restart zerod (its socket's `restart`), which makes a
new code. So a code, and what zerod keeps in its home, is no safer than that user's files. The fix is agents under
another user or in a sandbox, later. What zerod does hold: no code is ever in an HTTP answer or made on a request,
and no network op returns or makes one.

Terminal (below) has two more:

- **Approve on this Mac's page takes no passkey.** Script in zerod's page on this Mac can call `terminalApprove` with
  no click at all, not only an agent with desktop tools. An Allow from a device elsewhere must be waiting.
- **One touch in a bad page is permanent.** No attestation tells an authenticator's key from any other. Script in a
  device's page can swap the key at enrolment: the user approves "Laptop asks" in good faith, and the key is the
  script's. At any later open, it can spend the user's one assertion on a replace (its own key on the row from then
  on) or on approving a device it joined. After that it needs no finger again. The second party proves that a person
  wanted Terminal on that device once, not which key. The pushes for "replaced its passkey" and "allowed <device>"
  are what shows it.
- Pushes go through the relay (the app's key where the relay has none). A Mac reached only by its tailnet page, with
  no relay, sends none: the inbox notes are all there is.

## Values typed in the page

"Sealed to the machine" is the path a value travels: zerod's bridge listens on 127.0.0.1 only and checks Host
and Origin, so a value typed in its page never leaves the machine. Only over that bridge does a paired browser send
one. A bridge bound to any other address, or a browser reached any other way, is refused both ops.

| Op | Fields | Result |
|---|---|---|
| `saveSignIn` | `signin`: `{"cli": "claude" \| "opencode", "kind": "apiKey", "label", "variable"? (OpenCode: the variable its provider reads, such as `ANTHROPIC_API_KEY`), "value": the key, "id"? (to replace an API key's)}` | the sign-in, without its value |
| `connectSlack` | `token`: Slack's user token (`xoxp-…`) | `{"github", "linear", "linearTeams", "slack": [{"team": {"id", "name", "domain"}, "channels"}]}` |

- The value is kept in a file only the user reads (`signins-secrets.json`, `slack.json`), and is in no answer, event,
  list or error.
- `saveSignIn` from a browser takes `kind: "apiKey"` only, and never replaces another kind of account. A Codex key
  isn't taken (sign Codex in by `codexSignIn`'s device code).
- Refusals: `{"ok": false, "error": "…"}`, such as Slack's own (`Slack auth.test: invalid_auth`).

## Sign-ins

A Claude account (a `/login` or a token) or a Codex account is made by its own CLI, run by zerod. The browser gets a page to open and,
for Codex, a code to type there. The token or login the CLI makes stays in zerod: it is in no answer, event,
list or error.

| Op | Fields | Result |
|---|---|---|
| `claudeSignIn` | `signin`?: `{"label"?}` | `{"id", "page"}`: Claude Code's own `/login` (`claude auth login`) runs in a folder of the account's own. `page` is its sign-in page, or `null` if none showed in 30 s. On this Mac, Claude Code opens the page in the default browser itself and finishes on its own when the page comes back; `signInCode` only if its page shows a code. Only on zerod's page on this machine (the loopback bridge): over a relay it is refused with `claudeSignIn isn't open to this device: …`, and so is the code for one |
| `claudeToken` | `signin`?: `{"label"?}` | `{"id", "page"}`: `claude setup-token` runs. `page` is its sign-in page, or `null` if none showed in 30 s. On this Mac, Claude Code opens the page in the default browser itself |
| `codexSignIn` | `signin`: `{"device": true, "label"?}` | `{"id", "page", "code"}`: `codex login --device-auth` runs. Open `page` and type `code` there. Either can be `null` if Codex showed none in 30 s |
| `signInCode` | `signin`: `{"id", "code"}` | `null`: the code the Claude page shows, typed into its CLI as one line |
| `deleteSignIn` | `signin`: the id | `null`. A `pending` one is cancelled: its CLI is stopped at once and its folder goes |
| `defaultSignIn` | `signin`: `{"cli", "id"}` | `null`: new tasks of that CLI start as that account |

- `label` names the account as it starts, so two accounts differ ("Work", "Personal"). Without one it's `Claude` or
  `Codex`; a `/login` without one is named by its email once signed in, and gets its plan and usage as the Mac's do. A Codex account still called `Codex` is renamed to its email when zerod next names Codex's accounts
  (as it starts); a label given stays.
- A sign-in starts `pending` in `signIns` and stays so until its CLI has signed in (15 minutes at most). Then it
  turns into an account, or goes.
- A code goes once. `signInCode` is refused for an id that isn't waiting for one, for a second code, and for a code
  that is empty, longer than 2048 characters or holds a line break or a control character. A wrong code ends the
  sign-in: start again.
- One that goes without signing in is listed in `signIns`' `failed` for ten minutes, by id: `{"cli", "reason",
  "at"}`. `reason` is in zerod's words, such as `Claude Code's sign-in ended without a token` or `the sign-in
  wasn't finished`, never what the CLI showed. A cancelled one isn't listed there.

## Ops for tonight's screens

| Op | Fields | Result |
|---|---|---|
| `hello` | | `{"version": 1, "pid": …}`; to a paired browser in zerod also `"relay"` (zerod is on a relay: Add device can work) and `"bridge"` (this connection is the loopback bridge, zerod's page on its own machine; `false` through a relay). Ask it first, to show what is off and why from the start |
| `list` | | `[Summary]`: every task, no items |
| `workspaces` | | `[{"id", "name", "glyph", "color"}]`, the user's order; `"zero"` is the default |
| `subscribe` | `"lazy": true` | `null`; then `session`, `change`, `board` events (below) |
| `recent` | `session` | `{"conversation": Conversation, "earlier": n}`: its latest items, `n` before them |
| `items` | `session`, `before` (an item id), `limit` | `[Item]`: the page before that item |
| `send` | `session`, `text`, `item` (your id for the message, optional) | `null` |
| `interrupt` | `session` | `null`: stops the turn |
| `start` | `provider` (`"claude"`), `prompt`, `workspace` (an id), `cwd` (optional: none makes a new folder), `images` (optional: paths from `upload`/`uploadDone`, as `send` takes them) | `{"session": id}` |
| `inbox` | | `null`; then `asks`, `ask`, `removed`, `output` events |
| `choose` | `ask`, `option` (index into `options`) | `null` |
| `cancelRun` | `ask` (a `run` ask that is `running`) | `null`: stops the command; the ask then ends as `stopped` (below). A device needs Work |
| `runPassword` | `ask` (a `run` ask with `askpass`), `text` (the password; none cancels) | `null`: the password goes to the run's `sudo` alone, never kept or logged. A device needs Work |
| `answerAsk` | `ask`, `option`, `text` | `null`: an option that takes words |
| `reply` | `ask`, `text` | `null`: a question's free answer |
| `decide` | `session`, `approval`, `choice` (a choice's `id`) | `null`: an approval in a conversation |
| `seen` | `session`, `answer` (the item id), `at` (seconds) | `null`: the user read the reply |
| `switchAccount` | `session`, `signin` (an account's `id` from `signIns`, of the task's agent) | `null`: the next message resumes the task as that account. Refused mid-turn (stop it first), for another agent's account or one still signing in |
| `switch` | `session`, `provider`, `model` (optional), `effort` (optional) | `null`: between turns, at once; during one, kept for the next turn (a row's `next`). A device needs Work. (`switchModel {agent}` answers `Zero doesn't know zerod-<id>` for these tasks: use `switch`) |
| `setPermissions` | `session`, `permissions` (`"auto"` or `"unrestricted"`) | `null`: from the agent's next start; during a turn, a row's `next`. A paired browser makes it at Work (a phone's grant, devices.rs PHONE), on the bridge and through a relay; an agent's `zero` never |
| `queue` | `session`, `text`, `images` (optional, as `send`), `item` (your id, optional) | `Queued` `{"id", "text", "images"?}`: sent between turns by zerod. Queueing releases a hold. A device needs Work |
| `unqueue` | `session`, `item` (the queued `id`) | that `Queued`. Refused once it has been sent. A device needs Work |
| `release` | `session` | `null`: a held queue goes on. A device needs Work |
| `archive` | `session` | `null`: the task and its workers leave the list (an `archived` change). A device needs Work |
| `unarchive` | `session` | `[id]`: the task back, and the workers that went with it, offline. A device needs Work |
| `archived` | `limit` (optional, 1000) | `[{"id", "task", "at" (ms), "workspace", "workers" (how many went with it), "parent", "quiet", "quietAt"}]`: archived tasks, newest first, not their workers. A device needs Watch |

Start with `list`, `workspaces`, `subscribe {"lazy": true}` and `inbox`. Open a task with `recent`.

## New task's pickers

What the Mac's New task offers, kept by zerod itself, so the pickers work with no Mac app.

| Op | Fields | Result |
|---|---|---|
| `projectFolders` | | `[{"path", "name"}]`: the project folders, in the order they were added |
| `addProjectFolder` | `cwd` (a full path), `name` (optional: the folder's own name if none) | the list after. Adding one that's there renames it. |
| `removeProjectFolder` | `cwd` (the path as listed) | the list after. The folder itself stays. |
| `browseFolders` | `cwd` (a full path; none is the user's home) | `{"path", "folders": [name]}`: the folders in it, by name, A to Z. To go in, ask again with `path` + `/` + a name |
| `claudeModels` | | Claude Code's `/model` list for the default Claude account: each `value` (the id to start with), `displayName`, `description`, and its effort levels as Claude Code gives them |
| `agentModels` | `provider`: `"codex"` or `"opencode"` | `[{"id", "name", "detail"?, "levels": [{"id", "name", "detail"?}], "defaultLevel"?}]` for Codex; `[{"id", "name", "provider"}]` for OpenCode |
| `settings` | | `models`: the models the user added, `[{"cli", "id", "name"}]`: list them after the CLI's own |
| `signIns` | | `{"signins": [{"id", "cli", "kind", "label", "plan"?, "pending"?}], "defaults": {cli: id}, "usage", "refused", "lastTurn", "failed": {id: {"cli", "reason", "at"}}}`: the accounts, never their values (`failed`: see Sign-ins). A sign-in's `id` can go in `start` as `signin`, or `switchAccount`; a `pending` one is still signing in, and no task takes it |

- `addProjectFolder` takes a folder that exists, by its full path. It keeps the real path, with `..` and links
  resolved. It refuses a relative path, a file, the whole disk and anything in a Zero folder. Each refusal is answered
  `{"ok": false, "error": "…"}`, and the list stays as it was.
- `browseFolders` lists folders only (not files, not links) under the user's home, never a hidden one (Zero's own
  folders are hidden). It refuses a path outside home, one with `..` in it, a hidden folder and a file. It needs Work.
- `start` takes `cwd` (a project's path; none makes a new folder in ~/Zero), `model` (an `id` or `value`), `effort`
  (a level's `id`), `permissions` (`"auto"`, or `"unrestricted"` as 62% of the user's tasks start) and `signin` (an
  account's `id`; none takes the default account).
- Claude's effort levels, when Claude Code gives none, are `low`, `medium`, `high`, `xhigh` and `max`.

## Images and videos

As a phone sends and reads them (device_ops.rs). A message's images are paths on the Mac: upload first, then `send`
(or `start`, for New task) with `images: [path]`. 22% of the user's messages carry one.

| Op | Fields | Result |
|---|---|---|
| `upload` | `name` (a file name: a path is cut to its name), `data` (base64) | the path it was kept at, in zerod's `uploads` folder |
| `uploadPart` | `upload` (a UUID of your own: 8-4-4-4-12 hex), `at` (a byte offset, a multiple of 192,512), `data` (base64, at most 192,512 bytes) | `null` |
| `uploadDone` | `upload`, `size` (the whole file's bytes), `name` | the path it was kept at |
| `downloadPart` | `path`, `at` | `{"size": bytes, "data": base64 of up to 192,512 bytes from at}` |
| `image` | `path`, `side` (optional: 600 unless asked, 2400 at most) | base64 of a JPEG no larger than `side`: an image, or a video's frame |

- One WebSocket message holds 16 MB at most, base64 included. Past it, the socket closes. Send anything over about
  10 MB in parts.
- A browser keeps 4 GiB of uploads at most, finished and in parts. Parts untouched for a day are dropped.
- `downloadPart` and `image` read only images and videos (png, jpg, jpeg, gif, heic, heif, webp, tif, tiff, bmp,
  mov, mp4, m4v, avi, mkv, webm, 3gp) in zerod's folder or a task's folder, by an absolute path. Anything else is
  answered `{"ok": false, "error": "Not a file a device may read"}`.
- A user item's `images` (Item, below) are such paths: show them with `image`, and give the whole file with
  `downloadPart`.

## A task's files

A task's folder (its cwd or worktree), read only (files.rs). zerod and Zero Dev only, for a browser at Work or
above, on the loopback bridge and over a relay; Zero itself refuses them all. Every `path` is relative to the
task's folder (`""` is the folder). Paths are resolved, links followed, and must stay inside the folder: never
`..`, an absolute path, `.git`, a Zero folder, or a folder of credentials (`.ssh`, `.aws`, `.gnupg`, …), in any
case. Nothing in the home's hidden folders or its `Library` is read either. The rule holds for the task's folder
too: a task working in `~/.ssh`, `~/.config/gh` or `~/.codex/worktrees/…` has every op refused. A refused path is
answered `{"ok": false, "error": "Not a file a device may read"}`.

| Op | Fields | Result |
|---|---|---|
| `taskChanges` | `session` | A `Changes` (below) |
| `fileDiff` | `session`, `path`, `base` (`head` or `turn`) | The file's `Change`, plus `oldText` and `newText` (both sides whole, when each is 48 KB at most; `""` for an added file's old side and a deleted file's new side), else `patch` (a unified diff, 3 lines of context, `--relative` to the folder), else `tooLarge: true` (a patch over 96 KB). None of them when `binary` (`size` is in `file`). A path with no change: `{"path", "patch": ""}` |
| `folder` | `session`, `path`, `ignored` (optional: show what git ignores, marked), `at` (optional: the last answer's `more`) | `{"path", "entries": [{"name", "kind": "dir" \| "file" \| "link", "size", "ignored"?}], "more": next at \| null}`: one level, folders first, then by name, 1000 a page; `.git` and refused entries left out |
| `file` | `session`, `path`, `at` (optional: a byte offset, the last answer's `more`) | `{"path", "size", "at", "text", "more": next at \| null}`: about 64 KB of text, cut after a line. A file with a NUL byte or not UTF-8: `{"path", "size", "at", "binary": true}` |
| `watchFiles` | `session`, `every` (optional: ms, 250 to 5000, 1000 unless asked) | `null`. From then on, `files` events for that task (Events). One watch per task per connection: a second replaces the first |
| `unwatchFiles` | `session` | `null`. The watch stops; it also stops when the connection closes |

A `Changes`: `{"repo": true, "folder", "head" (7 characters, null before the first commit), "files": [Change],
"more", "turn": {"item", "files": [Change], "more"} | null}`. `files` is against HEAD; `turn` is against the
snapshot kept with the task's last message that has one (`item` is that item's id; null when none). `more` is true
when there were over 2000 files (the first 2000 are given). A folder outside git: `{"repo": false, "folder"}`, and
`folder` and `file` still work.

A `Change`: `{"path", "status": "added" | "modified" | "deleted" | "renamed" | "copied" | "typechange", "insertions",
"deletions", "binary", "from"?}` (`from`: a rename's old path). Paths are relative to the task's folder; changes
outside it are left out. Untracked files count as added; ignored ones are left out.

- The watch looks at git's status (and each changed file's size and time) every `every` ms. A folder outside git
  isn't watched. The first look is done before `watchFiles` answers, so a change after the answer is heard.
- `taskChanges` and `fileDiff` write the folder's changed files into the repository's objects, as a snapshot does.
  The agent's index and HEAD are left as they are.

## Later

Notes and tasks saved for later (later.rs), as the Mac's Later page. Each op needs Work.

| Op | Fields | Result |
|---|---|---|
| `later` | `tool` (`list`, `view`, `save`, `edit`, `delete`), `args` | `list` (`query`?): the items, open first, then the newest, without their `artifact`. `view` (`item`: an `id` or its `zero://later/<id>` link, `version`?): one item whole. `save`: the item made. `edit` (`item`, `note`?, `artifact`?, `done`?, `keep`?: an agent's suggestion kept as the user's): the item after. `delete` (`item`): `{"deleted": true}` |
| `saveForLater` | `session` | the item: the task saved whole (`resume`), off the board until it's resumed |
| `resumeLater` | `args`: `{"item"}` | `{"session"}`: the task back on the board, its item done |

An `Item`: `id`, `note`, `artifact` (Markdown), `from` (the task that saved it), `task`, `workspace`, `links`, `files`,
`created`, `updated` (seconds), `saved` (ms), `done`, `suggested` (an agent's suggestion, not asked for), `version`,
`versions`, `link`, `resume` (a task saved whole: its session). A `later` event, no fields, says the list changed:
ask `list` again.

## Scratchpads

Markdown notes in folders, shared with every agent (pads.rs), as the Mac's Scratchpads page. One op, the MCP server's
tools by name. `pad` and `padPurge` need Work.

| Op | Fields | Result |
|---|---|---|
| `pad` | `tool`, `args` | By `tool`: `list` (`query`?, `folder`?, `workspace`?): `{"pads": [PadSummary], "folders": ["Work", "Work/2026"]}`, every workspace's pads unless `workspace`, the newest first; folders are every workspace's. `trash`: `{"pads": [PadSummary]}`. `read` (`pad`: an id or its `zero://pad/<id>` link; `section`?): a `Pad`. `create` (`title`, `folder`, `content`?, `workspace`: an id or name; Zero's if none): the `Pad` made; a title already in the folder gets a number. `write` (`pad`, `content`, `revision`?): the `Pad` after; with `revision`, refused if it changed since: "<title> changed since revision <r>; read it again (it's at <r2> now)". `rename` (`pad`, `title`), `move` (`pad`, `folder`: `""` is the top), `place` (`pad`, `workspace`), `restore` (`pad`): the `Pad` after. `delete` (`pad`): to the trash, `{"deleted": true}`. `folder` (`folder`: `"Parent/Name"`): `{"made", "folders"}`; with `remove`: `true`, an empty folder (no pad or file in it, its empty folders aside) removed, `{"removed", "folders"}`, else refused: "<folder> holds pads or files: move them out first". Both reach the other linked machines; a removal there only where the folder is empty. `find` (`query`): `[{"id", "title", "section"?, "line", "text"}]` |
| `padPurge` | `args`: `{"pad"}` | `{"purged": true}`: a trashed pad deleted for good |

A `PadSummary`: `id`, `title`, `folder` (`""` at the top), `link` (`zero://pad/<id>`), `updated` (seconds),
`workspace` (an id). A `Pad` adds `content` (Markdown), `revision` (a hash of the text) and `sections`:
`[{"slug", "title", "level", "line"}]`, its ATX headings outside fenced code, `slug` as GitHub makes anchors (repeats
numbered: `plan`, `plan-1`), `line` from 1. `zero://pad/<id>#<slug>` is one section's link. Every change (not `list`,
`read`, `find`) sends a `pads` event.

## Other Macs

The Macs in this one's network mirror their tasks here (federation.rs). The page asks for them with `"macs": true` on
`list`, `subscribe` and `inbox`; without it, only this Mac's.

- Another Mac's task, board row and ask: its id ends `@<that Mac's short id>` (8 hex), and `device` is that Mac's key.
  Its name is in `devices` (the entry whose `key` is `device`), else "The other Mac". Its `workspace` is that Mac's
  own: `workspaces {"device": key}` lists them.
- Its board rows come only in the `board` event (`subscribe` sends one at once), not from the `board` op.
- A Mac that is away: its board rows and asks leave; `list` keeps its tasks as last seen, with `"status": "offline"`
  and `"since"` (seconds; `null` for a Mac linked but not yet seen). A task `"offline"` with no `"since"` is offline
  on its own Mac (its agent isn't running there): its Mac isn't away. One over its day's budget: `"limitedUntil"`
  (seconds). A Mac back always sends a `devices` event: list again then. With `"macs": true` its tasks also come as
  `session` events, and a `board` event only if the board changed (none when that Mac has no board rows).
- An op on its task or ask (by its suffixed id, or `device`) goes to that Mac. Away, it is refused: "<name> is
  offline since HH:MM". A task's files (`taskChanges`, `fileDiff`, `folder`, `file`) go to that Mac by the suffixed
  `session`, read there if it grants them (a linked zerod at Work does; Zero never). `watchFiles` doesn't go:
  read another Mac's task's changes again instead. What this Mac's user may do there is at most what that Mac gives
  this one (`pairCode`'s `level` there): at Watch it is read only.
- The Devices page's Add a Mac is `pairCode`, `pairWith`, `tunnel` and `pairConfirm` (Linking another zerod,
  above), on the loopback bridge only. Its Macs come from `devices` (`"kind": "mac"`); Remove is `removeDevice`.

## A terminal on this Mac

A real shell on zerod's Mac, as the user, for a paired browser **elsewhere** (through the relay): the iPhone app's page
or a browser on another machine. zerod's page on its own machine (the loopback bridge) only lists and ends terminals;
every other op there is refused ("A terminal opens only from a device elsewhere…"). No phone, Mac or extension, and no
socket agents reach, makes any of these ops ("Unknown op" on zerod's sockets).

Each device allows Terminal once with a WebAuthn passkey (ES256, user verification required), made on Zero's console
(`https://console.withzero.dev`, the iPhone app's page too) or this Mac's tailnet page, for that host as its rpId. Its
own Allow only asks: a **second party** approves it, zerod's page on this Mac or another device that has Terminal (with
its own passkey). Script in the asking page holds its connection as well as the user does, so the device alone proves
nothing. **Approve on zerod's page on this Mac takes no passkey:** script in that page (the same `web/` build) can
call `terminalApprove` with no click at all, and an agent with desktop tools can click Approve. An Allow from a device
elsewhere must be waiting, and the pushes below are the sign. The passkey is then proved on **every** open with a fresh challenge: an agent can click in the user's
browsers; it can't give Face ID or Touch ID. The standalone build alone answers these ops (not Zero Dev).

| Op | Fields | Result |
|---|---|---|
| `terminalChallenge` | | `{"challenge"}`: base64url of 32 random bytes, for the next `terminalAllow` or `terminalOpen` on this connection, once, within 2 minutes |
| `terminalAllow` | `credential`: `{"id", "clientData", "authenticatorData", "publicKey"}` (`navigator.credentials.create`'s: the id as given, the rest standard base64; `publicKey` is `getPublicKey()`'s SPKI); `assertion`, to replace a passkey this device has: that passkey's, over the same challenge | `{"allowed": false, "waiting": true}`: waits 10 minutes for `terminalApprove` (a `terminals` event). Replacing one with its assertion: `{"allowed": true}`; without it, refused. Refused without UP and UV, for another challenge or type, another origin or rpId, or a key that isn't P-256. Noted and pushed |
| `terminalApprove` | `key` (the asking device's), `assertion` (from a device elsewhere: its own passkey's, over its challenge) | `null`: that device's passkey kept. zerod's page on this Mac approves with no assertion; a device elsewhere only with a passkey of its own; a device never approves itself. Noted and pushed |
| `terminalForbid` | | `null`: this device's passkey forgotten, its terminal ended. Anywhere, no passkey |
| `terminalOpen` | `size`: `{"cols", "rows"}`, `assertion`: `{"id", "clientData", "authenticatorData", "signature"}` (`navigator.credentials.get`'s, base64) | `{"at"}`: the device's terminal, opened or attached again; its kept output (up to 256 KB) follows as `terminalOutput` from `at`. Checked: the challenge, `webauthn.get`, UP and UV, the credential id, the origin and the rpId hash it was allowed with, the signature. A refusal is noted in the inbox |
| `terminalInput` | `data`: base64, at most 64 KB | `null`: typed into the shell. Only on the connection that opened it |
| `terminalResize` | `size`: `{"cols", "rows"}` (2 to 1000) | `null` |
| `terminalAck` | `at`: the offset just past the last byte written | `null`. zerod sends at most 256 KB past the last ack, then stops reading the shell (its program waits). Ack every 64 KB or so |
| `terminalEnd` | `key`? (a device's; this one's if none) | `null`: ended. Anywhere, no passkey |
| `terminals` | | `{"open": [{"key", "name", "since"}], "waiting": [{"key", "name", "since"}]}`: the terminals open (the band every page shows) and the Allows waiting for approval |

Events, to the connection that has the terminal alone: `terminalOutput` (`at`, `data` base64) and `terminalEnded`
(`why`: `exited` with `code`, `ended`, `detached`, `idle`, `access`, or `elsewhere` when another page of the device
opened it). To every subscriber: `terminals` (ask `terminals` again). An Allow, an approval, a replace, an open and
each refusal also push to the user's phones and pages, sealed for each. Each push has its own collapse id, so a
later one never takes an earlier one's place. A device's refusals push at most once a minute; the inbox notes each.
A push the relay refuses is tried again; one it can't send goes to the app's key, where there is one.

- The shell is the user's login shell in their home, with a clean environment (`TERM=xterm-256color`), on a tty of its
  own. zsh keeps no history there; another shell is given `HISTFILE=` (a profile that sets one wins).
- A page that leaves (its link drops) detaches: the shell keeps running for 10 minutes, then ends. With nothing typed
  for 30 minutes it ends too, as it does when zerod stops or restarts, or the device or its access is removed.
- Nothing typed or shown is kept: no event to another connection, no transcript, inbox text or log line holds it.

## Shapes

`Conversation` (model.rs): `id`, `provider`, `cwd`, `title`, `label`, `workspace`, `model`, `effort`, `status`
(`starting`, `idle`, `working`, `waiting`, `offline`, `failed`), `turn`, `error`, `items`, `approvals`, `questions`,
`seq`, and more the UI can ignore. A `Summary` is a Conversation without items, plus `attention`: `needsYou`,
`limited`, `stuck`, `failed`, `blocked`, `working`, `answer` (a reply to read), `idle`. The name to show is `label`,
else `title`, else the folder's last part.

A Summary's `parent` is its lead's session id when it's a worker (`null` for a top-level task): the sidebar nests a
worker under its lead. A `board` event's rows (board.rs `Row`) are top-level tasks; each row's `team` lists its
workers as `Member`s: `session`, `state`, `now` (what it's doing), `needs` (what it waits on), plus `place`, `path`,
`asks` and `queued`. A row's `workers` is how many it has. A row's own `queued` is its `[Queued]`, in order, and `held`
(true when Stop met a queue that wasn't empty) says they wait for `release`; both are left out when empty or false. A
row's `next` `{"provider"?, "model"?, "effort"?, "permissions"?}` is what was picked during a turn, for the turns
after it. A Conversation's `permissions` is what its agent may do without asking (`auto`, `unrestricted`); its `signin` (absent: its agent's default account) is the account it runs as.

`Item`: `{"id", "turn", "status": "running" | "done" | "failed" | "declined", "at": ms, "kind": {"type": …}}`:

| `kind.type` | Fields |
|---|---|
| `user` | `text`, `images`, `sent` (your `item` id from `send`) |
| `agent` | `text`, `finalAnswer` (the turn's answer, against commentary while working) |
| `reasoning`, `plan` | `text` |
| `command` | `command`, `cwd`, `output`, `exitCode`, `durationMs`, `description` |
| `fileChange` | `changes: [{"path", "kind", "diff"}]` |
| `tool` | `name`, `detail`, `output` |
| `notice` | `text`, `error` |
| `table` | `title`, `columns`, `rows` |

A conversation's `issues` (absent when it has none) are the rows a lead keeps with `zero issue`, one per ticket, in
the order first set. An `Issue` (model.rs): `ticket`, `state` (`you`, `over`, `working`, `waiting`, `parked`,
`done`), `text`, `since` (ms: when it came to this state), `onYouMs` (its time on the user before this stretch),
`updated` (ms: when its agent last set it), and when set: `needs` (what it needs from the user), `pr` (a link),
`fields: [{"name", "value"}]` (the lead's own columns, in the order first given), `history: [{"state", "text",
"at"}]` (its steps, oldest first; a `board` row's issues leave it out).

An `Approval` (in `conversation.approvals`): `id`, `item`, `kind` (`command`, `fileChange`, `tool`), `title`,
`command`, `cwd`, `reason`, `changes`, `choices: [{"id", "label", "kind": "allow" | …}]`.

An `Ask` (ask.rs): `id`, `kind` (`question`, `choice`, `approve`, `run`, `note`, `message`, `permission`), `title`,
`body`, `options`, `state` (`waiting`, `pending` (answered, in its 2 s take-back), `running`, `answered`, `declined`,
`expired`), `answer`, `choice`, `blocks`, `agent: {"name", "label", …}`. An ask belongs to the task whose id follows
`zerod-` in `agent.name`. An open ask is `waiting`. A `run` ask also has `command`, `cwd`, `output` (so far; `output`
events add to it) and, once it has ended, `exitCode`. One whose end Zero doesn't know has `status: "lost"`, no
`exitCode` and an empty `output`. One the user stopped (`cancelRun`) ends `answered` with `status: "stopped"`, its
output kept and no `exitCode` (or the signal's), and its agent is told the user stopped it. While its `sudo` waits for
the user's password (a Mac's zerod only), a running `run` ask has `askpass`: what to say over a password field, in
zerod's own words (`runPassword`).

An ask that copies a conversation's request (bridge.rs) also has `request`: on a `permission` ask, the id of the
approval in `conversation.approvals` it copies; on a provider question's ask, `<question id>#<field id>`. Other asks
have none, except Zero's own attention note (`kind` `note`), whose `request` is a fixed marker, not an id. Answering
the copy or the original settles both.

## Events

| Event | Fields | Do |
|---|---|---|
| `session` | `conversation`, `earlier` | Replace your copy of that task whole |
| `change` | `session`, `seq`, `change` | Apply `change` to your copy if `seq` is one more than yours; otherwise ask `recent` again |
| `board` | `rows` | The sidebar's states, ready made (board.rs); optional |
| `asks` | `asks` | Every ask, once, after `inbox` |
| `ask` | `ask` | Add or replace that ask |
| `removed` | `ask` | Drop that ask |
| `output` | `ask`, `chunk` | Append to a `run` ask's output |
| `later` | | Later's items changed: ask `list` again |
| `pads` | | A scratchpad changed (by anyone, this page too): ask `list` and `trash` again, and `read` the open pad; keep text not yet written, and compare revisions |
| `devices` | | A device was paired or removed: ask `devices` again (after `subscribe`) |
| `device` | `change` (`added` or `removed`), `name`, `kind` (`browser`, `phone` or `mac`), `at` (seconds) | A device was paired or removed: show it. Only what `devices` lists to this device: sent to a paired browser's connection (subscribed or not); about a Mac (`"kind": "mac"`) only on the loopback bridge; zerod only |
| `signins` | | The accounts changed: one was added, removed, renamed, signed in or failed. Ask `signIns` again |
| `files` | `session`, `paths` | Files in that watched task's folder changed (relative paths, at most 1000): ask `taskChanges`, and again for an open file or diff. `paths: []`: HEAD moved (a commit, a checkout) or a new message's snapshot was kept, so `taskChanges` (`head` and `turn`) changed |

Anything else (`uses`, `left`, …): ignore it.

`change.type`, and what it does to the conversation (`Conversation::apply` in model.rs is the reference):

| `type` | Fields | Effect |
|---|---|---|
| `item` | `item` | Add it, or replace the item with its id |
| `delta` | `item`, `text` | Append `text` to that item's `text` (user, agent, reasoning, plan, notice) or `output` (command) |
| `status` | `status`, `turn`, `error` | Set them |
| `title` | `title` | Set it |
| `named` | `label`, `ticket` | Set them |
| `approval` | `approval` | Add or replace in `approvals` |
| `resolved` | `approval` (id) | Remove it from `approvals` |
| `question` / `answered` | `question` / id | The same for `questions` |
| `placed` | `workspace` | Set it |
| `issue` | `issue` | Replace the row in `issues` with its `ticket`, or add it at the end |
| `archived` | | Drop the task |
| `thread` | `thread`, `model`, `effort` | Set them |
| `switched` | `provider`, `model`, `effort` | Set them: the task goes on with that agent |
| `permitted` | `permissions` | Set it |
| `signedIn` | `signin` | Set it: the account the task runs as from its next start |

Every change raises `seq` by one, including ones you ignore. The agent's reply streams as one `item` (an `agent`
item, `running`), then `delta`s, then the same `item` again `done`.

## Through a relay (a browser elsewhere)

`zerod serve --relay URL` also puts zerod on a relay (`apps/relay`): `ws://127.0.0.1:<port>` for one run on
this machine, or `wss://relay.withzero.dev`; any other relay stops it at start. It prints a pair link for a
browser elsewhere, once, good for 5 minutes and one browser:

```
zerod: a browser elsewhere pairs with zero://pair?relay=…&mac=…&key=…&code=… (once, for 5 minutes)
```

`relay`, `mac` (zerod's id there), `key` (base64 of zerod's X25519 public key: pin it) and `code`, each
URL-escaped. Without `--relay` there is no relay socket; its id and key are kept in its home for the next run.

- **The browser's key**: WebCrypto X25519, not extractable (`generateKey({name: "X25519"}, false, ["deriveBits"])`),
  kept in IndexedDB like the bridge's ECDSA key. zerod knows the browser by its public key (`exportKey("raw")`,
  32 bytes). A browser without X25519 in WebCrypto can't pair this way: say so, keep no key in the clear.
- **The socket**: `new WebSocket(relay + "/phone/" + mac)`, binary frames (`binaryType = "arraybuffer"`). The relay
  refuses it while zerod isn't on it: try again after a moment.
- **Noise_XX_25519_ChaChaPoly_SHA256**, the browser starting it, in `web/noise`'s wasm (a new instance per socket;
  `cargo build --release --target wasm32-unknown-unknown` there). Its exports: `alloc(len)`/`release(ptr, len)` for
  bytes in, `noise_out()` for where the last answer is (its length is what the call returned; -1 is refused, and the
  session is over):
  1. `noise_start(public, ephemeral, pinned)`: the browser's public key, 32 bytes of `crypto.getRandomValues`, the
     link's `key`. Send what it gives (message 1).
  2. `noise_second(ptr, len)` on the first frame back. -1 if it isn't from the pinned key: close, send nothing more.
     Otherwise it gives zerod's ephemeral key: `deriveBits({name: "X25519", public: <that key, imported raw>},
     privateKey, 256)` is the only use of the browser's private key.
  3. `noise_third(se, ptr, len)` with those 32 bytes and the hello, UTF-8 JSON: `{"name", "kind": "browser",
     "code"}` (the code only when pairing; a paired browser comes back without one, and is served by its key if it
     sends its used code). `name` is the browser and system, kept as `renameDevice` keeps one ("Browser" if none
     is left). Send what it gives.
  4. Then one JSON line per message, the ops and events of `/ws` (no `auth`: the handshake proved the key).
     `noise_seal(ptr, len)` gives the frames to send, each a 4-byte big-endian length then the frame; send each as
     its own WebSocket message. `noise_open(ptr, len)` on each frame back: the whole line, -2 while more pieces
     follow, -1 if it doesn't open. Skip empty frames.
- **Refused on this path**, whatever the level: a value typed in the page (`saveSignIn` with a key, `connectSlack`,
  `claudeSignIn` and its code): those cross only the loopback bridge (above). MCP servers' `saveMcpServer` and
  `deleteMcpServer` are refused whole, with or without a value: "Only on the Mac: saveMcpServer". The rest is as on
  `/ws`.
- `web/noise/browser/remote.mjs` does all of this in headless Chromium, Firefox and WebKit against a local relay.

## The fake agent (for the checks)

`zerod serve --fake-agent` starts no real CLI: every task's agent is a script inside zerod, speaking Claude
Code's protocol. It keeps reading while it replies, and runs messages in order. What it does, by what the message
says (case doesn't matter):

| Message contains | It does |
|---|---|
| anything else | Streams `Fake reply to: <the message's first line>`, a word every 40 ms |
| `ask me` | Asks first: a `choice` ask in the inbox, `Shall I go on?`, options `Yes` and `No`. Then replies `You chose <option>.` |
| `approve me` | Asks to run a command, as Claude Code asks for a tool: an `approval` in `conversation.approvals` (kind `command`, title `Run rm -rf build`, choices `allow`, `deny`, `stop`), and the task's status is `waiting`. After `decide`: `You allowed it.` (allow) or `You denied it.` (deny, stop) |
| `slow` | Streams `A slow reply: word1 … word38 the end.`, a word every 250 ms (about 10 s) |

- `interrupt` during a reply stops it where it is: no more deltas, the reply's item turns `done` with the words so
  far, a `notice` item `Interrupted` follows, and the status goes `idle`.
- The task's `permissions` (`auto` or any other) don't change any of this: the fake asks whatever it's started with.
- An ask's answer is `pending` for 2 seconds first (the user can take it back), so `You chose …` comes about 2 s after
  `choose`. An approval's `decide` has no such wait.
- Each reply ends as an `agent` item with `finalAnswer: true` (set by the turn's result).
- `claudeModels` answers a fixed list, as web/mock/server.ts does: `default` and `opus` (efforts `low` to `max`),
  `sonnet` (`low`, `medium`, `high`) and `haiku` (none). Claude Code is never started for it.

## Starting it for the checks

```sh
make standalone        # builds build-beta/zero-beta, with web/dist built in (run bun run build in web/ first)
build-beta/zero-beta serve --fake-agent --port 47301 --web web/dist \
  --home build-beta/e2e/zerod --socket build-beta/e2e/zerod.sock --cli-socket build-beta/e2e/zero.sock \
  --code-file build-beta/e2e/code
```

- `--home`, `--socket`, `--cli-socket`: a throwaway home, so runs share nothing with `~/.zero`. Delete
  `build-beta/e2e` before each run for a fresh state. Keep the sockets' paths short (macOS caps them near 100 bytes).
- `--code-file`: the pairing code is also written there (6 digits, owner-only), so the run reads it without a
  terminal. It is ready once the file exists; the server is listening by then.
- `--web DIR` serves that folder instead of the files built in, so a UI change needs no rebuild of zerod.
- `--port 0` picks a free port; the line `zerod: open http://zero.localhost:<port> …` on stdout says which.
- Stop it with SIGTERM.

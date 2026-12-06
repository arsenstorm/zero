# Zero as a mesh (draft, 2026-11-29)

Not final: permissions, security and the orchestration model are open. Each decision below gives the options, the
pick for now (provisional) and what it blocks.

## The idea

The user adds machines to Zero, and nearly everything is shared across them: MCP servers, agent sign-ins,
integrations, workspaces, loops, scratchpads, and codebases as a first-class thing, so two machines can work on one
codebase at the same time. No machine is the centre: each holds the shared state and goes on when the others are away.

## Four kinds of shared state

"Shared" is not one thing. Each kind has its own rule.

| Kind | Examples | How it is shared |
|---|---|---|
| Config | MCP servers, workspaces, loops, settings, integrations' setup, pads | Replicated to every machine, merged per key |
| Membership | which machines are in | Replicated, but signed: a removed machine can't admit itself or others again |
| Live work | tasks, conversations, asks, approvals | One owner machine each; others see it and act on it through the owner, never merge it |
| Codespaces | a project's files and history | Zero-backed git: replicas on each machine, Zero's own history beside the project's |

Secrets (sign-ins, integrations' tokens) have the shape of config but are a separate decision (below).

## Config: replicated, merged per key

- Every change is an op: key, value, a hybrid logical clock (HLC) and the machine that made it, signed with its
  device key. Each machine keeps the ops and folds them into its state.
- Merge: last writer wins per key, by HLC, ties by machine id. Sets (a workspace's MCP servers) are add/remove sets,
  so two machines adding different servers keep both.
- Sync: when two machines meet (the tunnel, later direct), they swap version vectors and send what the other lacks.
  Order and duplicates don't matter: the merge is the same whatever arrives when.
- Only ops that count move a machine's clock, and none more than 60 s ahead of now. An op by a machine that isn't a
  member, and that no member adopted, is not kept or sent on; a few (at most 1024) wait for an adoption.
- Pads are text: a pad is one key, and a write against an old revision makes a conflict copy, as pads.rs guards
  revisions today. A real text CRDT later, if conflict copies are common.

## Membership: networks pair with networks

- No levels (the user, 2026-11-29): every machine in a network is a full member. Any member may add a machine, remove
  one, and holds the shared secrets.
- Pairing joins two networks, not two machines. Any machine selects Add machine and takes another machine's pairing
  code; the two networks become one, and every machine in either trusts every machine in both. A new install is a
  network of one, so adding a fresh Mac is the same step.
- The join is an op with two parents (each network's latest ops), signed by both pairing machines over their Noise
  handshake's hash, which proves each holds its key. Every machine checks every member's chain back to a first op.
- Ordered by hash links, not by clock: each op names the ops it follows (their hashes). A clock can be set back, so
  last-writer-wins by time would let a removed machine backdate an op. A removed machine's ops that don't come before
  its removal in the hash order count for nothing everywhere: they are never heads, and a removal it makes after its
  own removal removes no one. Every machine keeps every op that checks, whoever made it and whatever it had heard
  when it came, so machines that hold the same ops agree on the members. Until a checkpoint (open) bounds them, what
  a removed machine sends a member that hasn't heard of its removal is kept and passed on by every member.
- Every removal counts, except one its author makes after its own removal (it follows that removal). A machine a
  removed machine brings in by a backdated join can remove (fail safe, as the removed machine can itself by
  backdating); it is never a member, admits no one, and reads nothing. A removed machine that removes the members
  who removed it gets nothing back: all of them are out, and the user pairs the machines again.
- A machine's standing in the first pass is its signing key's: a record naming another machine's X25519 key, which
  anyone can sign, hides no one. The fold still has two identities with one X25519 key, admitted at once, as
  neither member.
- A machine never a member (one only a removed machine brought in) is treated as a removed one: its ops are no
  heads, and its admissions aren't sent on. Its removals count, as every removal does.
- A node acts on a change (tells its links, sends it) only once it is saved; a change it can't save is undone in
  memory.
- A removal that counts for nothing (one made after its author's removal) isn't sent on. A removed machine's cost is
  bounded only by its window: the ops it gets into a machine that hasn't heard of its removal are kept by every
  machine for good. Links end the window; there is no count or byte cap.
- A save stages every file before it moves any over the old one: one that can't be written leaves the folder as it
  was.
- A removed machine is told its removal by its signing key, never by a record naming its X25519 key.
- Removal closes the removed machine's live links at once, not only its next connect. Two machines that remove each
  other at the same time are both removed (the same answer on every machine).
- When two networks join, their config merges by the usual rule (last writer wins per key); for a key both set, the
  machine that took the code is asked which to keep (open).
- Secrets a removed machine held are not un-shared by removing it: removal must rotate them (see Security).
- A removed machine can still remove others by backdating a removal (without a clock, a backdated removal can't be
  told from one made at the same time). Rule (provisional): removals that conflict remove both. It fails safe: the
  removed machine gains nothing (no admission, no join, no new secret), but it can break the network up, and the user
  pairs the remaining machines again. Alternatives: a tie-break (one of two mutual removers stays), or a second
  member's countersignature on a removal once the network has three or more machines.
- A removed machine comes back only with new keys.
- Config: only ops by current members count, so a removed machine's backdated op never wins. So that removing a
  machine undoes nothing the user set on it, the machine that removes it adopts, in the same step, every op of the
  removed machine that wins in its view: an adopt op names the op's hash, and the op keeps its own clock and signer.
  It isn't re-signed at a new clock, which would beat a newer write the remover hadn't seen. An adoption counts
  while its adopter is a member.
- Phones are members of the network too (the user, 2026-11-29), orchestration only: agents can't run on a phone, so
  its Runs agents is off for good. A phone is connected to the network, not to one machine: it reaches whichever
  member it can, and sees and acts on every task. Its keys and records must work in CryptoKit (Curve25519.Signing is
  Ed25519; X25519 as today).
- A phone is a light member (phase 8, build-dev/mesh/phase8.md): its record's first byte says it's a phone, an Admit
  op admits it, and it holds no log, signs no op but its record, and gets no secret. Every op a phone signs is
  refused when it arrives. The phone takes a Mac only by signed ops, never by a list: each Mac's keys from its own
  record (in its genesis or admission), and a link to the Macs it was admitted among (its roots) through signed
  admissions and joins. A removal reaches it as the signed Remove op, kept once a Mac its roots reach signed it. It
  uses only the Macs its roots reach through Macs no kept removal names, and with none left it needs adding again. A
  removed Mac can so deny a phone the Mac it removes, never capture it: that Mac's own removal stops the phone using
  it, and every Mac only it brought in. Taint never climbs back to the roots: the Mac the user scanned vouched for
  them when the phone trusted it. The accepted cost: an honest Mac added after the phone's admission only through a
  Mac later removed stays unused, until the phone is added again. The phone keeps every op (in its Keychain group,
  across launches) and works out what it may do from all of them, so the order it hears in changes nothing. It may
  still dial a Mac it no longer uses, only to read its network event: it sends that Mac nothing past the handshake
  (no op, no answer, no word) and closes. Which Mac it may use is asked again before each word it takes.
- A phone dials the Macs it may use side by side and links to the first that tells it the network and is still
  usable; it then reads every other Mac it may use or read. A claim on the Mac it's linked to closes that link.
  Its old tunnel pairing (made from the same QR, its fallback) follows the same rule: once a kept removal names the
  Mac it scanned, nothing goes to that Mac the old way, from the app or its extensions, and that Mac's pushes show
  one fixed line ("Zero: open the app"): none of its words, no buttons, no task opened. iOS can't drop a push
  without a new capability, and a push that skips the Notify extension still shows the Mac's own alert text.
- Every Mac takes the phase 8 build before `mesh.phones` goes on, and no Mac goes back to an older build after the
  first phone is admitted. A build before phase 8 refuses a phone's record, so it refuses the Admit op and every op
  after it, which names it: that Mac falls behind its network for good, and a Mac taken back to such a build can't
  open its mesh folder (it checks every op again). zerod enforces the first part: each Mac says it runs the phase 8
  build (`machine/<k>/phones`), and the switch stays off while any Mac hasn't. It can't detect the second.

## Live work: one owner each, picked by Zero

- Zero picks the machine a task runs on (the user, 2026-11-29): one that may run agents, has the codespace, and has
  room (memory, load). The user may still name a machine.
- A machine can be orchestration only: it assigns tasks and watches them, and never runs an agent. A switch per
  machine, Runs agents, on by default.
- A task runs on one machine: its process, its working copy, its transcript. The owner is part of the task's record.
- Every machine sees every task (its summary and conversation, streamed from the owner).
- Words, answers and approvals for a task go to its owner, from any machine. If the owner is away, they wait in the
  sender's queue and go when it is back. Control (stop, interrupt, pause, archive) fails at once instead. An answer
  is dropped once its ask has closed; the first answer to reach the owner wins.
- Ids are global (`<machine>:<id>`) and a move never renames a task; today's `@device` suffix goes.
- The owner is a signed record (task, epoch, owner). A planned move: the owner signs epoch + 1. A forced move (the
  owner is away): the user's word, and the old owner, back, sees a higher epoch and stops. Ranked like envelopes
  (removals first, then epoch), so a removed machine's huge epoch never keeps a task.
- A machine's room (memory, load, agents running) travels as a beacon on its links, not as config.
- At each turn's end, a snapshot of the task's folder, and the turn's history copied to the machines that run agents,
  so a forced move's files match its conversation.
- Today's base: federation.rs already mirrors and steers paired Macs' tasks (summaries, board, asks), but queues
  nothing.
- Design options with provisional picks, for the user: build-dev/mesh/live-work.md.
- Moving a task to another machine is an explicit step (provisional): the conversation moves (handoff.rs already moves
  one between CLIs) and its work moves with the codespace.
- Why not merged: two machines resuming one task would start two processes on one thread (resume's lock is per
  zerod).

## Codespaces

A codespace is a Zero-backed git repository (the user, 2026-11-29): the project's own git history, backed by a second
git history that Zero keeps, for agent safety and fine-grained reverts.

- The project's history: the git repository as the user knows it (branches, commits, a remote if it has one).
- Zero's history beside it: every agent step's change committed in a repository of Zero's own (as snapshots.rs keeps
  a folder's state for rewind today), so any step can be reverted, whatever the agent did to the project's history
  (a force-push, a reset, a deleted branch).
- Every machine that runs agents keeps a replica of both, synced over the mesh's encrypted links. A remote such as
  GitHub is optional.
- Each task works in its own working copy (a worktree and branch) on the machine Zero picked, so two machines work on
  one codespace at once and meet in git.
- Open: how replicas sync (git's pack protocol over the mesh link), what happens when two machines move one branch,
  how a codespace is first made from a folder or a remote.
- Cost: much of Zero is keyed by an absolute path today (a task's cwd, Claude Code's folder named from it, workspace
  folders: the app's projects list; zerod's workspaces hold no folder). Those keys become (codespace, machine, path).
  The store inventory (build-dev/mesh/inventory.md, 2026-11-30) counts 36 keys that hold an absolute path, 20 of
  them a task's folder.
- Design options with provisional picks, for the user: build-dev/mesh/codespaces.md.

## Threat model (provisional picks)

| Attacker | In scope | What it may learn or do |
|---|---|---|
| The relay, and anyone on the network | Yes | Sees who talks to whom and how much; never content, never a secret |
| A removed machine | Yes | Keeps what it held before removal; gets nothing new; can't come back or admit others; until a checkpoint, can make every member keep what it sends one that hasn't heard of its removal |
| A stolen machine (locked) | Yes | The Keychain guards its keys; removal plus rotation ends its reach |
| A stolen machine (unlocked) | Partly | Everything that machine holds; removal plus rotation limits the damage after |
| A member that lies (a compromised, still-admitted machine) | No, for now | Everything: with no levels, every member is fully trusted. Removal and rotation are the answer |
| Agents on a member machine | Yes | As today: an agent's connection is never bound to a device, so it can't admit, remove or read a secret |

## Security (open)

- Identity: each Mac's mesh keys are its own: a signing key and an X25519 key for the mesh alone, not the tunnel's
  (the key phones pin), both random. A Mac that comes back after a removal gets new keys for both; its phones stay
  paired.
- Where: zerod's Keychain item "zerod mesh" (service Zero integrations), beside the tokens' item, holds the keys
  and the node folder's record; the folder is ~/.zero/zerod/mesh (log, config, envelopes, outbox). Mesh secrets
  live only in vault.rs's items, never in an item written through /usr/bin/security (any process of the user's
  can read those).
- Start: zerod opens its node at start, or makes a network of one. A folder that doesn't open, a record with no
  folder, a folder with no keys, or an item it can't read: the mesh stays shut and says why; never a new network
  over them. mesh.node in settings.json (on unless set) turns it off at the next start. The mesh op gives this
  Mac's identity, network, members, and why it didn't open; phones can't make it.
- Every signature names what it is for and the mesh it belongs to (a context string), over the exact bytes that
  travel; nothing is parsed before its signature checks.

- Secrets at rest: each machine's own Keychain item (vault.rs), as today.
- In transit: a secret op is sealed to each member's public key, so the relay sees nothing.
- Newest value: an envelope sealed after more removals is newer than one sealed after fewer, whatever its
  generation, so a rotation after a removal replaces every earlier value. An envelope names every removal that
  counts which its sealer knew of; a value is stale only for a removal that counts, of a machine that was a member,
  which the envelope doesn't name.
- Who gets secrets: every member (no levels).
- Sign-ins across machines (the user, 2026-12-06: shared, research in build-dev/mesh/signins-shared.md): a value
  alone (a Claude Code token, an API key) is copied to every linked Mac, zerod to zerod over the tunnel's link
  (`peerSignIns`), kept in each one's own store; a removal or a rename (the later wins) follows. A Claude /login has
  one holder, the machine it was made on: only its Claude Code renews it, and the others get its access token alone
  (no refresh token), each new one at once. A copy's task refused at a 401 asks the holder and carries on as the same
  account once the new token comes (a minute at most), else it switches as any signed-out account. Removing a copy
  never signs out (that would revoke the holder's token). Codex's ChatGPT login stays on its machine for now.
- A lost machine: remove it, then rotate every secret it held. Zero can rotate integrations' tokens it issued; a
  CLI's sign-in needs signing in again.

## Transports (phase 2, 2026-11-30)

- A link's first Noise message carries "zero mesh link v1" as its payload, in the clear and in the handshake hash. A
  first message with no payload is the tunnel's, as before. A changed marker fails the handshake.
- Links and the tunnel share one relay socket (/mac/<id>) and the direct port. On the relay, past 32 conns in their
  handshake the oldest is closed for the new one, for phones as for members; at most 64 conns. The direct port keeps
  refusing new conns past 16 handshakes.
- A machine's own keys (machine/<k>/...) count only when k signed them.
- Each Mac writes where it is reached (machine/<k>/reach: relay, Mac id, private and Tailscale addresses, no global
  IPv6), only when it changes. The lower signing key dials; a dial tries the addresses on near networks first, then
  the relay.
- A link sends in full only when the other's echo differs from what it would send; every 60 rounds (5 min) it sends
  in full anyway. Each side says its echo every round; a link that hears nothing for 60 s ends, and the dialer dials
  again (backoff from 5 s up to 60 s).
- Switches in settings.json: mesh.node (on unless set), mesh.links (on unless set), mesh.devRelay (Zero Dev only, off
  unless set).

## Permissions

- None between machines: every member is fully trusted (no levels). A machine's only switch is Runs agents.
- People (a second user) are out of scope for the first version.

## Decisions

| # | Decision | Options | Pick for now | Blocks |
|---|---|---|---|---|
| 1 | Task owner when its machine is away | wait for it / move by hand / fail over by itself | wait, or a forced move by the user's word, the old owner fenced by epoch (default, 2026-11-29; fencing 2026-11-30) | the live-work model |
| 2 | Merge rule for config | last writer wins per key / ask on conflict | last writer wins (config only; membership is hash-ordered) | the replication module |
| 3 | Who holds secrets | every machine / none (sign in per machine) | every machine (no levels, 2026-11-29) | secrets sync |
| 4 | Sign-ins | copy / per machine | values copied over the link; Claude /login: one holder, access-only copies (2026-12-06); Codex next | AGENTS.md's sign-in rule |
| 5 | Pads | conflict copies / text CRDT | conflict copies | pads sync |
| 7 | Config conflicts when two networks join | ask on the machine that took the code / last writer wins | ask (open) | the join op |
| 6 | Transport | relay first, direct later / direct only | relay first | nothing tonight |

## Order of work

1. (Done 2026-11-30.) Inventory of every store in zerod and the app: where it lives, its key, who writes it, its kind, and every key
   that is an absolute path.
2. A test harness: several zerods in one test over in-memory links, with partitions, reordering and duplicates.
3. The replication module (ops, HLC, merge, anti-entropy), standalone, proved by convergence tests.
4. One consumer with no secrets and no paths (loops or MCP config), behind `--features dev`.
5. Sign-in research (each CLI's docs and files; no provider calls).
6. Then: live-work routing, secrets sync, codebases (design first).

Security first (2026-11-29, the user's direction): the threat model, signing identity, the hash-ordered membership
log, the mesh link's membership check, sealed and signed envelopes for secrets, and a three-machine harness with a
middleman that carries every byte, come before the replication of config.

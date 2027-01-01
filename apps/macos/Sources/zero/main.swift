import Foundation
import ZeroCore

func stderr(_ message: String) { FileHandle.standardError.write(Data((message + "\n").utf8)) }
func fail(_ message: String, _ code: Int32 = 1) -> Never { stderr(message); exit(code) }
func usage(help: Bool = false) -> Never {
    let text = """
        usage:
          zero ask     "short question?" [--option A --option B ...] [--body "details"] [--title T] [--code 'command or snippet'] [--block] [--about "#heading"]
                       [--why "why the first option"] [--context "more, folded"] [--image "path|caption" ...]
                       the question is one line (about 12 words); the details the user may need go in --body
                       --option "Label|what it leads to": the card shows, in a line, what picking it does
                       --why: why you recommend the first option, a line; --context: more to read, folded under Details
                       --image: up to 4 pictures the decision is about (before/after, option A/B), open on the card; also approve
                       --block: you can't go on without the answer; Zero holds your other events until it's answered, but not CI failing or a push on a pull request you follow
                       --about "#bench-plan": the heading of yours it's about (GitHub's anchor; also approve, run);
                       left out, the card shows your words just before the ask
                       an option ending with "…" asks the user for text; the answer is then "label: text"
          zero approve "what you want to do" [--body "details"] [--code 'command or snippet']   (Yes / Reject / Something else…)
          zero run     'command' --why "what you need the output for" [--cwd DIR] [--title T]
                       runs on the user's Mac after they press Run; a script file's contents are shown to them
                       Zero may run it at once, no card: by the user's rule, or when Zero's reviewer judges it safe for
                       the task; the answer then starts "Zero ran your command" and says by what. Only one plain command
                       can (letters, digits, spaces, quotes, _ - . / : , @ % + = alone; no leading NAME=), never a shell,
                       interpreter or launcher (sh, python, env, sudo…), nor git told to run a program (-c, -C, config,
                       rebase…); a build tool (make, npm, cargo, docker…) only by the user's rule. The reviewer judges
                       only in the task's own folder, git only in the repository the task started in, for a task on
                       Claude Code, never reading --why. A run without a card has git's hooks, file monitor and pager
                       off: a rule's git commit skips the user's hooks
                       from a worker (a task under a lead), ask, approve and run go to its lead as its messages, not
                       to the user: Zero says so (exit code 5: nothing answered or run), and the answer comes as a message
          zero note    "where you are now" [--waiting] [--needs "what the user should do, when they can"]
                       (no answer; sets your agent's dot and its row on Zero's board: working, or waiting on something
                       other than the user; --needs, Over to you: done on your side, a step left that only they can
                       take, standing until they speak or a later note. Done is zero done's)
          zero done    "what's done" [--confirm TOKEN | --ask]
                       marks the task done, in two steps: alone, it's refused with what done means and a token; if it
                       is so (the user said it's done, or it's finished end to end: merged, deployed and checked), run it
                       again with --confirm TOKEN within 5 minutes. Unsure: --ask asks the user (end [zero: asked <id>]);
                       their answer decides: until they say Done, --confirm is refused
          zero blocked "what blocks it" [--confirm TOKEN]
                       marks the task blocked (red), in two steps as done: only when it can't go on at all until
                       something outside you and the user changes (an outage, another team's access)
          zero mcp add <name> --why "what it's for" [--workspaces all|ID,...] [--lazy] [--env NAME]... [--header NAME]... (-- command args... | --url URL)
                       proposes an MCP server for the user to approve: a new one, or a change of the one there of that name.
                       Once approved, Zero keeps it for this task's workspace and gives it to the running tasks at once
                       (Codex at its next turn); the answer names its tools. The user sets the values of --env and --header
                       names in Zero. --lazy: a local server started when first used. End your turn [zero: asked <id>]
          zero mcp list   (the MCP servers set up in Zero, without their values, as JSON)
          zero withdraw <id> [--reason "why"]   (take back an open ask that no longer needs the user)
          zero wait    <id>
          zero status  <id>
          zero list    [--all]   (the asks still open; --all, every ask kept)
          zero say     <agent> "text"   (sends the user's words to the agent through Zero, as the inbox's message box does)
          zero video   <file> [--frames N] [--at T,T…] [--from T --to T --every S] [--out DIR]
                       a video you were given, as frames you can read (your CLI takes images, not video): alone, its length,
                       size and frame rate and 12 frames spread over it; --frames N spread instead; --at those times; --from,
                       --to and --every a stretch frame by frame (S as small as 1/fps). Prints each frame's time and path.
                       Look at the overview first, then closer where it matters; a long frame-by-frame pass is a worker's
                       job (zero spawn), with what to look for.
        sessions Zero runs (from inside one, the session you are in is the lead):
          zero spawn   "task" [--lead] [--brief FILE] [--loop NAME] [--provider codex|claude|opencode] [--model M] [--effort E]
                       [--cwd DIR] [--label NAME] [--ticket REF] [--permissions auto|unrestricted] [--workspace ID] [--on MACHINE]
                       starts a worker of this session (its folder and permissions unless given others) and prints its id;
                       when it finishes, fails or gets stuck, this session is told. Outside a session: a new session here.
                       --lead: a task of its own instead, beside this one (its folder, mode and model, in its workspace), not
                       a worker: this session isn't told when it ends; zero send and wait still reach it. One per issue:
                       zero spawn --lead --loop issue "T-123"
                       --workspace puts it in another workspace (zero workspaces lists them); otherwise it is in yours.
                       --on: the worker runs on that linked machine (zero tasks names them), as one here would: it reports to
                       this session, its id says its machine; --cwd is a folder there, else a new one; --brief sends its words.
          zero workspaces   (the user's workspaces: id and name)
          zero send    <session or name> "text"   (a message to a session, resumed first if it is offline; from inside a task, marked
                       as that task's and given between the other's turns, as a worker's report is; to your own
                       worker, at its next step, mid-turn)
          zero wait    <session>... [--any] [--timeout MINUTES]   (until they stop working: finished, failed, stuck, or waiting on the user)
          zero workers   (the sessions this one started, or adopted)
          zero adopt   <task | Claude Code session id>   (makes it a worker of this session, taken into Zero first if it isn't
                       there: you're told when it finishes, and zero send, wait and result reach it)
          zero detach  <task | session id>   (a worker let go of its lead: a task of its own; its lead hears no more of it)
          zero migrate <session id> [--label L] [--workspace ID]   (a Claude Code, Codex or OpenCode session from outside Zero
                       becomes a task where it ran, with its history; not opened: a message resumes it on its own thread)
          zero tasks   (every task Zero has, on every linked machine: id, state, lead, ticket, Claude Code session, name,
                       machine and folder)
          zero board   [--watch]   (the board as JSON: each task's row, its state, name, issue rows, open asks and workers, as the
                       sidebar shows them; --watch prints it again, a line of JSON, each time it changes)
          zero result  <session>   (its last answer)
          zero loops   (the loops Zero keeps: named instructions, used as @name in a message or a brief, or with spawn --loop)
          zero loop    <name>   (a loop's description, a blank line, then its words; an @name inside it is a child loop:
                       start workers on it with spawn --loop)
          zero loop    save <name> --file FILE [--description "…"] [--async]   |   remove <name> [--async]
                       asks the user to add, change or remove a loop: a card shows the new text, a diff of the old and the new,
                       or the text that goes, and Zero saves it only once they approve. FILE (- for stdin) is in zero loop's
                       shape: the description on the first line, a blank line, the body; with --description, the whole file is
                       the body. Waits for the answer and prints what Zero did (exit 1 if the loop changed meanwhile, 2 rejected);
                       --async prints the ask's id: end your turn [zero: asked <id>]. A loop that leads back to itself is
                       refused at once, with no card
          zero later   save "note" [--asked] [--file artifact.md | --file -] [--link URL]... [--attach FILE]...
                       (saves work the user will come back to, in Zero's Later: the note is a headline under 100 characters
                       in plain words; the artifact is everything you worked out behind it, in full. --asked only when the
                       user asked you to save it; otherwise it's a suggestion, at most 3 open per task, gone in a week
                       unless the user keeps it. Not for ticket ideas, reminders to yourself, or what needs the user: ask)
          zero later   list [words] | view <id> [--version N] | edit <id> [--note "…"] [--file …] [--link …] [--attach …]
                       | done <id> | open <id> | delete <id>   (an item's link is zero://later/<id>; view prints it all)
          zero pause   [session...]   (puts tasks on hold with their workers, every task when none is named: each working one
                       is asked to wrap up and end its turn, given five minutes, then stopped; words for them wait)
          zero unpause [session...]   (takes them off hold: those with words waiting resume for them; a task named that the user
                       stopped goes on too, as their Release, never its workers with it; one named whose words wait
                       resumes for them, or zero says why it can't: it didn't start, or a hold only the user lifts)
          zero open-terminal [session]   (the task in the user's terminal app, on its CLI's own resume, its turn stopped
                       first; Zero has it back, with what happened there, once that CLI exits)
          zero close   <session>...   (a worker you've read: it leaves the board; its record is kept in zerod's archive)
          zero archive [task...]      (no task: your own, once this turn ends; your workers at once; another task only once it's done)
          zero table   "Title" --column NAME... --row "cell | cell | …"...   [--session ID]
                       (a table for the user, drawn by Zero in your conversation: a cell that is a state (working, waiting,
                       done) shows as its pill, and in a column named for a risk, a cell opening with low, medium
                       or high shows that as a pill, the rest on hover; tickets and PRs as links; or JSON on stdin: {"title","columns","rows"};
                       not for the issues you lead: zero issue keeps their board)
          zero issue   TICKET you|over|working|waiting|parked|done ["text"] [--needs "…"] [--pr URL] [--field "Name=value"]...
                       [--session ID]   (a row for one of the issues you
                       lead, which the user reads coming back: you, with what you need them to decide or give; over, done
                       on your side and the step theirs (review, merge, deploy); waiting, on whom; parked, why.
                       Set it whenever the issue's state changes. Zero shows the rows as one live board at the top
                       of your conversation, each issue's states over time: don't repost them as a table. --needs: what
                       it needs from the user, in your words; --pr: its pull request; --field: a column of your own
                       ("Merge risk=Medium"). Left out, each keeps what it was, but --needs only while the row is you
                       or over: moved to any other state, it's dropped; empty takes it back)
          zero attr    NAME [VALUE] [--session ID]   (something about this task for the user to see on it, such as
                       zero attr PR https://github.com/org/repo/pull/12; a link opens. No value takes it back)
          zero expect  DURATION ["what"] [--session ID]   (before a command that may run long and quiet, such as a migration,
                       a deploy, a big build or test run: how long it takes, as 90s, 20m or 1h30m, so Zero doesn't take it
                       for stuck; one that hangs well past it with no output and no CPU it may stop, telling you why)
          zero label   "name" [--ticket REF] [--where PLACE] [--session ID]   (names this session, or another; --where says where it runs,
                       a bench or a machine, for the board's Where; --where "" goes back to its folder)
          zero follow  <url | topic>... [--mine] [--about "word,other words"] [--session ID]
                       (hear of changes between your turns, however long you've been idle: a pull request (its reviews,
                       comments, CI, pushes, merge, then its GitHub deployments), a Linear issue or one comment thread in it, a Slack thread or channel.
                       Topics: github/<owner>/<repo>/<pr>, linear/<ISSUE>[/<thread>], slack/<channel>[/<thread-ts>]; a URL does.
                       A busy channel: --mine hears only messages naming the pull requests you follow or their merge
                       commits; --about, these words; and the same author's next messages, until they name something else)
          zero unfollow <topic>... | --all [--session ID]
          zero following [--session ID]   (what you follow, and how reading it goes)
          zero browser <tool> ['{"json": "input"}'] [--session ID]   (Chrome, through Zero for Chrome: the browser_ tools of
                       Zero's MCP server, for agents without it: zero browser tabs '{"createIfEmpty": true}', zero browser
                       navigate '{"url": "example.com"}'. Screenshots are saved to a file and its path printed)
          zero slack   <method> [key=value...] [--workspace NAME] [--approval ID]   (Slack's Web API through the user's
                       Slack connection in Zero, no token needed; Slack's JSON back. Reads: conversations.history,
                       conversations.replies, conversations.info, search.messages, users.info… Page with cursor=<its
                       response_metadata.next_cursor>. A write (chat.postMessage…) only if the user lets agents post,
                       each asked first: end your turn [zero: asked ID], then run it again with --approval ID)
          zero linear  '<graphql>' [--variables JSON] [--approval ID]   (Linear's GraphQL API through the user's Linear
                       connection in Zero; - or none reads the query from stdin. A mutation only if the user lets agents
                       make changes, asked first as a Slack write is)
          zero notify  <session> "text"   (words for a session, given between its turns: for event sources and scripts)
          zero watch   [--session ID] -- command...   (runs it in the background; this session is told how it ended, so end
                       your turn instead of polling: zero watch -- gh pr checks 42 --watch)
          zero watch   --file PATH [--alert TEXT]... [--until TEXT] [--quiet MINUTES]   (watches a log as it grows, from now
                       on: a line with an --alert text is told with the lines before it, at most once a minute; --until ends
                       the watch when a line with it is printed; --quiet says when the file stops growing. Each is text, or a pattern
                       between slashes; pick what only trouble has: a compiler's errors are "/:\\d+:\\d+: (fatal )?error: /"
                       (plain ": error: " also matches source quoting one). zero watch list | zero watch stop ID)
          zero schedule "what for" --at TIME | --in DURATION   (wakes this task then: it hears "Scheduled: what for" as
                       Zero's word, woken if it's parked. Kept across Zero's restarts. TIME is 05:12 (your clock, the next
                       one), 05:12Z or 05:12 UTC, or 2026-11-05T05:12Z; DURATION is 90m, 2h, 1d or 1h30m. For reminders
                       to yourself: a check due later, a deploy to look at. zero schedule list | zero schedule cancel ID)
          zero remind  <minutes> "text" [--session ID]   (the same, in minutes)
          zero usage   (each provider's limits as its CLI last reported them)
          zero mesh    (this Mac in the mesh: its key, its network and its members, or why it isn't open)
          zero machines    (this machine and the ones linked with it, online or not: what spawn --on, send and move reach)
          zero mcp     (Zero's MCP server on stdio, giving an agent the user's scratchpads: add it as an MCP server's command)
        common: --async (print the id and return) --agent NAME ($ZERO_AGENT) --ticket ID (the ticket the ask is about,
                shown as its context) --ttl MINUTES (default from Zero's settings) --help
        exit: 0 answered (answer on stdout; for run, the command's output and exit code), 2 declined, 3 expired,
              4 stopped by the user (run)
        """
    if help { print(text); exit(0) }
    fail(text)
}

var args = Array(CommandLine.arguments.dropFirst())
guard let command = args.first else { usage() }
// The MCP server is zerod's own, beside this in Zero.app; it speaks on stdio, so this program becomes it. `zero mcp add`
// and `zero mcp list` are this program's own.
if command == "mcp" && !["add", "list"].contains(args.dropFirst().first ?? "") {
    let here = URL(fileURLWithPath: CommandLine.arguments[0]).resolvingSymlinksInPath().deletingLastPathComponent()
    let zerod =
        Bundle.main.executableURL?.resolvingSymlinksInPath().deletingLastPathComponent().appendingPathComponent("zerod").path
        ?? here.appendingPathComponent("zerod").path
    let argv = [zerod, "mcp"] + args.dropFirst()
    var cArgs = argv.map { strdup($0) } + [nil]
    execv(zerod, &cArgs)
    fail("zero: no zerod at \(zerod)")
}
args.removeFirst()
if ["help", "--help", "-h"].contains(command) || args.contains("--help") || args.contains("-h") { usage(help: true) }

var flags: [String: [String]] = [:]
var positional: [String] = []
var i = 0
while i < args.count {
    let arg = args[i]
    // After "--" everything is the command (zero watch -- gh pr checks 42 --watch).
    if arg == "--" { positional.append(contentsOf: args[(i + 1)...]); break }
    if arg.hasPrefix("--") {
        let key = String(arg.dropFirst(2))
        if [
            "async", "blocked", "done", "merged", "completed", "waiting", "any", "mine", "all", "asked", "watch", "block", "ask", "lazy",
            "lead",
        ]
        .contains(
            key)
        {
            flags[key, default: []].append("1")
        } else {
            i += 1
            guard i < args.count else { fail("zero: missing value for --\(key)") }
            flags[key, default: []].append(args[i])
        }
    } else {
        positional.append(arg)
    }
    i += 1
}
func flag(_ key: String) -> String? { flags[key]?.last }
let async = flag("async") != nil
let ttl = (flag("ttl").flatMap(Double.init) ?? 0) * 60 // 0: let the app apply its default expiry

func connect() -> UnixSocket {
    do { return try UnixSocket.connect(path: Paths.socket) } catch { fail("zero: Zero.app is not running (\(error))") }
}

/// A session of zerod's: its ids are 16 hex digits, where an ask's are 6 letters and digits.
func isSession(_ id: String) -> Bool { id.count == 16 && id.allSatisfy(\.isHexDigit) }

/// One request to zerod, failing the command with zerod's own words.
func zerod<T>(_ body: (ZerodLink) async throws -> T) async -> T {
    guard let link = try? ZerodLink() else { fail("zero: Zero's daemon isn't running (open Zero)") }
    defer { link.close() }
    do { return try await body(link) } catch { fail("zero: \(error.localizedDescription)") }
}

/// The session a command is about: --session, else the one this runs in.
func targetSession() -> String? { flag("session") ?? ProcessInfo.processInfo.environment["ZERO_SESSION"] }

switch command {
case "ask": askCommand()
case "approve": approveCommand()
case "permission": permissionCommand()
case "question": questionCommand()
case "withdraw": withdrawCommand()
case "prompt": promptCommand()
case "run": runCommand()
case "note": noteCommand()
case "done": doneCommand()
case "blocked": blockedCommand()
case "wait" where positional.first.map(isSession) == true: await waitSessionsCommand()
case "wait": waitCommand()
case "status": statusCommand()
case "say": sayCommand()
case "spawn": await spawnCommand()
case "send": await sendCommand()
case "close": await closeCommand()
case "archive": await archiveCommand()
case "workers": await workersCommand()
case "adopt": await adoptCommand()
case "detach": await detachCommand()
case "migrate": await migrateCommand()
case "tasks": await tasksCommand()
case "board": await boardCommand()
case "workspaces": await workspacesCommand()
case "loops": await loopsCommand()
case "loop": await loopCommand()
case "result": await resultCommand()
case "label": await labelCommand()
case "table": await tableCommand()
case "issue": await issueCommand()
case "attr": await attrCommand()
case "expect": await expectCommand()
case "follow": await followCommand()
case "unfollow": await unfollowCommand()
case "later": await laterCommand()
case "pause", "unpause": await pauseCommand(command)
case "following": await followingCommand()
case "browser": await browserCommand()
case "slack": await slackCommand()
case "mcp": await mcpCommand()
case "linear": await linearCommand()
case "notify": await notifyCommand()
case "watch" where positional.first == "list": await watchListCommand()
case "watch" where positional.first == "stop": await watchStopCommand()
case "watch" where flag("file") != nil: await watchFileCommand()
case "watch" where targetSession() != nil: await watchCommand()
case "schedule": await scheduleCommand()
case "remind": await remindCommand()
case "usage": await usageCommand()
case "mesh": await meshCommand()
case "machines": await machinesCommand()
case "open-terminal": await openTerminalCommand()
case "list": listCommand()
case "video": await videoCommand()
default: usage()
}

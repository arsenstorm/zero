import Foundation

/// `note` needs no answer: it is an agent saying where it is. `message` goes the other way: the user to the agent.
/// `permission` is Claude Code asking to use a tool in a session nobody watches: the plugin's hook brings it here.
public enum AskKind: String, Codable, Sendable { case question, choice, approve, run, note, message, permission }

public enum AskState: String, Codable, Sendable {
    case waiting, pending, running, answered, declined, expired
    public var isFinal: Bool { self == .answered || self == .declined || self == .expired }
}

public extension AgentIdentity {
    /// This Mac's name, from the kernel: ProcessInfo's hostName asks the network for it, 8 to 70 ms a call, and every
    /// `zero` ask and note named its agent with it.
    static let thisHost: String = {
        var name = [CChar](repeating: 0, count: 256)
        return gethostname(&name, name.count) == 0 ? String(cString: name) : "mac"
    }()
}

public struct AgentIdentity: Codable, Hashable, Sendable {
    public var name: String
    public var host: String
    public var cwd: String?
    public var ticket: String?
    /// What to show for the agent (Claude's own title for the session once it has one); `name` stays the stable key.
    public var label: String?
    /// The runtime's session id (a Claude Code session), so the conversation can be resumed and titled.
    public var session: String?
    /// The Claude account the agent runs as, when it was started as one other than Claude Code's active account.
    public var account: String?
    /// Which runtime hosts the agent ("zero", "zerod"), its id for the agent's terminal there, and the command line
    /// it was started with, for resuming.
    public var runtime: String?
    public var ref: String?
    public var launch: [String]?

    public init(name: String, host: String, cwd: String? = nil, ticket: String? = nil, label: String? = nil, session: String? = nil) {
        self.name = name; self.host = host; self.cwd = cwd; self.ticket = ticket; self.label = label; self.session = session
    }
}

public struct Ask: Codable, Identifiable, Equatable, Sendable {
    public var id: String
    public var kind: AskKind
    public var title: String
    public var body: String
    public var options: [String]
    public var command: String?
    public var cwd: String?
    public var agent: AgentIdentity
    public var createdAt: Date
    public var expiresAt: Date
    public var state: AskState
    public var answer: String?
    public var output: String
    public var exitCode: Int32?
    public var answeredAt: Date?
    /// For notes: "blocked" or "done"; nil means working.
    public var status: String?
    /// Index of the option the user picked, when they picked one.
    public var choice: Int?
    /// False when the agent asked with --async and ended its turn: nothing waits for the answer, so Zero types
    /// it into the agent's session instead.
    public var waits: Bool?
    /// It can't go on without the answer: Zero holds its other events until it's answered.
    public var blocks: Bool?
    /// The question whether a task is done (`zero done --ask`): a question, in the Done state's colour.
    public var doneCheck: Bool? = nil
    /// How that typed answer is getting on; nil when the agent reads the answer itself.
    public var delivery: Delivery?

    public enum Delivery: String, Codable, Sendable { case sending, delivered, failed }
    /// For a question: what the user may want to know to answer it, shown in smaller text under the question.
    public var detail: String?
    /// For a choice: what each option leads to, by its index ("" for none).
    public var consequences: [String]? = nil
    /// For a choice: why the first option is the one recommended, in a line.
    public var why: String? = nil
    /// For a question or choice: what more the user may want to read, folded under Details.
    public var context: String? = nil
    /// Pictures the decision is about (before and after, option A and B), open on the card: Zero's own copies.
    public var images: [Picture]? = nil

    public struct Picture: Codable, Equatable, Sendable {
        public var path: String
        public var caption: String?
        /// From `path|caption`, as `--image` takes it; a relative path from `folder`.
        public init(_ given: String, folder: String) {
            let parts = given.split(separator: "|", maxSplits: 1).map { $0.trimmingCharacters(in: .whitespaces) }
            path = URL(fileURLWithPath: parts[0], relativeTo: URL(fileURLWithPath: folder, isDirectory: true)).standardizedFileURL.path
            caption = parts.count > 1 && !parts[1].isEmpty ? parts[1] : nil
        }
    }
    /// For a run of a script file (`sh path`, or the path itself): the script, so the user can read what will run.
    public var script: String?
    /// A run's kind (`zero run --allow PREFIX`): its command is this and one path after it; allowed for a task, the
    /// next of it runs without asking.
    public var allow: String?
    /// A run asking for exactly the command another agent's open run already asks for: it shares that run's
    /// card and outcome instead of showing a second one.
    public var sameAs: String?
    /// For an approval of one of zerod's sessions (agent.runtime "zerod", agent.ref the session): the approval's id
    /// there, so the answer reaches zerod and the ask is found again after a relaunch.
    public var request: String?
    /// For a note: what the agent hands to the user without waiting for it ("mark the PR ready and merge it").
    public var needs: String?
    /// For a run: where it runs (zerod's runs.rs), "file:<id>": its output in ~/.zero/runs/<id>.out.
    public var run: String?
    /// A page its first option opens, the ask staying open (an MCP server's sign-in, which zerod closes once done).
    public var link: String? = nil
    /// For an approval: its title and body say the whole call in words, so the call itself shows folded.
    public var folded: Bool? = nil
    /// For an approval said in words: what it writes (a comment), as Markdown, shown as it will read.
    public var preview: String? = nil
    /// The message of its task's conversation it's about: the agent's words just before it, or a heading it named.
    public var about: About? = nil
    /// What the agent answered when the user asked about it in their own words.
    public var replies: [Reply]? = nil

    /// A passage of a task's conversation: its item, the heading's anchor when it's one heading's part, its title (that
    /// heading, the message's first, or its first words), the passage itself, and when it was said (ms since 1970).
    public struct About: Codable, Equatable, Sendable {
        public var item: String
        public var anchor: String?
        public var title: String
        public var text: String
        public var at: Int64?

        public init(item: String = "", anchor: String? = nil, title: String = "", text: String = "", at: Int64? = nil) {
            self.item = item; self.anchor = anchor; self.title = title; self.text = text; self.at = at
        }

        public var date: Date? { at.map { Date(timeIntervalSince1970: Double($0) / 1000) } }
    }

    public struct Reply: Codable, Equatable, Sendable {
        public var item: String
        public var text: String
        public var at: Int64?
        /// The user's question it answers, asked from the card.
        public var question: String?
    }

    /// A run Zero lost track of while it ran: it may or may not have finished.
    public var lost: Bool { kind == .run && status == "lost" }

    /// A running run's output as it's written, to follow in a terminal.
    public var runLog: URL? {
        guard kind == .run, state == .running, let run, run.hasPrefix("file:") else { return nil }
        return Paths.dir.appendingPathComponent("runs/\(run.dropFirst(5)).out")
    }

    /// An ask for the user to answer: not a note or a message, not expired, and not a run sharing another's card.
    public var isForYou: Bool { kind != .note && kind != .message && state != .expired && sameAs == nil }

    /// A question as a card asks it: with its "?".
    public static func asking(_ title: String) -> String { title.hasSuffix("?") ? title : title + "?" }

    /// One name in every list and card (the Inbox, Earlier, the card): an approval's title asks, with its "?".
    public var asked: String { kind == .approve || kind == .permission ? Ask.asking(title) : title }

    /// A run under the default title: its command's first line, as its card shows it.
    public var commandLine: String? {
        guard kind == .run, title == "Run a command", let command else { return nil }
        return command.split(separator: "\n").first.map(String.init) ?? command
    }

    /// What a list calls it.
    public var listTitle: String { commandLine ?? asked }

    /// A card's headline: the question itself, in every state, as each kind keeps its own (the card, Earlier).
    public var headline: String {
        switch kind {
        case .run: return "Allow this command?"
        case .permission, .approve: return asked
        case .note, .message: return body
        default: return body.isEmpty ? title : body
        }
    }

    /// The agent's own title, under the headline when the headline doesn't already say it (a run's own title, a
    /// question's over its body). An approval's title is its headline.
    public var titleLine: String? {
        switch kind {
        case .note, .message, .permission, .approve: return nil
        case .run: return title == "Run a command" ? nil : title
        default: return body.isEmpty ? nil : title
        }
    }

    /// How a finished run ended, in one set of words (Earlier, the conversation, the Inbox): "ran", "ran, exited N",
    /// "stopped" or "lost", never "ran" for a run the user stopped or Zero lost track of. Nil while it waits or runs.
    public var runEnd: String? {
        guard kind == .run, state == .answered else { return nil }
        if lost { return "lost" }
        if status == "stopped" { return "stopped" }
        guard let exitCode, exitCode != 0 else { return "ran" }
        return "ran, exited \(exitCode)"
    }

    /// `runEnd` to start a line or a pill: "Ran", "Ran, exited N", "Stopped", "Lost".
    public var runEndTitle: String? { runEnd.map { $0.prefix(1).uppercased() + $0.dropFirst() } }

    /// An option ending with "…" asks for text: picking it opens an input, and the answer is "label: text".
    public static func expectsText(_ option: String) -> Bool { option.hasSuffix("…") || option.hasSuffix("...") }

    /// An answer said rather than tapped (Siri, a notification's reply): the option it names ("yes" for "Yes
    /// (Recommended)"), else its words in the option that asks for words, else a reply where there are no options.
    public enum Spoken: Equatable { case option(Int), words(Int, String), reply(String) }
    public func spoken(_ said: String) -> Spoken? {
        let said = said.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !said.isEmpty else { return nil }
        if options.isEmpty { return .reply(said) }
        let bare = { (text: String) in
            text.lowercased().replacingOccurrences(of: #"\(.*?\)|[^\p{L}\p{N} ]"#, with: "", options: .regularExpression)
                .trimmingCharacters(in: .whitespaces)
        }
        if let index = options.firstIndex(where: { !Self.expectsText($0) && bare($0) == bare(said) }) { return .option(index) }
        return options.firstIndex(where: Self.expectsText).map { .words($0, said) }
    }

    public init(
        kind: AskKind, title: String, body: String = "", options: [String] = [],
        command: String? = nil, cwd: String? = nil, agent: AgentIdentity, ttl: TimeInterval = 3600
    ) {
        id = Ask.newID()
        self.kind = kind; self.title = title; self.body = body; self.options = options
        self.command = command; self.cwd = cwd; self.agent = agent
        createdAt = Date(); expiresAt = createdAt.addingTimeInterval(ttl)
        state = .waiting; output = ""
    }

    /// A permission ask from Claude Code's PermissionRequest hook input: what the tool will do as the headline
    /// (Bash's own description of the command, else the tool and its target), the command or target in the code
    /// block, and why, in the agent's own latest words from its transcript.
    public static func permission(hook: Data, agent: AgentIdentity, ttl: TimeInterval) -> Ask? {
        guard let json = try? JSONSerialization.jsonObject(with: hook) as? [String: Any], let tool = json["tool_name"] as? String else {
            return nil
        }
        let input = json["tool_input"] as? [String: Any] ?? [:]
        let (what, code): (String, String) =
            switch tool {
            case "Bash":
                (
                    (input["description"] as? String).map { $0.hasSuffix("?") ? String($0.dropLast()) : $0 } ?? "Run a command",
                    input["command"] as? String ?? ""
                )
            case "Edit", "MultiEdit", "Write", "NotebookEdit":
                ("\(tool == "Write" ? "Write" : "Edit") a file", input["file_path"] as? String ?? input["notebook_path"] as? String ?? "")
            case "WebFetch": ("Fetch a page", input["url"] as? String ?? "")
            default:
                (
                    "Use \(tool)",
                    (try? JSONSerialization.data(withJSONObject: input, options: [.sortedKeys])).map { String(decoding: $0, as: UTF8.self) }
                        ?? ""
                )
            }
        let why = (json["transcript_path"] as? String).flatMap(lastWords) ?? ""
        // "Always allow" applies the rule Claude Code itself suggests for this request, so offered only with one.
        let suggested = !((json["permission_suggestions"] as? [Any]) ?? []).isEmpty
        let options = suggested ? ["Allow", "Always allow", "Deny", "Deny, and say why…"] : ["Allow", "Deny", "Deny, and say why…"]
        return Ask(
            kind: .permission, title: what, body: why, options: options,
            command: String(code.prefix(2000)), cwd: json["cwd"] as? String, agent: agent, ttl: ttl)
    }

    /// The agent's last words before the tool call: the latest assistant text in its transcript, trimmed.
    static func lastWords(_ transcript: String) -> String? {
        guard let handle = FileHandle(forReadingAtPath: transcript) else { return nil }
        defer { try? handle.close() }
        let size = (try? handle.seekToEnd()) ?? 0
        try? handle.seek(toOffset: size > 400_000 ? size - 400_000 : 0)
        let tail = String(decoding: handle.readDataToEndOfFile(), as: UTF8.self)
        for line in tail.split(separator: "\n").reversed() {
            guard let entry = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any],
                entry["type"] as? String == "assistant",
                let content = (entry["message"] as? [String: Any])?["content"] as? [[String: Any]]
            else { continue }
            if let text = content.last(where: { $0["type"] as? String == "text" })?["text"] as? String,
                !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            {
                let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
                return trimmed.count > 500 ? String(trimmed.prefix(500)) + "…" : trimmed
            }
        }
        return nil
    }

    /// The script a run command executes, when it is a readable file: `sh|bash|zsh <file> …` or `<file> …`.
    public static func script(of command: String, cwd: String?) -> String? {
        let words = command.split(separator: " ").map(String.init)
        guard let first = words.first else { return nil }
        let path = ["sh", "bash", "zsh"].contains(first) ? (words.count > 1 ? words[1] : "") : first
        guard !path.isEmpty, !path.hasPrefix("-") else { return nil }
        let expanded = (path as NSString).expandingTildeInPath
        let full =
            expanded.hasPrefix("/")
            ? expanded : ((cwd ?? FileManager.default.currentDirectoryPath) as NSString).appendingPathComponent(expanded)
        var isDirectory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: full, isDirectory: &isDirectory), !isDirectory.boolValue,
            let text = try? String(contentsOfFile: full, encoding: .utf8)
        else { return nil }
        // A compiled program isn't something to read; a script is, at least its first screens of it.
        return text.count > 6000 ? String(text.prefix(6000)) + "\n…" : text
    }

    public static func newID() -> String {
        let alphabet = Array("abcdefghjkmnpqrstuvwxyz23456789")
        return String((0..<6).map { _ in alphabet.randomElement()! })
    }
}

/// One JSON object per line over the socket. `op`: create | wait | status | list.
public struct Request: Codable, Sendable {
    public var op: String
    public var ask: Ask?
    public var id: String?
    public var wait: Bool?
    /// For `message`: the agent's name and what to send it.
    public var agent: String?
    public var text: String?
    /// For `list`: only the asks still open.
    public var open: Bool?
    /// For `create`: asked by Claude Code's hooks, whose answer goes back to the CLI: the user's, even from a worker.
    public var hook: Bool?
    /// For `wait`: the bytes of a run's output printed already, on a connection that closed (zerod restarted).
    public var from: Int?
    public init(
        op: String, ask: Ask? = nil, id: String? = nil, wait: Bool? = nil, agent: String? = nil, text: String? = nil, hook: Bool? = nil,
        from: Int? = nil
    ) {
        self.op = op; self.ask = ask; self.id = id; self.wait = wait; self.agent = agent; self.text = text; self.hook = hook
        self.from = from
    }
}

/// `op`: created | passed (a worker's ask, given to its lead) | ask | asks | output | done | error.
public struct Response: Codable, Sendable {
    public var op: String
    public var id: String?
    public var ask: Ask?
    public var asks: [Ask]?
    public var chunk: String?
    public var message: String?
    public init(op: String, id: String? = nil, ask: Ask? = nil, asks: [Ask]? = nil, chunk: String? = nil, message: String? = nil) {
        self.op = op; self.id = id; self.ask = ask; self.asks = asks; self.chunk = chunk; self.message = message
    }
}

public enum Paths {
    public static let dir = URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent(DevBuild.on ? ".zero-dev" : ".zero")
    /// ~/.zero/zero.sock, or the one ZERO_SOCKET names (a test inbox, say).
    public static let socket = ProcessInfo.processInfo.environment["ZERO_SOCKET"] ?? dir.appendingPathComponent("zero.sock").path
    public static let log = dir.appendingPathComponent("asks.jsonl")
    /// The folder an agent's `zero` keeps its files in (presence, video frames): its zerod's (ZERO_DAEMON's folder), so
    /// a zerod given its own folder keeps its agents there; without one, Zero's own.
    public static func agentDir(_ environment: [String: String] = ProcessInfo.processInfo.environment) -> URL {
        guard let daemon = environment["ZERO_DAEMON"], !daemon.isEmpty else { return dir }
        return URL(fileURLWithPath: daemon).deletingLastPathComponent()
    }
}

public let jsonEncoder: JSONEncoder = {
    let e = JSONEncoder(); e.dateEncodingStrategy = .iso8601; return e
}()
public let jsonDecoder: JSONDecoder = {
    let d = JSONDecoder(); d.dateDecodingStrategy = .iso8601; return d
}()

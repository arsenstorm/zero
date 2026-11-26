import Foundation

/// A message of the user's on its way to the model, as zerod keeps it (model.rs Delivery), each time in milliseconds
/// since 1970: written to the CLI; received, when the CLI said the model has it; lost, when the process ended first.
public struct Delivery: Decodable, Equatable, Sendable {
    public var written: Int
    public var received: Int?
    public var lost: Int?
    public init(written: Int, received: Int? = nil, lost: Int? = nil) {
        self.written = written; self.received = received; self.lost = lost
    }
}

/// The line under one of the user's own messages: what its CLI said of it, and what came after, by time. Observations
/// only: never "read" or "answered" (Zero can't know that words answer a message).
public enum DeliveryLine: Equatable, Sendable {
    /// In the CLI's queue since `written`, behind what runs: a step (since `running`; a command's item, for Stop it),
    /// else the model.
    case waiting(behind: String, written: Int, running: Int?, command: String?)
    /// `trail`: nil where what came since isn't all loaded (a window jumped to).
    case received(at: Int, trail: Trail?)
    case lost

    /// What happened since the model received it, counted, never tied to the message but by time.
    public struct Trail: Equatable, Sendable {
        public var tools = 0
        /// When the agent's first words since came.
        public var firstWords: Int?
        public var notes = 0, asks = 0, pads = 0, issues = 0
        /// What each kind of write through Zero ("note", "ask", "issue", "pad") opens: its first since.
        public var opens: [String: Opens] = [:]
        public init() {}
    }

    /// What a counted write opens: its step in the conversation (an ask's is its card), or a pad.
    public enum Opens: Equatable, Sendable {
        case item(String)
        /// A zero://pad link.
        case pad(String)
    }

    /// A piece of the line: words, and what they open when they're a write's count.
    public struct Part: Equatable, Sendable {
        public var text: String
        public var opens: Opens?
        public init(_ text: String, opens: Opens? = nil) { self.text = text; self.opens = opens }
    }

    /// The line of each of the user's own messages that its CLI said something of, by item id: once per conversation.
    /// `complete`: every item after the oldest loaded is here (no newer page left out), so a trail can be counted.
    public static func of(_ items: [ConversationItem], complete: Bool = true) -> [String: DeliveryLine] {
        var lines: [String: DeliveryLine] = [:]
        let running = items.last { $0.status == .running && !$0.isUser }
        var received: [(id: String, at: Int)] = []
        for item in items where item.isYours {
            guard let delivery = item.delivery else { continue }
            if delivery.lost != nil {
                lines[item.id] = .lost
            } else if let at = delivery.received {
                received.append((item.id, at))
            } else {
                lines[item.id] = waiting(delivery, behind: running)
            }
        }
        // What the agent did, by when zerod saw it (a step that ran while the message waited sits after it in the list),
        // walked from the newest: each message, newest first, takes everything after its time.
        let acts = items.filter { $0.at != nil && !$0.isUser }.sorted { $0.at! < $1.at! }
        var trail = Trail(), index = acts.count - 1
        for message in received.sorted(by: { $0.at > $1.at }) {
            while index >= 0, acts[index].at! >= message.at {
                trail.add(acts[index])
                index -= 1
            }
            lines[message.id] = .received(at: message.at, trail: complete ? trail : nil)
        }
        return lines
    }

    private static func waiting(_ delivery: Delivery, behind running: ConversationItem?) -> DeliveryLine {
        let at = running?.at, written = delivery.written
        switch running?.kind {
        case let .command(command, _, _, _, _, _)?:
            let line = command.split(whereSeparator: \.isNewline).first.map(String.init) ?? command
            let short = line.count > 48 ? line.prefix(47) + "…" : line
            return .waiting(behind: "“\(short)”", written: written, running: at, command: running?.id)
        case let .tool(name, _)?: return .waiting(behind: ToolNames.name(name), written: written, running: at, command: nil)
        case .fileChange?: return .waiting(behind: "a file change", written: written, running: at, command: nil)
        // Thinking or writing, or between steps: the model's at it.
        default: return .waiting(behind: "the model", written: written, running: nil, command: nil)
        }
    }

    /// The words shown. `time` says a moment as the page does.
    public func words(provider: Provider, now: Date, time: (Date) -> String = Self.time) -> String {
        parts(provider: provider, now: now, time: time).map(\.text).joined()
    }

    /// The words in pieces: a count of what the task wrote through Zero opens it.
    public func parts(provider: Provider, now: Date, time: (Date) -> String = Self.time) -> [Part] {
        func date(_ ms: Int) -> Date { Date(timeIntervalSince1970: Double(ms) / 1000) }
        func took(_ ms: Int) -> String { Took.length(now.timeIntervalSince(date(ms))) }
        switch self {
        case let .waiting(behind, written, running, _):
            // The wait is the message's own; what it waits behind has run since its own start.
            return [
                Part(
                    "Waiting \(took(written)) in \(provider.title)’s queue, behind \(behind)"
                        + (running.map { " (running \(took($0)))" } ?? ""))
            ]
        // After the message's own time, on its row (MessageBlock): no second time.
        case let .received(_, trail):
            let since = trail.map { $0.parts(time: { time(date($0)) }) } ?? []
            guard !since.isEmpty else { return [Part("Received")] }
            var parts = [Part("Received · since then ")]
            for (index, part) in since.enumerated() {
                if index > 0 { parts.append(Part(", ")) }
                parts.append(part)
            }
            return parts
        case .lost: return [Part("The model never got this message")]
        }
    }

    public static func time(_ date: Date) -> String {
        Calendar.current.isDateInToday(date)
            ? date.formatted(date: .omitted, time: .shortened) : date.formatted(date: .abbreviated, time: .shortened)
    }

    /// Stop's tip: with a message of the user's waiting in the CLI, that it starts the next turn (true on Claude Code
    /// and Codex: zerod gives Codex the steer again).
    public static func stopTip(_ conversation: Conversation) -> String {
        conversation.usersMessageWaiting ? "Stop. Your waiting message starts the next turn" : "Stop"
    }
}

extension DeliveryLine.Trail {
    mutating func add(_ item: ConversationItem) {
        switch item.kind {
        case .agent: firstWords = item.at
        // Consulting the advisor is the CLI's own step, not a tool the agent called.
        case let .tool(name, _) where ToolNames.isAdvisor(name): break
        case .command, .fileChange, .tool: tools += 1
        default: break
        }
        guard item.status == .done, let kind = Self.write(item) else { return }
        switch kind {
        case "note": notes += 1
        case "ask": asks += 1
        case "issue": issues += 1
        default: pads += 1
        }
        // Walked from the newest: the last set is the first since.
        opens[kind] = kind == "pad" ? Self.pad(item).map(DeliveryLine.Opens.pad) ?? .item(item.id) : .item(item.id)
    }

    /// The pad a pad tool wrote to, as a link: its `pad` argument (an id or a link). A new pad's id is only in what
    /// the tool returned, which the app doesn't have: nil.
    static func pad(_ item: ConversationItem) -> String? {
        guard case let .tool(_, detail) = item.kind, let data = detail.data(using: .utf8),
            let pad = (try? JSONSerialization.jsonObject(with: data) as? [String: Any])?["pad"] as? String, !pad.isEmpty
        else { return nil }
        return pad.hasPrefix("zero://pad/") ? pad : "zero://pad/" + pad
    }

    /// What the task wrote through Zero: a `zero note|ask|issue` command, or Zero's own tools (Claude Code names them
    /// `mcp__…__zero_note`, Codex `zero.zero_note`). ponytail: a `zero` command after `cd x &&` isn't counted.
    static func write(_ item: ConversationItem) -> String? {
        switch item.kind {
        case let .command(command, _, _, _, _, _):
            let words = AgentIcons.shellWords(command)
            guard words.count >= 2, words[0] == "zero", ["note", "ask", "issue"].contains(words[1]) else { return nil }
            return words[1]
        case let .tool(name, _):
            if ["zero_note", "zero_ask", "zero_issue"].contains(where: name.hasSuffix) { return String(name.split(separator: "_").last!) }
            return ["scratchpad_write", "scratchpad_edit", "scratchpad_append", "scratchpad_create"].contains(where: name.hasSuffix)
                ? "pad" : nil
        default: return nil
        }
    }

    func parts(time: (Int) -> String) -> [DeliveryLine.Part] {
        func count(_ n: Int, _ one: String, _ kind: String? = nil) -> DeliveryLine.Part? {
            n == 0 ? nil : DeliveryLine.Part("\(n) \(one)\(n == 1 ? "" : "s")", opens: kind.flatMap { opens[$0] })
        }
        return [
            count(tools, "tool call"), firstWords.map { DeliveryLine.Part("first words \(time($0))") }, count(notes, "note", "note"),
            count(asks, "ask", "ask"), count(pads, "pad write", "pad"), count(issues, "issue row", "issue"),
        ].compactMap { $0 }
    }
}

extension ConversationItem {
    var isUser: Bool { if case .user = kind { true } else { false } }
}

extension Conversation {
    /// zerod's `users_message_waiting`: a message of the user's own written to the CLI that its model doesn't have yet.
    public var usersMessageWaiting: Bool {
        items.contains { $0.isYours && $0.delivery.map { $0.received == nil && $0.lost == nil } == true }
    }
}

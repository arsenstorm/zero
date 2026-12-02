import Foundation

// A conversation read as both apps show it: your messages, then each turn's work folded under one line with only its
// answer in full.

/// One thing in the timeline: a message of yours, a turn's work, an answer, or a step that shows on its own (a notice).
public enum TimelineBlock: Identifiable, Equatable, Sendable {
    case user(ConversationItem)
    case work(id: String, items: [ConversationItem], start: Date?, end: Date?, live: Bool)
    case answer(ConversationItem)
    case step(ConversationItem)

    public var id: String {
        switch self {
        case let .user(item), let .answer(item), let .step(item): item.id
        case let .work(id, _, _, _, _): id
        }
    }

    /// The items as blocks: everything between your message and the agent's answer is the turn's work. The work still
    /// going at the end is live while the agent is at it.
    public static func of(_ items: [ConversationItem], working: Bool) -> [TimelineBlock] {
        var blocks: [TimelineBlock] = []
        var work: [ConversationItem] = []
        var start: Date?
        func flush(end: Date?, live: Bool) {
            guard let first = work.first else { return }
            blocks.append(.work(id: "work-" + first.id, items: work, start: start ?? first.date, end: end ?? work.last?.date, live: live))
            work = []
        }
        let all = Advice.folded(items)
        // The messages given to the agent: a held event (a paused task's) gives way to the later one it went in.
        let given = all.enumerated().compactMap { at, item -> (at: Int, text: String)? in
            guard case let .user(text, _) = item.kind, ConversationItem.from(text) != nil else { return nil }
            return (at, text)
        }
        for (at, original) in all.enumerated() {
            var item = original
            if let words = held(item) {
                if given.contains(where: { $0.at > at && $0.text.contains(words) }) { continue }
                // Held events in a row are one message, as deliver joins them: one turn, a row per part.
                if work.isEmpty, case let .user(last)? = blocks.last, last.id.hasPrefix("held-"), case let .user(text, _) = last.kind {
                    var joined = last
                    joined.kind = .user(text: text + "\n\n" + words, images: [])
                    blocks[blocks.count - 1] = .user(joined)
                    continue
                }
                item.kind = .user(text: words, images: [])
            }
            switch item.kind {
            case .user:
                flush(end: nil, live: false)
                blocks.append(.user(item))
                start = item.date
            case let .agent(text, finalAnswer: true):
                // Ending on an ask: the words just before it are the reasoning behind the question, shown in full above
                // it rather than folded with the commands. Only words that are the work's last: words with steps after
                // them stay where they were, above those steps (moved below them, they jumped as the turn ended).
                var before: ConversationItem?
                if case .asked? = ZeroEnding.split(text).1, case .agent(_, false)? = work.last?.kind {
                    before = work.removeLast()
                }
                flush(end: item.date, live: false)
                if let before { blocks.append(.answer(before)) }
                blocks.append(.answer(item))
            case .notice(_, error: true):
                // A failure mid-turn reads like the agent's interim words: in the work, where it happened.
                work.append(item)
            case .notice, .table:
                // Something to see without opening anything: a notice, or a table the agent handed to Zero. Where it
                // happened: the work so far closes before it, and what follows is a block of its own.
                flush(end: item.date, live: false)
                start = nil
                blocks.append(.step(item))
            default:
                work.append(item)
            }
        }
        // Working with nothing to show yet (it's thinking before its first step): the live block anyway, so it never looks
        // stuck.
        if working && work.isEmpty, !blocks.isEmpty {
            blocks.append(.work(id: "work-live", items: [], start: start, end: nil, live: true))
        }
        flush(end: nil, live: working)
        return blocks
    }

    /// An event zerod held for a paused task (send.rs `tell_as`): its words whole, as they'll be delivered, so it reads
    /// as a given message does. A held notice without a from-line stays a notice.
    static func held(_ item: ConversationItem) -> String? {
        guard item.id.hasPrefix("held-"), case let .notice(text, error: false) = item.kind, ConversationItem.from(text) != nil else {
            return nil
        }
        return text
    }

    /// The message of yours each block answers to, for the rail.
    public static func turns(_ blocks: [TimelineBlock]) -> [String: String] {
        var owner: [String: String] = [:]
        var current: String?
        for block in blocks {
            if case let .user(item) = block { current = item.id }
            if let current { owner[block.id] = current }
        }
        return owner
    }
}

/// A row of the conversation as the Mac lays it out: a block, or turns Zero started that changed nothing for the user,
/// folded into one.
public enum TimelineRow: Identifiable, Equatable, Sendable {
    case block(TimelineBlock)
    case quiet(id: String, blocks: [TimelineBlock], turns: Int)

    public var id: String {
        switch self {
        case let .block(block): block.id
        case let .quiet(id, _, _): id
        }
    }

    /// Turns a worker's report or an event started that asked the user nothing and set no issue row: folded,
    /// consecutive ones together, so what changed for the user stands out. The last turn, being read, never folds.
    /// Which turns fold, kept by turn from one pass to the next: as an answer streams, only its own turn changes, and
    /// each word it grew by ran the pattern below over every turn on the page.
    public final class Folds {
        private var kept: [String: (turn: [TimelineBlock], quiet: Bool)] = [:]
        public init() {}

        fileprivate func quiet(_ turn: [TimelineBlock], into next: inout [String: (turn: [TimelineBlock], quiet: Bool)]) -> Bool {
            guard let id = turn.first?.id else { return false }
            let quiet = kept[id].flatMap { $0.turn == turn ? $0.quiet : nil } ?? TimelineRow.quiet(turn)
            next[id] = (turn, quiet)
            return quiet
        }

        /// Only the turns of the latest pass: a conversation trimmed or switched leaves none behind.
        fileprivate func keep(_ next: [String: (turn: [TimelineBlock], quiet: Bool)]) { kept = next }
    }

    public static func of(_ blocks: [TimelineBlock], folds: Folds? = nil) -> [TimelineRow] {
        var turns: [[TimelineBlock]] = [[]]
        for block in blocks {
            if case .user = block, !turns[turns.count - 1].isEmpty { turns.append([]) }
            turns[turns.count - 1].append(block)
        }
        var rows: [TimelineRow] = []
        var folded: [[TimelineBlock]] = []
        func fold() {
            // Counted by the rows it shows: a message zerod joined is a row per part and notice, not one turn.
            let count = folded.reduce(0) { $0 + shown($1) }
            // One turn, one notice alone: shown bare, as the last turn's is. Folded, a heading longer than the line hid it.
            if count == 1, folded.count == 1, folded[0].count == 1 {
                rows.append(.block(folded[0][0]))
                // Named by its last turn: older pages coming in above add turns at its start, and it stays the same row.
            } else if let last = folded.last?.first {
                rows.append(.quiet(id: "quiet-" + last.id, blocks: folded.flatMap { $0 }, turns: count))
            }
            folded = []
        }
        var next: [String: (turn: [TimelineBlock], quiet: Bool)] = [:]
        for (index, turn) in turns.enumerated() {
            if index < turns.count - 1, folds.map({ $0.quiet(turn, into: &next) }) ?? quiet(turn) {
                // Only the event and its turn's steps fold: what the agent said to the user stays out, where it was, and
                // the group ends before it (folded in, the lead's answers to the user went unseen in one quiet line).
                guard let words = turn.firstIndex(where: saysSomething) else { folded.append(turn); continue }
                folded.append(Array(turn[..<words]))
                fold()
                rows += turn[words...].map(TimelineRow.block)
                continue
            }
            fold()
            rows += turn.map(TimelineRow.block)
        }
        fold()
        folds?.keep(next)
        return rows
    }

    /// The rows a folded turn shows: its message's (one, for a message that isn't given).
    private static func shown(_ turn: [TimelineBlock]) -> Int {
        guard let first = turn.first else { return 0 }
        return max(1, ConversationItem.givenRows(first).count)
    }

    /// An answer with words to read (not only Zero's ending, which shows nothing).
    private static func saysSomething(_ block: TimelineBlock) -> Bool {
        guard case let .answer(item) = block, case let .agent(text, _) = item.kind else { return false }
        return !ZeroEnding.split(text).0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    nonisolated(unsafe) private static let changes = #/\bzero (run|ask|approve|issue)\b|\bzero_(run|ask|approve|issue)\b|\[zero: asked/#

    private static func quiet(_ turn: [TimelineBlock]) -> Bool {
        guard case let .user(first)? = turn.first, case let .user(text, _) = first.kind, let given = ConversationItem.from(text) else {
            return false
        }
        // The user's own answer to an ask, passed on by Zero: theirs, not an update that needed nothing from them. Any
        // part of a joined message, not only its first.
        let rows = ConversationItem.givenRows(from: given.from, text: given.text)
        if rows.contains(where: { $0.from == "zero" && NoticeText.headline($0.text) != nil }) { return false }
        // A worker taken on: a row of its own, bare, whatever comes after it (round 20: folded under the workers' later
        // reports, the lead's Took on rows were gone from sight).
        if rows.contains(where: { $0.from == "zero" && NoticeText.adopted($0.text) != nil }) { return false }
        let items = turn.dropFirst().flatMap { block -> [ConversationItem] in
            switch block {
            case let .work(_, items, _, _, live): live ? [] : items
            case let .answer(item), let .step(item), let .user(item): [item]
            }
        }
        if turn.contains(where: { if case let .work(_, _, _, _, live) = $0 { live } else { false } }) { return false }
        // Every match has "zero" in it: looked for first, as the pattern is slow and this runs over the whole page each
        // time a word streams in.
        let changed = { (text: String) in text.contains("zero") && text.contains(changes) }
        return !items.contains { item in
            switch item.kind {
            case let .command(command, _, _, _, _, _): changed(command)
            case let .tool(name, _): changed(name)
            case let .agent(text, _): changed(text)
            case .table: true
            default: false
            }
        }
    }
}

extension ConversationItem {
    /// The ask this step made, when it was the agent asking the user through Zero (`zero run`, `zero ask`,
    /// `zero approve`): by its id in what the step printed, else by its words in the command, the first asked from when
    /// the step began. Its card stands in the step's place.
    // Built once: every command step of a page asks, every time the page is drawn.
    nonisolated(unsafe) private static let zeroAsks = #/\bzero (run|ask|approve)\b/#
    nonisolated(unsafe) private static let askID = #/ask ([a-z0-9]{6})/#

    public func ask(in asks: [Ask], session: String) -> Ask? {
        guard case let .command(command, _, output, _, _, _) = kind,
            command.firstMatch(of: Self.zeroAsks) != nil
        else { return nil }
        let own = asks.filter { $0.isAgents(in: session) }
        if let id = output.firstMatch(of: Self.askID).map({ String($0.output.1) }),
            let ask = own.first(where: { $0.id == id })
        {
            return ask
        }
        let since = date?.addingTimeInterval(-5) ?? .distantPast
        return own.filter { $0.createdAt >= since && command.contains(($0.kind == .run ? $0.command : nil) ?? $0.title) }
            .min { $0.createdAt < $1.createdAt }
    }
}

extension Ask {
    /// The zerod session that asked, when one did.
    public var session: String? { agent.ref ?? (agent.name.hasPrefix("zerod-") ? String(agent.name.dropFirst("zerod-".count)) : nil) }

    /// The agent's own ask in this session (`zero ask`, `approve`, `run`), not the provider's questions and approvals.
    public func isAgents(in session: String) -> Bool {
        self.session == session && request == nil && ![.note, .message].contains(kind)
    }
}

extension BoardRow {
    /// A risk column's cell that opens with its level ("medium. No dry run for the backfill", "Merge risk: high"): the
    /// level, and whatever follows it.
    public static func risk(_ text: String) -> (String, String)? {
        var rest = text.trimmingCharacters(in: .whitespaces)
        if let colon = rest.range(of: ":"), rest[..<colon.lowerBound].localizedCaseInsensitiveContains("risk") {
            rest = String(rest[colon.upperBound...]).trimmingCharacters(in: .whitespaces)
        }
        guard let level = ["low", "medium", "high"].first(where: { rest.lowercased().hasPrefix($0) }) else { return nil }
        let after = rest.dropFirst(level.count)
        guard after.isEmpty || !(after.first?.isLetter ?? false) else { return nil }
        return (level, after.trimmingCharacters(in: CharacterSet(charactersIn: ".,;:—– ")))
    }
}

/// A cell of a table an agent handed over (`zero table`), as the Mac and the phone draw it: a risk column's grade
/// with the gaps behind it, a state as the board's pill, a dash for nothing, or words.
public enum TableCell: Equatable, Sendable {
    case risk(level: String, gaps: String)
    case state(BoardRow.State)
    case empty
    case text(String)

    public static func of(_ text: String, column: String) -> TableCell {
        if column.localizedCaseInsensitiveContains("risk"), let (level, rest) = BoardRow.risk(text) {
            return .risk(level: level, gaps: rest)
        }
        if let state = BoardRow.State.named(text) { return .state(state) }
        if ["", "-", "—", "–"].contains(text) { return .empty }
        return .text(text)
    }
}

extension BoardRow.State {
    /// A cell that names a state, in the board's words or the agents' usual ones.
    public static func named(_ text: String) -> Self? {
        switch text.trimmingCharacters(in: .whitespaces).lowercased() {
        case "needs you", "needsyou": .needsYou
        case "blocked", "waiting": .waiting
        case "over to you", "handed": .handed
        case "trouble", "in trouble", "failed", "stuck": .trouble
        case "working": .working
        case "done", "completed", "merged": .done
        case "replied", "answered": .answered
        case "idle": .idle
        case "offline": .offline
        default: nil
        }
    }
}

extension BoardRow {
    /// How the sidebar orders tasks: by state (the board's own order), by name, or as they were dragged.
    public enum Sort: String, CaseIterable, Sendable { case state, name, manual }

    /// The rows as the sidebar shows them; `order` is the dragged one, a session per line, tasks not in it on top.
    public static func sorted(_ rows: [BoardRow], by sort: Sort, order: String) -> [BoardRow] {
        switch sort {
        case .state: return rows
        case .name: return rows.sorted { $0.task.localizedStandardCompare($1.task) == .orderedAscending }
        case .manual:
            let rank = Dictionary(
                order.split(separator: "\n").enumerated().map { (String($1), $0) }, uniquingKeysWith: { first, _ in first })
            // Never dragged: on top, newest first (ids grow with time), never by state, so a row doesn't move when
            // it comes to need the user.
            return rows.sorted { a, b in
                switch (rank[a.session], rank[b.session]) {
                case let (x?, y?): x < y
                case (nil, _?): true
                case (_?, nil): false
                case (nil, nil): a.session > b.session
                }
            }
        }
    }

    /// The rows with the task open held at `index`, the place it had when it was opened: its state changing as it's
    /// read (Replied to Read) re-sorts it, and the row just clicked moved away under the pointer. It takes its own
    /// place once another task opens.
    public static func kept(_ rows: [BoardRow], open: String?, at index: Int?) -> [BoardRow] {
        guard let open, let index, let from = rows.firstIndex(where: { $0.session == open }) else { return rows }
        var out = rows
        let row = out.remove(at: from)
        out.insert(row, at: min(index, out.count))
        return out
    }

    /// What the row says of where it is (`now`), when it's the agent's note: zerod falls back to its last answer's
    /// first line of prose, which the conversation beside the details pane already shows. Nil then, or with nothing.
    public static func note(_ now: String?, answer: String?) -> String? {
        guard let now, !now.isEmpty else { return nil }
        guard let answer, let first = firstProse(answer) else { return now }
        return first == now ? nil : now
    }

    /// An answer's first line of prose, as zerod's board reads it (board.rs): trimmed, not a table row, heading, rule or
    /// Zero's ending; a list item without its marker.
    static func firstProse(_ answer: String) -> String? {
        let lines = answer.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline).map {
            $0.trimmingCharacters(in: .whitespaces)
        }
        guard let line = lines.first(where: isProse) else { return nil }
        for marker in ["- ", "* "] where line.hasPrefix(marker) {
            return String(line.dropFirst(marker.count)).trimmingCharacters(in: .whitespaces)
        }
        let digits = line.prefix { $0.isASCII && $0.isNumber }
        if !digits.isEmpty, line.dropFirst(digits.count).hasPrefix(". ") {
            return String(line.dropFirst(digits.count + 2)).trimmingCharacters(in: .whitespaces)
        }
        return line
    }

    private static func isProse(_ line: String) -> Bool {
        let says = ["|", "#", "---", "[zero:"]
        return !line.isEmpty && !says.contains { line.hasPrefix($0) }
    }

    /// The sidebar row that holds `task` under `lead`: the lead's own, or the direct worker `task` is under (a worker's
    /// workers have no rows). None when it isn't under this lead.
    public static func sidebarRow(of task: String, under lead: String, parents: [String: String]) -> String? {
        var id = task
        for _ in 0...parents.count {
            if id == lead { return lead }
            guard let parent = parents[id] else { return nil }
            if parent == lead { return id }
            id = parent
        }
        return nil
    }

    /// The kept order after a drag: `ids` (one workspace's rows, as now arranged) in place of theirs, every other
    /// workspace's kept as it was, so arranging one doesn't undo the others.
    public static func arranged(_ ids: [String], in order: String) -> String {
        let moved = Set(ids)
        return (ids + order.split(separator: "\n").map(String.init).filter { !moved.contains($0) }).joined(separator: "\n")
    }
}

/// How long something took, as a conversation says it: "Thought for 8s", "Worked for 2m 37s"; under a second, "for a
/// moment" (a "0s" reads as something broken).
public enum Took {
    public static func length(_ seconds: TimeInterval) -> String {
        let s = max(0, Int(seconds))
        if s < 60 { return "\(s)s" }
        if s < 3600 { return "\(s / 60)m \(s % 60)s" }
        return "\(s / 3600)h \(s % 3600 / 60)m"
    }

    /// "Worked for 2m 37s". Finished, a zero tail is dropped ("8m", "2h"): a "0s" reads as something broken. `live`
    /// (a counter ticking each second) keeps both parts, so its width holds from "17m 0s" to "17m 1s".
    public static func text(_ verb: String, _ seconds: TimeInterval?, live: Bool = false) -> String {
        guard let seconds else { return verb }
        guard seconds >= 1 else { return verb + " for a moment" }
        let said = length(seconds)
        let finished = live ? said : said.replacingOccurrences(of: #" 0[sm]$"#, with: "", options: .regularExpression)
        return verb + " for " + finished
    }
}

/// A tool as people say it, and its arguments as their values: "Linear · list comments", "ENG-9737 · 5".
/// A message sent from here that its conversation doesn't have yet (its agent still starting, say): shown at once,
/// as yours, until the conversation has a message of yours from after it was sent.
public struct Sending: Identifiable, Equatable, Sendable {
    public let id: String
    public let text: String
    public let images: [String]
    /// When it was sent, in milliseconds since 1970, as items' times are.
    public let at: Int
    public init(text: String, images: [String], at: Int = Int(Date().timeIntervalSince1970 * 1000)) {
        self.init(id: "sending-\(UUID().uuidString)", text: text, images: images, at: at)
    }
    /// `id`: one the message has already, a queued one steered from the strip (its row's), which zerod's item keeps.
    public init(id: String, text: String, images: [String], at: Int = Int(Date().timeIntervalSince1970 * 1000)) {
        self.id = id; self.text = text; self.images = images; self.at = at
    }

    /// The same message, what it shows filled in (a video's stills, cut after it was shown): the same bubble.
    public func with(text: String, images: [String]) -> Sending { Sending(id: id, text: text, images: images, at: at) }

    /// The conversation's items, then those sent and not in it yet.
    public static func merge(_ items: [ConversationItem], _ sending: [Sending]) -> [ConversationItem] {
        guard !sending.isEmpty else { return items }
        let latest = items.last { if case .user = $0.kind { true } else { false } }?.at ?? 0
        let waiting = sending.filter { latest < $0.at }
        return items
            + waiting.map {
                ConversationItem(id: $0.id, turn: nil, kind: .user(text: $0.text, images: $0.images), status: .done, at: $0.at, sent: $0.id)
            }
    }

    /// The ids of messages of yours the conversation shows: zerod's items (by the id they went with), and Zero's own
    /// copies of those just sent. A queued row with one of them is in the conversation, not the strip.
    public static func carried(_ items: [ConversationItem], _ sending: [Sending]) -> Set<String> {
        Set(items.compactMap(\.sent)).union(sending.map(\.id))
    }
}

/// What a task is called: the name it was given, its title, the gist of your first message, or its agent and folder.
public enum TaskName {
    public static func of(_ conversation: Conversation) -> String {
        if let label = conversation.label, !label.isEmpty { return label }
        if let title = conversation.title, !title.isEmpty { return title }
        for item in conversation.items {
            if case let .user(text, _) = item.kind, let gist = gist(of: text) { return gist }
        }
        #if os(macOS)
            let folder = Projects.name(of: conversation.cwd)
        #else
            // The phone has no names of its own for folders (Projects isn't part of its build).
            let folder = (conversation.cwd as NSString).lastPathComponent
        #endif
        return "\(conversation.provider.title) in \(folder)"
    }

    /// A prompt's first line as a name: its first five words, when it has at least three.
    public static func gist(of prompt: String) -> String? {
        let line = prompt.split(whereSeparator: \.isNewline).first.map(String.init) ?? ""
        let words = line.split(separator: " ").map { $0.trimmingCharacters(in: .punctuationCharacters.subtracting(["'"])) }.filter {
            !$0.isEmpty
        }
        guard words.count >= 3 else { return nil }
        let kept = words.prefix(5).joined(separator: " ")
        return kept.prefix(1).uppercased() + kept.dropFirst() + (words.count > 5 ? "…" : "")
    }
}

/// A notice's words, its links (a server's sign-in) ready to open; anything else as it was written, not read as
/// Markdown (a command's `*` stays a `*`).
public enum NoticeText {
    public static func attributed(_ text: String) -> AttributedString {
        guard text.contains("](http"), let linked = try? AttributedString(markdown: text) else { return AttributedString(text) }
        return linked
    }

    /// Where each of Zero's words about an ask starts: two delivered as one message (the agent busy when both came)
    /// are split at these, so each is read on its own.
    private static let openings = [
        "The user ran your command ", "The user stopped your command ", "The user rejected your command ", "The user answered your ask ",
        "The user declined your ask ", "The user approved your ask ", "Your ask ",
    ]

    /// Whether a line starts one of Zero's words about an ask ("Your ask " only when it expired).
    private static func starts(_ line: Substring) -> Bool {
        openings.contains { line.hasPrefix($0) } && (!line.hasPrefix("Your ask ") || line.contains(" expired without an answer"))
    }

    /// A part's notices, one each (a message is split at its from-lines first, `ConversationItem.parts`): a line
    /// starting one of Zero's words about an ask starts the next, never inside a fence (a command's output). Anything
    /// else is one notice, as it was written.
    public static func notices(_ text: String) -> [String] {
        guard starts(Substring(text)) else { return [text] }
        var groups: [[Substring]] = []
        var fenced = false
        for line in text.split(separator: "\n", omittingEmptySubsequences: false) {
            if line.hasPrefix("```") { fenced.toggle() }
            if groups.isEmpty || (!fenced && starts(line)) {
                groups.append([line])
            } else {
                groups[groups.count - 1].append(line)
            }
        }
        let joined = groups.map { $0.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines) }
        return joined.filter { !$0.isEmpty }
    }

    /// Zero's word to an agent about one of its asks, as its folded row reads to the user: which ask and what came of
    /// it, as Earlier's row says it ("Ship it? · Yes", "gh pr checks 151 · ran, exited 1"), not "The user answered
    /// your ask…", which is written for the agent. Its first notice only. Nil for anything else.
    public static func headline(_ text: String, ask: (String) -> Ask? = { _ in nil }) -> String? {
        parts(text, ask: ask).map { "\($0.name) · \($0.outcome)" }
    }

    /// The headline's parts: the ask's name (`command`: it is a command, drawn monospaced) and what came of it. `ask`
    /// finds the ask by its id: an approval's title then asks (`Ask.asked`), a run takes its list name
    /// (`Ask.listTitle`) and its end (`Ask.runEnd`). Without it, the name and the words as zerod wrote them.
    public static func parts(_ text: String, ask: (String) -> Ask? = { _ in nil }) -> (name: String, command: Bool, outcome: String)? {
        let notice = notices(text).first ?? text
        let ran = notice.hasPrefix("The user ran your command ") || notice.hasPrefix("The user stopped your command ")
        if ran || notice.hasPrefix("The user rejected your command ") {
            let (id, command) = quoted(notice, open: " (`", close: "`)")
            let found = ask(id)
            let line = command.split(separator: "\n").first.map(String.init) ?? command
            let name = found?.listTitle ?? line
            let outcome = ran ? (found?.runEnd ?? ended(notice)) : "declined"
            return (name, found.map { $0.commandLine != nil } ?? true, outcome)
        }
        let outcome: String
        if notice.hasPrefix("The user answered your ask "), let colon = notice.range(of: "\"): ") {
            let rest = notice[colon.upperBound...]
            outcome = rest.split(separator: "\n", maxSplits: 1, omittingEmptySubsequences: false).first.map(String.init) ?? ""
        } else if notice.hasPrefix("The user declined your ask ") {
            outcome = "declined"
        } else if notice.hasPrefix("Your ask "), notice.contains(" expired without an answer") {
            outcome = "expired"
        } else {
            return nil
        }
        let (id, title) = quoted(notice, open: " (\"", close: "\")")
        return (ask(id)?.asked ?? (title.isEmpty ? "Ask" : title), false, outcome)
    }

    /// A run's end in `Ask.runEnd`'s words, read from zerod's text.
    private static func ended(_ notice: String) -> String {
        if notice.contains("Zero lost track of it") { return "lost" }
        if notice.hasPrefix("The user stopped your command ") { return "stopped" }
        guard let failed = notice.range(of: "It FAILED with exit ") else { return "ran" }
        let code = notice[failed.upperBound...].prefix { $0.isNumber || $0 == "-" }
        return "ran, exited \(code)"
    }

    /// The id before what zerod quotes ("your ask ID (\"…\")", "your command ID (`…`)"), and the quoted words.
    private static func quoted(_ notice: String, open: String, close: String) -> (id: String, words: String) {
        guard let start = notice.range(of: open), let end = notice.range(of: close, range: start.upperBound..<notice.endIndex)
        else { return ("", "") }
        let id = notice[..<start.lowerBound].split(separator: " ").last.map(String.init) ?? ""
        return (id, String(notice[start.upperBound..<end.lowerBound]))
    }

    /// Zero's word to a task moved under a lead (adopt.rs): the lead's name and session, for "Moved under …" with the
    /// name opening it. The words themselves are for the agent (the id, "you report to it"). Nil for anything else.
    public static func moved(_ text: String) -> (name: String, id: String)? {
        let lead: Substring
        if let end = text.range(of: ") took this task on: you're its worker now") {
            lead = text[..<end.lowerBound]
        } else if let end = text.range(of: "): you're its worker now"),
            let under = text[..<end.lowerBound].range(of: " moved this task under ")
        {
            lead = text[under.upperBound..<end.lowerBound]
        } else {
            return nil
        }
        return named(lead)
    }

    /// Zero's word to a lead given a worker (adopt.rs): the worker's name and session, for "Took on …" with the name
    /// opening it. The words themselves are for the agent. Nil for anything else.
    public static func adopted(_ text: String) -> (name: String, id: String)? {
        guard let start = text.range(of: " gave you a worker: "),
            let end = text.range(of: "). Its reports come to you from now on", range: start.upperBound..<text.endIndex)
        else { return nil }
        return named(text[start.upperBound..<end.lowerBound])
    }

    /// "Name (id": the id is the last parenthesis, as the name may hold its own.
    private static func named(_ task: Substring) -> (name: String, id: String)? {
        guard let open = task.range(of: " (", options: .backwards) else { return nil }
        return (String(task[..<open.lowerBound]), String(task[open.upperBound...]))
    }
}

/// Nucleo's pixel family marks the lines an agent is responsible for: a worker's report, another task's message, its own
/// wake-up, the steps it took through `zero`. Zero's own lines keep the UI family. One mapping, read from what zerod
/// writes; each icon is `px-<name>`, with a Lucide fallback (scripts/lucide.txt).
public enum AgentIcons {
    /// A worker's state in its report (heard.rs report), in the words zerod writes after its name.
    private static let states: [(String, String)] = [
        (" is waiting on the user's answer", "px-circle-question"),
        (" is waiting on a background run", "px-bot-task"),
        (" is waiting:", "px-robot-sleeping"),
        (" finished:", "px-robot-heart"),
        (" failed:", "px-bot-xmark"),
        (" looks stuck:", "px-robot-angry"),
        (" hit a usage limit", "px-robot-minus"),
        (" is blocked:", "px-robot-ban"),
        (" stopped: its process ended", "px-bot-minus"),
        (" stopped without an answer", "px-robot"),
    ]

    /// A message given to the session (ConversationItem.from): a worker's report by its state, another task's words,
    /// its own scheduled wake-up. Nil for Zero's own words.
    public static func given(from: String, text: String) -> String? {
        if from == "zero" { return text.hasPrefix("Scheduled: ") ? "px-robot-time" : nil }
        guard text.hasPrefix("Worker ") else { return "px-bots" }
        let line = text.split(whereSeparator: \.isNewline).first.map(String.init) ?? text
        // The earliest state named: the worker's own name comes before it, and may hold any words.
        let found = states.compactMap { state, icon in line.range(of: state).map { ($0.lowerBound, icon) } }
        return found.min { $0.0 < $1.0 }?.1 ?? "px-robot"
    }

    /// A worker's report line (heard.rs) as its name and what it says after it, split at the earliest state named.
    public static func worker(_ text: String) -> (name: String, says: String)? {
        guard text.hasPrefix("Worker ") else { return nil }
        let line = text.split(whereSeparator: \.isNewline).first.map(String.init) ?? text
        let found = states.compactMap { state, _ in line.range(of: state) }
        guard let state = found.min(by: { $0.lowerBound < $1.lowerBound }) else { return nil }
        let name = line[line.index(line.startIndex, offsetBy: 7)..<state.lowerBound]
        return (String(name), String(line[line.index(after: state.lowerBound)...]))
    }

    /// A quiet line an agent caused: what it follows, said as it followed it (or opened it).
    public static func notice(_ text: String) -> String? { text.hasPrefix("Following ") ? "px-robot-search" : nil }

    public struct Step: Equatable, Sendable {
        public let icon: String
        public let words: String
        public let detail: String
        public init(icon: String, words: String, detail: String) { self.icon = icon; self.words = words; self.detail = detail }
    }

    /// A `zero` command the agent ran, named for what it did; nil for the rest (asks have cards, lookups stay commands).
    /// Shown so only once it succeeded: a refused `zero done` is still a command.
    public static func step(_ command: String) -> Step? {
        let words = shellWords(command)
        guard words.count >= 2, words[0] == "zero" else { return nil }
        let args = Array(words.dropFirst(2))
        let (positional, flags) = split(args)
        let first = positional.first ?? ""
        switch words[1] {
        case "spawn": return Step(icon: "px-robot-plus", words: "Started a worker", detail: flags["label"] ?? first)
        case "send" where !first.isEmpty: return Step(icon: "px-envelope-arrow-right", words: "Wrote to", detail: first)
        case "note": return Step(icon: "px-robot-pen", words: "Noted", detail: first)
        case "issue" where positional.count >= 2:
            return Step(
                icon: "px-ticket", words: positional[0] + " → " + positional[1], detail: positional.dropFirst(2).joined(separator: " "))
        case "later" where first == "save":
            return Step(icon: "px-bookmark-plus", words: "Saved for later", detail: positional.dropFirst().joined(separator: " "))
        case "follow" where !first.isEmpty: return Step(icon: "px-robot-search", words: "Followed", detail: short(first))
        case "watch":
            if let dash = args.firstIndex(of: "--") {
                return Step(icon: "px-eye", words: "Watching", detail: args[(dash + 1)...].joined(separator: " "))
            }
            return flags["file"].map { Step(icon: "px-eye", words: "Watching", detail: $0) }
        case "done" where flags["ask"] == nil: return Step(icon: "px-circle-check", words: "Done", detail: first)
        case "blocked": return Step(icon: "px-robot-ban", words: "Blocked", detail: first)
        default: return nil
        }
    }

    /// A pull request's or issue's address as people say it: acme/app#318.
    private static func short(_ url: String) -> String {
        guard let parts = URL(string: url)?.pathComponents.filter({ $0 != "/" }), parts.count == 4, ["pull", "issues"].contains(parts[2])
        else { return url }
        return "\(parts[0])/\(parts[1])#\(parts[3])"
    }

    /// The arguments before `--`: positional ones, and each flag's value (a flag followed by another flag, or by
    /// nothing, has an empty one).
    private static func split(_ args: [String]) -> ([String], [String: String]) {
        var positional: [String] = [], flags: [String: String] = [:], index = 0
        while index < args.count, args[index] != "--" {
            let arg = args[index]
            if arg.hasPrefix("--") {
                let next = index + 1 < args.count && !args[index + 1].hasPrefix("--") ? args[index + 1] : nil
                flags[String(arg.dropFirst(2))] = next ?? ""
                index += next == nil ? 1 : 2
            } else {
                positional.append(arg)
                index += 1
            }
        }
        return (positional, flags)
    }

    /// A command line's words as a shell reads them: quotes group, backslashes escape.
    /// ponytail: no $(…), globs or variables; a command using them shows as a command.
    static func shellWords(_ line: String) -> [String] {
        var words: [String] = [], word = "", quote: Character?, escaped = false, started = false
        for c in line.trimmingCharacters(in: .whitespacesAndNewlines) {
            if escaped {
                word.append(c); escaped = false
            } else if c == "\\", quote != "'" {
                escaped = true; started = true
            } else if let q = quote {
                if c == q { quote = nil } else { word.append(c) }
            } else if c == "\"" || c == "'" {
                quote = c; started = true
            } else if c == " " || c == "\t" || c == "\n" {
                if started { words.append(word); word = ""; started = false }
            } else {
                word.append(c); started = true
            }
        }
        if started { words.append(word) }
        return words
    }
}

/// The agent's own line on its advisor's advice ("Advisor: …", as zerod's prompt asks after each call), folded into the
/// call's step as `advisor-took`: the newer advisors' advice comes back encrypted, for the agent alone, so what the agent
/// took from it is all there is to show. Advice an older advisor gave in plain words stays the step's, as the advisor's.
public enum Advice {
    static let mark = "Advisor:"

    public static func folded(_ items: [ConversationItem]) -> [ConversationItem] {
        var out: [ConversationItem] = []
        // The advisor's step waiting for the agent's line on it: thinking may come between, nothing else.
        var waiting: Int?
        for var item in items {
            switch item.kind {
            case let .tool("advisor", detail):
                out.append(item)
                waiting = detail.isEmpty && item.status == .done ? out.count - 1 : nil
                continue
            case .reasoning:
                out.append(item)
                continue
            case .agent(text: "", _):
                // Words not yet come, or none left once zerod took the line away: nothing to show.
                continue
            case let .agent(text, final):
                guard let step = waiting else { break }
                let words = text.drop { $0.isWhitespace }
                // Its first words still arriving: not shown as words, then taken away.
                if words.count < mark.count, mark.hasPrefix(words) { continue }
                guard words.hasPrefix(mark) else { break }
                let line = words.prefix { $0 != "\n" }
                out[step].kind = .tool(name: "advisor-took", detail: line.dropFirst(mark.count).trimmingCharacters(in: .whitespaces))
                let rest = words.dropFirst(line.count).trimmingCharacters(in: .whitespacesAndNewlines)
                waiting = nil
                if rest.isEmpty { continue }
                item.kind = .agent(text: rest, finalAnswer: final)
            default: break
            }
            waiting = nil
            out.append(item)
        }
        return out
    }
}

public enum ToolNames {
    /// The advisor's mark, on its steps and the pill that counts them.
    public static let advisorIcon = "graduation-cap"

    /// Its advisor's step ("advisor"), or the step with the agent's line on its advice folded in (Advice).
    public static func isAdvisor(_ raw: String) -> Bool { raw == "advisor" || raw == "advisor-took" }

    /// "Asked Fable": the advisor by name where the task has one, else said generally.
    public static func advisor(_ name: String?) -> String { "Asked " + (name ?? "its advisor") }

    /// "mcp__linear-server__list_comments" → "Linear · list comments"; Claude Code's Agent tool is a subagent, said so,
    /// and its advisor (zerod's "advisor" step) is consulted; anything else as it is.
    public static func name(_ raw: String) -> String {
        if raw == "Agent" || raw == "Task" { return "Subagent" }
        if isAdvisor(raw) { return advisor(nil) }
        guard raw.hasPrefix("mcp__") else { return raw }
        let parts = raw.dropFirst("mcp__".count).components(separatedBy: "__")
        guard parts.count >= 2 else { return raw }
        // "linear-server", "plugin_zero_zero": the service's own name, its last word.
        let server =
            parts[0].replacingOccurrences(of: "-server", with: "").split(whereSeparator: { $0 == "_" || $0 == "-" }).last.map(String.init)
            ?? parts[0]
        return server.capitalized + " · " + parts[1...].joined(separator: " ").replacingOccurrences(of: "_", with: " ")
    }

    /// The web page a step is about (WebFetch's url, a browser tool's): the first argument that is a web link, so its
    /// line can open it without opening the step.
    public static func link(_ raw: String) -> URL? {
        guard let data = raw.data(using: .utf8), let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            return nil
        }
        return object.values.lazy.compactMap { $0 as? String }
            .first { $0.hasPrefix("https://") || $0.hasPrefix("http://") }
            .flatMap { URL(string: $0) }
    }

    /// A JSON object's values, shortest first (what it's about before what it says); anything else as it is.
    public static func detail(_ raw: String) -> String {
        guard let data = raw.data(using: .utf8), let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            return raw
        }
        let values: [String] = object.values.compactMap { value in
            switch value {
            case let text as String: text
            case let number as NSNumber: number.stringValue
            case let list as [Any]: list.map { "\($0)" }.joined(separator: ", ")
            default: nil
            }
        }
        return values.sorted { $0.count < $1.count }.joined(separator: " · ")
    }
}

/// A command as a step's row says it, when the agent gave no words for what it does: the line that says something.
/// A heredoc's first line is only its interpreter (`python3 - <<'EOF'`), so its body's first line goes with it; a
/// leading `cd somewhere &&` is where, not what.
public enum CommandText {
    nonisolated(unsafe) private static let heredoc = #/\s*<<-?\s*['"]?\w+['"]?/#
    nonisolated(unsafe) private static let cd = #/^cd\s+\S+\s*&&\s*/#

    public static func line(_ command: String) -> String {
        let lines = command.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        guard var first = lines.first else { return "" }
        first = first.replacing(cd, with: "")
        guard first.contains(heredoc) else { return first }
        let head = first.replacing(heredoc, with: "")
        return lines.count > 1 ? head + " · " + lines[1] : head
    }
}

/// A run of steps folded to one line, as Codex says them: "Thought, ran 3 commands, edited a file".
public enum StepSummary {
    public static func text(_ steps: [ConversationItem]) -> String {
        var thought = false, commands = 0, files = 0, tools = 0, other = 0
        for step in steps {
            switch step.kind {
            case .reasoning: thought = true
            case .command: commands += 1
            case let .fileChange(changes): files += changes.count
            case .tool: tools += 1
            default: other += 1
            }
        }
        let count = { (n: Int, one: String, word: String) in n == 1 ? one : "\(n) \(word)s" }
        var parts: [String] = []
        if thought { parts.append("thought") }
        if commands > 0 { parts.append("ran " + count(commands, "a command", "command")) }
        if files > 0 { parts.append("edited " + count(files, "a file", "file")) }
        if tools > 0 { parts.append("used " + count(tools, "a tool", "tool")) }
        if other > 0 { parts.append(count(other, "a step", "step")) }
        let text = parts.joined(separator: ", ")
        return text.prefix(1).uppercased() + text.dropFirst()
    }
}

/// Where a prefix of an answer's Markdown source ends in its styled text, by matching their words in order: for
/// reading an answer out against its text styled once, rather than styling each read part again (RevealText).
/// A word the styled text doesn't have (a link's address, a mark on its own) is passed over; what's matched after it
/// puts the two back in step. Never ahead: through a prefix, only words matched within it count.
public struct RevealMarks {
    /// Each matched word's end: in the source (characters), in the styled text (UTF-16).
    private var marks: [(source: Int, styled: Int)] = []
    private let sourceLength: Int
    private let styledLength: Int

    public init(source: String, styled: String) {
        sourceLength = source.count
        styledLength = styled.utf16.count
        let shown = Self.styledWords(styled)
        let words = Self.words(source)
        var next = 0
        for (index, word) in words.enumerated() {
            // A few words on, the usual case; further only if the word after it matches next too (a run of words the
            // source doesn't have, a link shown by its title: matched only nearby, the place was lost for good).
            let near = shown[next..<min(shown.count, next + 6)].firstIndex { $0.key == word.key }
            let far =
                near
                ?? shown[next..<min(shown.count, next + 64)].indices.first { at in
                    shown[at].key == word.key && index + 1 < words.count && at + 1 < shown.count
                        && shown[at + 1].key == words[index + 1].key
                }
            guard let found = far else { continue }
            marks.append((word.end, shown[found].end))
            next = found + 1
        }
    }

    /// Where the first `count` characters of the source end in the styled text: the end of the last word matched
    /// within them, or all of it once the source is read through.
    public func styled(through count: Int) -> Int {
        if count >= sourceLength { return styledLength }
        var low = 0, high = marks.count
        while low < high {
            let mid = (low + high) / 2
            if marks[mid].source <= count { low = mid + 1 } else { high = mid }
        }
        return low == 0 ? 0 : marks[low - 1].styled
    }

    /// The styled text's words, by its scalars: where they end in UTF-16, which is all that's needed of it (its
    /// characters, walked as the source's are, were most of the time each styling took).
    private static func styledWords(_ text: String) -> [(key: String, end: Int)] {
        var words: [(key: String, end: Int)] = []
        var key = String.UnicodeScalarView()
        var offset = 0
        var end = 0
        for scalar in text.unicodeScalars {
            offset += scalar.utf16.count
            if scalar.properties.isWhitespace {
                if !key.isEmpty { words.append((String(key), end)); key = String.UnicodeScalarView() }
            } else if scalar.properties.isAlphabetic || scalar.properties.numericType != nil {
                key.append(scalar)
                end = offset
            } else if !key.isEmpty {
                end = offset
            }
        }
        if !key.isEmpty { words.append((String(key), end)) }
        return words
    }

    /// The source's words as letters and digits only, kept as the styled text's are (by scalar, so a letter with a
    /// combining mark keys the same on both sides), with where each ends: in characters, as reading counts them. A code
    /// fence's line is passed over: its language isn't in the styled text, and matched into the code it showed it early.
    private static func words(_ text: String) -> [(key: String, end: Int)] {
        var words: [(key: String, end: Int)] = []
        var key = String.UnicodeScalarView()
        var offset = 0
        var end = 0
        var line = ""
        var fence = false
        for character in text {
            offset += 1
            if character.isNewline {
                line = ""; fence = false
            } else if line.count < 3 {
                line.append(character)
                if line == "```" || line == "~~~" { fence = true }
            }
            if character.isWhitespace || fence {
                if !key.isEmpty { words.append((String(key), end)); key = String.UnicodeScalarView() }
                continue
            }
            let letters = character.unicodeScalars.filter { $0.properties.isAlphabetic || $0.properties.numericType != nil }
            if !letters.isEmpty {
                key.append(contentsOf: letters)
                end = offset
            } else if !key.isEmpty {
                end = offset
            }
        }
        if !key.isEmpty { words.append((String(key), end)) }
        return words
    }
}

/// How wide a table's columns are, from their content: `natural` each column's widest cell on one line, `least` its
/// longest word (each with its padding), `total` the table's width. A column that fits in an even share keeps its
/// natural width; the rest share what's left by their length, none narrower than its longest word. Equal shares
/// left a one-word column half the table while a long one wrapped line after line.
public enum TableColumns {
    public static func widths(natural: [CGFloat], least: [CGFloat], total: CGFloat) -> [CGFloat] {
        let count = natural.count
        guard count > 0 else { return [] }
        let sum = natural.reduce(0, +)
        // All fit on one line: the room over goes to each by its length.
        if sum <= total { return natural.map { $0 / max(sum, 1) * total } }
        var widths = natural
        var fixed = Set<Int>()
        // Short columns first: one that fits in an even share of what's left keeps its natural width.
        while true {
            let free = (0..<count).filter { !fixed.contains($0) }
            let room = total - fixed.reduce(0) { $0 + widths[$1] }
            let fits = free.filter { natural[$0] <= room / CGFloat(max(free.count, 1)) }
            if fits.isEmpty { break }
            for i in fits { fixed.insert(i); widths[i] = natural[i] }
        }
        // The long ones by their length, a column too narrow for its longest word held at that.
        while true {
            let free = (0..<count).filter { !fixed.contains($0) }
            guard !free.isEmpty else { break }
            let room = total - fixed.reduce(0) { $0 + widths[$1] }
            let length = free.reduce(0) { $0 + natural[$1] }
            for i in free { widths[i] = room * natural[i] / max(length, 1) }
            let tight = free.filter { widths[$0] < least[$0] }
            if tight.isEmpty { break }
            for i in tight { fixed.insert(i); widths[i] = least[i] }
        }
        // Words wider than the table, together: all of them shrunk alike.
        let all = widths.reduce(0, +)
        return all > total ? widths.map { $0 / all * total } : widths
    }
}

extension ConversationItem {
    /// One part of a message Zero gave the session: who it is from (a session id, or "zero") and its words.
    public struct GivenPart: Equatable, Sendable {
        public let from: String
        public let text: String
        public init(from: String, text: String) { self.from = from; self.text = text }
    }

    /// A given message in its parts. zerod joins the reports that waited with "\n\n", each part with its own
    /// `<!-- from: X -->` line (send.rs `deliver`); `from(_:)` reads only the first. Split at every such line outside a
    /// fence (a command's output), each part keeping its own sender, so nothing after the first part is hidden.
    public static func parts(from first: String, text: String) -> [GivenPart] {
        var pieces: [(from: String, lines: [Substring])] = [(first, [])]
        var fenced = false
        for line in text.split(separator: "\n", omittingEmptySubsequences: false) {
            if line.hasPrefix("```") { fenced.toggle() }
            if !fenced, line.hasPrefix("<!-- from: "), let end = line.range(of: " -->") {
                let sender = String(line[line.index(line.startIndex, offsetBy: 11)..<end.lowerBound])
                pieces.append((sender, []))
            } else {
                pieces[pieces.count - 1].lines.append(line)
            }
        }
        let made = pieces.map { piece -> GivenPart in
            let words = piece.lines.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
            return GivenPart(from: piece.from, text: words)
        }
        let kept = made.filter { !$0.text.isEmpty }
        return kept.isEmpty ? [GivenPart(from: first, text: text)] : kept
    }

    /// A given message as the conversation shows it, a row each: its parts, and Zero's own split into its notices
    /// (`NoticeText.notices`). What a fold counts, and whose they are.
    public static func givenRows(from first: String, text: String) -> [GivenPart] {
        parts(from: first, text: text).flatMap { part -> [GivenPart] in
            guard part.from == "zero" else { return [part] }
            return NoticeText.notices(part.text).map { GivenPart(from: "zero", text: $0) }
        }
    }

    /// A block's given rows: none when it isn't a message Zero gave the session.
    public static func givenRows(_ block: TimelineBlock) -> [GivenPart] {
        guard case let .user(item) = block, case let .user(text, _) = item.kind, let given = from(text) else { return [] }
        return givenRows(from: given.from, text: given.text)
    }
}

import AppKit
import SwiftUI
import ZeroCore

/// What the inbox page shows, kept between visits: what's waiting, what's been answered, or one agent's asks.
enum InboxFilter {
    static let key = "inboxFilter"
    static let waiting = "waiting", answered = "answered"
    static func agent(_ name: String) -> String { "agent:" + name }
}

/// The inbox's own sidebar: what's waiting and what's been answered, then each agent that has asked you anything,
/// with how many of its asks wait on you.
struct InboxSidebar: View {
    @Bindable var controller: InboxController
    @AppStorage(InboxFilter.key) private var filter = InboxFilter.waiting

    var body: some View {
        let asks = AsksPage.asks(controller)
        let waiting = asks.filter { !$0.state.isFinal }
        // Agents by their latest ask, newest first.
        let agents = asks.reversed().reduce(into: [String]()) { names, ask in
            if !names.contains(ask.agent.name) { names.append(ask.agent.name) }
        }
        SidebarColumn(title: "Inbox") {
            ScrollView {
                VStack(alignment: .leading, spacing: 1) {
                    row(InboxFilter.waiting, "Waiting on you", count: waiting.count) { NucleoIcon("hand-3", size: 15) }
                    row(InboxFilter.answered, "Answered", count: nil) { NucleoIcon("circle-check", size: 15) }
                    if !agents.isEmpty {
                        SidebarHeading(text: "Agents")
                        ForEach(agents, id: \.self) { name in
                            let open = waiting.filter { $0.agent.name == name }.count
                            // Its task's state after its name, as the tasks sidebar shows a lead, its icon slot left empty;
                            // an asker with no task, a quiet dot.
                            let owner = taskRow(of: name, asks: asks)
                            let mark =
                                owner.map { AnyView(TaskStateIcon(state: $0.shownState)) }
                                ?? AnyView(Circle().fill(Theme.stroke).frame(width: 7, height: 7))
                            row(InboxFilter.agent(name), controller.store.displayName(of: name), count: open > 0 ? open : nil, state: mark)
                            {
                                Color.clear
                            }
                        }
                    }
                }
                .padding(.bottom, 36)
            }
            .thinScrollbar(outset: 10, remember: "sidebar.inbox") // in the sidebar's padding: at its edge, clear of the rows
        }
    }

    /// The task an agent asks from: its own session (a task's agent is "zerod-" and its session), or the row its asks
    /// are on.
    private func taskRow(of name: String, asks: [Ask]) -> BoardRow? {
        let board = controller.workspace?.board ?? []
        let ids = Set(asks.filter { $0.agent.name == name }.map(\.id))
        return board.first { "zerod-" + $0.session == name } ?? board.first { $0.asks.contains { ids.contains($0.id) } }
    }

    /// Three digits shown, then "999+": one fixed slot that wide on every row, so nothing moves; the whole count is in
    /// the tip.
    private static let cap = 999
    private static let most = "999+"
    private static func shown(_ count: Int) -> String { count > cap ? most : count.formatted() }

    private func row(
        _ id: String, _ title: String, count: Int?, state: AnyView? = nil, @ViewBuilder icon: () -> some View
    ) -> some View {
        Button {
            filter = id
        } label: {
            HStack(spacing: 9) {
                icon().foregroundStyle(.secondary).frame(width: 18)
                // The rest of the row, without a Spacer: one 9 pt gap before the state, not two.
                Text(title).font(.system(size: 13)).lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
                if let state { state.font(.system(size: 12)).fixedSize() }
                // An agent's count in one slot, there or not, as wide as the most it shows: every state icon in one column.
                if state != nil {
                    ZStack(alignment: .trailing) {
                        Text(Self.most).hidden()
                        Text((count ?? 0) > 0 ? Self.shown(count ?? 0) : "")
                    }
                    .font(.system(size: 12)).monospacedDigit().foregroundStyle(.secondary).lineLimit(1)
                    .tip((count ?? 0) > Self.cap ? (count ?? 0).formatted() : "")
                } else if let count, count > 0 {
                    Text(Self.shown(count)).font(.system(size: 12)).monospacedDigit().foregroundStyle(.secondary)
                        .tip(count > Self.cap ? count.formatted() : "")
                }
            }
            .foregroundStyle(.primary)
            .padding(.horizontal, 10).frame(height: 30)
        }
        .buttonStyle(Hovering(selected: filter == id))
    }
}

/// The inbox as a page: the board's table of asks, with the control bar's card for the one picked opening under its
/// row, so it's answered right there (the same card, answered here or in the panel alike).
struct AsksPage: View {
    @Bindable var controller: InboxController
    @AppStorage(InboxFilter.key) private var filter = InboxFilter.waiting
    @FocusState private var focus: String?
    /// The row whose card is open; the oldest waiting one until another is picked.
    @State private var picked: String?

    /// Asks for you (not notes or messages), one card for runs several agents asked for alike. Expired ones too, for
    /// the answered lists and the agents with them (`isForYou` leaves them out); `waiting` drops every finished one.
    static func asks(_ controller: InboxController) -> [Ask] {
        controller.store.asks.filter { $0.kind != .note && $0.kind != .message && $0.sameAs == nil }
    }

    static func waiting(_ controller: InboxController) -> [Ask] { asks(controller).filter { !$0.state.isFinal } }

    /// What the filter shows: waiting oldest first (a queue), answered newest first.
    private var shown: [Ask] {
        let all = Self.asks(controller)
        let answered = Array(
            all.filter(\.state.isFinal).sorted { ($0.answeredAt ?? $0.createdAt) > ($1.answeredAt ?? $1.createdAt) }.prefix(50))
        switch filter {
        case InboxFilter.waiting: return all.filter { !$0.state.isFinal }
        case InboxFilter.answered: return answered
        default:
            let name = String(filter.dropFirst("agent:".count))
            return all.filter { $0.agent.name == name && !$0.state.isFinal } + answered.filter { $0.agent.name == name }
        }
    }

    var body: some View {
        let asks = shown
        // "" is every row closed, on purpose.
        let open: String? =
            picked == "" ? nil : picked.flatMap { id in asks.first { $0.id == id }?.id } ?? asks.first { !$0.state.isFinal }?.id
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                // The page's name, as the Board's and Settings' pages have theirs: the filter, or the agent's name.
                PageTitle(text: title).padding(.bottom, 24)
                if !asks.isEmpty { table(asks, open: open) }
            }
            .centredColumn(1040)
            .padding(.vertical, PageTitle.top)
        }
        .thinScrollbar(remember: "inbox")
        .overlay { if asks.isEmpty { empty } }
        .onChange(of: filter) { picked = nil }
        .onChange(of: open, initial: true) { keyed = open }
        .onAppear(perform: watchKeys)
        .onDisappear {
            if let keys { NSEvent.removeMonitor(keys) }
            keys = nil
        }
    }

    private var title: String {
        switch filter {
        case InboxFilter.waiting: "Waiting on you"
        case InboxFilter.answered: "Answered"
        default: controller.store.displayName(of: agentShown ?? "")
        }
    }

    /// The agent filtered to, if any: its name then goes unsaid on every row and card.
    private var agentShown: String? { filter.hasPrefix("agent:") ? String(filter.dropFirst("agent:".count)) : nil }

    /// The open card, for the number keys.
    @State private var keyed: String?
    @State private var keys: Any?

    /// 1–9 pick the open card's options 1–9, as in the control bar's panel and on the docked card: in this window, while
    /// no text field has the keys. The panels (the bar's, a selector) have their own.
    private func watchKeys() {
        guard keys == nil else { return }
        let (keyed, controller) = ($keyed, controller)
        keys = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            guard !(event.window is NSPanel), !(event.window?.firstResponder is NSTextView),
                event.modifierFlags.intersection([.command, .control, .option]).isEmpty,
                let digit = event.charactersIgnoringModifiers.flatMap(Int.init), (1...9).contains(digit),
                let id = keyed.wrappedValue, let ask = controller.store.ask(id), ask.state == .waiting,
                digit <= ask.options.count
            else { return event }
            controller.choose(digit - 1, on: id)
            return nil
        }
    }

    private func table(_ asks: [Ask], open: String?) -> some View {
        // Headings only over rows: a lone open card has no columns.
        ListCard(headed: asks.contains { $0.id != open }) {
            line(head: true, ask: Text("Ask"), agent: agentShown == nil ? "Agent" : nil, since: Text("When"))
        } content: {
            // Lazy, never capped: every open ask stays reachable, and only the rows on screen are built (1,000 asks were
            // 1,000 rows laid out on every change).
            LazyVStack(spacing: 0) {
                ForEach(Array(asks.enumerated()), id: \.element.id) { index, ask in
                    if index > 0 { Hairline() }
                    // An agent's page lists its answered asks after its waiting ones: under a heading of their own.
                    if agentShown != nil, index > 0, ask.state.isFinal, !asks[index - 1].state.isFinal {
                        line(head: true, ask: Text("Answered"), agent: nil, since: EmptyView())
                        Hairline()
                    }
                    // Open, the row becomes the control bar's card (flat, to answer it here): the card says what the
                    // row did, so it isn't said twice. Its × (in its header) folds it back to a row.
                    if open == ask.id {
                        CardView(
                            ask: ask, controller: controller, focus: $focus, flat: true, namesAgent: agentShown == nil,
                            onFold: { picked = "" }
                        )
                        // At the rows' 18 pt edge (a flat card keeps 16 elsewhere: the details pane counts on it).
                        .padding(.horizontal, 2)
                        // On the list's own card, never a card raised in it; whether the task is done on the done
                        // card's own purple, as everywhere else it's asked.
                        .background(ask.doneCheck == true ? Theme.doneSurface : .clear)
                    } else {
                        Button {
                            picked = ask.id
                        } label: {
                            line(
                                head: false,
                                ask: HStack(spacing: 8) {
                                    rowTitle(ask)
                                    // A state, as a pill, not words after the time.
                                    if let state = answerPill(ask) {
                                        StatePill(text: state, color: ask.lost ? Theme.trouble : Theme.quiet).fixedSize()
                                    }
                                },
                                agent: agentShown == nil ? controller.store.displayName(of: ask.agent.name, label: ask.agent.label) : nil,
                                since: since(ask))
                        }
                        .buttonStyle(Hovering(radius: 0, fill: .clear, hover: Theme.row))
                    }
                }
            }
        }
    }

    /// A finished ask's state, as a pill: Declined and Expired everywhere (neither was answered), a run's end
    /// everywhere; Answered too on an agent's page, among its waiting asks.
    private func answerPill(_ ask: Ask) -> String? {
        switch ask.state {
        case .declined: "Declined"
        // A run's end in the words Earlier and the conversation give it (`Ask.runEnd`): Ran, Ran, exited 1, Lost.
        case .answered where ask.kind == .run: ask.runEndTitle
        case .answered where agentShown != nil: "Answered"
        case .expired: "Expired"
        default: nil
        }
    }

    /// What a row says: its title; a run under the default title, its command's first line, as the card shows it.
    @ViewBuilder private func rowTitle(_ ask: Ask) -> some View {
        if let first = ask.commandLine, let command = ask.command {
            Text(first).font(.system(size: 12, weight: .medium, design: .monospaced)).foregroundStyle(.primary).lineLimit(1).truncationMode(
                .tail
            )
            .tip(command)
        } else {
            Text(ask.asked).fontWeight(.medium).foregroundStyle(.primary).lineLimit(1).tip(ask.asked)
        }
    }

    /// No Kind column: the ask's title says what it is ("Run the migration…", "Add the MCP server Sentry?"). No Agent
    /// column either while one agent is filtered to.
    private func line(head: Bool, ask: some View, agent: String?, since: some View) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 16) {
            ask.frame(maxWidth: .infinity, alignment: .leading)
            if let agent { Text(agent).foregroundStyle(.secondary).lineLimit(1).frame(width: 180, alignment: .leading) }
            // "Nov 26 at 9:12 AM" on one line.
            since.frame(width: 130, alignment: .leading)
        }
        .font(head ? .system(size: 12, weight: .medium) : .system(size: 13))
        .tracking(head ? -0.2 : 0)
        .foregroundStyle(head ? AnyShapeStyle(.secondary) : AnyShapeStyle(.primary.opacity(0.85)))
        // One row height in both of a page's tables: a state pill's, the Board's tallest cell.
        .frame(minHeight: head ? 0 : 20).padding(.horizontal, 18).padding(.vertical, head ? 7 : 10)
        .contentShape(Rectangle())
    }

    /// When it was asked or answered, as every time in Zero is: secondary.
    private func since(_ ask: Ask) -> some View {
        let date = ask.state.isFinal ? (ask.answeredAt ?? ask.createdAt) : ask.createdAt
        // A time at a row's end, as everywhere: 12 secondary, its digits even.
        return WhenText(date: date).font(.system(size: 12)).monospacedDigit()
            .foregroundStyle(.secondary).lineLimit(1)
    }

    /// Nothing to show: said plainly, with what would show here.
    private var empty: some View {
        let (title, detail): (String, String?) =
            switch filter {
            case InboxFilter.waiting:
                ("You're all caught up", "Agents' questions and approvals land here.")
            // Beside a sidebar that already lists asks: the title alone.
            case InboxFilter.answered: ("Nothing answered yet", nil)
            default: ("Nothing from this agent yet", nil)
            }
        return EmptyState(title: title, detail: detail, icon: "inbox")
    }
}

/// An agent Zero doesn't run (Claude Code in a terminal, say), opened from the docked bar: its conversation
/// with you, as the panel shows it, with the box to message it.
struct AgentPage: View {
    @Bindable var controller: InboxController
    let name: String
    @FocusState private var focus: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                PageTitle(text: controller.store.displayName(of: name))
                AgentTimeline(controller: controller, focus: $focus)
            }
            .centredColumn(620)
            .padding(.vertical, PageTitle.top)
        }
        .thinScrollbar()
        .scrollIndicators(.never)
        .defaultScrollAnchor(.bottom)
        // The panel's conversation view follows the agent it's set to; the panel is hidden while the bar is docked.
        .onAppear { controller.agentFilter = name }
        .onDisappear { if controller.agentFilter == name { controller.agentFilter = nil } }
    }
}

/// What's written and attached in a composer and not sent yet, by composer ("task:<id>", "new"): kept as you type, so
/// quitting Zero (an update) loses none of it. Images are Zero's own copies (~/.zero/attachments), kept by path.
enum Drafts {
    private struct Draft: Codable { var text: String; var images: [String] }
    private static let key = "drafts"

    static func load(_ composer: String) -> (text: String, images: [URL])? {
        guard let data = UserDefaults.standard.dictionary(forKey: key)?[composer] as? Data,
            let draft = try? JSONDecoder().decode(Draft.self, from: data)
        else { return nil }
        return (draft.text, draft.images.filter { FileManager.default.fileExists(atPath: $0) }.map { URL(fileURLWithPath: $0) })
    }

    /// Nothing written or attached: gone.
    static func save(_ composer: String, text: String, images: [URL]) {
        var all = UserDefaults.standard.dictionary(forKey: key) ?? [:]
        all[composer] = text.isEmpty && images.isEmpty ? nil : try? JSONEncoder().encode(Draft(text: text, images: images.map(\.path)))
        UserDefaults.standard.set(all, forKey: key)
    }
}

/// Zero restarting for an update, said while it happens: what it's letting finish first (a task's command, for at most
/// a couple of minutes, counted down), then that the new version is starting. The tasks it paused say so themselves.
struct UpdatingBar: View {
    let updating: Workspace.Updating

    var body: some View {
        TimelineView(.periodic(from: .zeroBeat, by: 1)) { context in
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 9) {
                    Spinner().frame(width: 12, height: 12)
                    Text("Updating Zero").font(.system(size: 13, weight: .semibold))
                    Text(status).font(.system(size: 12)).foregroundStyle(.secondary).lineLimit(1)
                    Spacer(minLength: 8)
                    if let left = left(at: context.date) {
                        Text(left).font(.system(size: 12).monospacedDigit()).foregroundStyle(.secondary)
                    }
                }
                if !updating.starting && !updating.waiting.isEmpty {
                    VStack(alignment: .leading, spacing: 0) {
                        ForEach(Array(updating.waiting.prefix(3).enumerated()), id: \.element.id) { index, waiting in
                            if index > 0 { Hairline().padding(.horizontal, 10) }
                            VStack(alignment: .leading, spacing: 2) {
                                Text(waiting.task.isEmpty ? "A task" : waiting.task).font(.system(size: 12, weight: .medium)).lineLimit(1)
                                Text(waiting.command).font(.system(size: 11.5, design: .monospaced)).foregroundStyle(.secondary).lineLimit(
                                    1
                                )
                                .truncationMode(.tail)
                            }
                            .padding(.horizontal, 10).padding(.vertical, 7)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(Theme.row, in: RoundedRectangle(cornerRadius: 8))
                }
            }
            // Concentric: the commands' 8 pt corners inset 10 pt in the card's 18.
            .padding(10)
            .frame(width: 400, alignment: .leading)
            .card()
            .compositingGroup().floatingShadow()
        }
    }

    private var status: String {
        if updating.starting { return "Starting the new version" }
        if updating.waiting.isEmpty { return "Pausing tasks between steps" }
        return updating.waiting.count == 1 ? "Letting a command finish" : "Letting \(updating.waiting.count) commands finish"
    }

    /// The longest it may still wait, while it waits on commands.
    private func left(at now: Date) -> String? {
        guard !updating.starting, !updating.waiting.isEmpty else { return nil }
        let left = max(0, updating.most - Int(now.timeIntervalSince(updating.since)))
        return "\(left / 60):\(String(format: "%02d", left % 60))"
    }
}

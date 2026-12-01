import AppKit
import SwiftUI
import ZeroCore

// A task, laid out as Codex lays one out: its name and actions in the window's title bar (TitleBar), the conversation
// in a column centred in the page, and the side panel on the right (SidePanel.swift): its details, and its tabs.

/// The task pages, the last few kept mounted behind the one shown: a switch back to one shows it as it was, scroll,
/// draft and all, with nothing to build. Hidden pages take no clicks, keys or focus.
struct TaskPages: View {
    let workspace: Workspace
    let inbox: InboxController
    @Bindable var navigation: Navigation
    /// The page shown; nil while the window shows another (New task, All tasks, Settings): every page kept, hidden.
    let current: String?
    @State private var recent: [String] = []
    /// How many workspaces' last tasks are built so far: each workspace's, one at a time after the window opens, so a
    /// switch (⌥1–⌥9 too, with no hover to build it first) shows a page already built.
    @State private var warmed = 0
    /// Each in a hosting view of its own (PageHost), so kept pages cost a streamed update nothing: in one view graph,
    /// every update of the window went through all of them (twice the cost at 8 pages). Up to 16 while Zero's footprint
    /// is under `budget`: a page holds its conversation's whole view graph and drawing, a few MB for a short one, ~30 MB
    /// for a long one (16 long ones took Zero past 600 MB). Over it, the oldest goes at each switch, down to `floor`:
    /// the tasks at hand stay instant (~60 ms back to a kept page; ~150 to build one, ~500 when one goes as well). Zero
    /// gives little of a page's memory back, so after a heavy stretch it stays at `floor`.
    private static let kept = 16
    private static let floor = 4
    private static let budget: Double = 300 * 1_048_576

    var body: some View {
        let kept = recent + (current.map { recent.contains($0) ? [] : [$0] } ?? [])
        let lasts = workspace.workspaces.compactMap { navigation.lastTask(in: $0.id) }
            .filter { workspace.conversation($0) != nil && workspace.conversation($0)?.parent == nil }
        let pinned = lasts.prefix(warmed).filter { !kept.contains($0) }
        // The task the pointer rests on in the sidebar, built hidden before its click (TaskPeek.next), so the click only
        // shows it. A lead's only: a worker shows on its lead's page. Never in `recent` until clicked: unclicked, it goes.
        let ahead = TaskPeek.shared.next.flatMap { id in
            let built = kept.contains(id) || pinned.contains(id)
            return built || workspace.conversation(id) == nil || workspace.conversation(id)?.parent != nil ? nil : id
        }
        let shown = kept + pinned + (ahead.map { [$0] } ?? [])
        ZStack {
            ForEach(shown, id: \.self) { id in
                let active = id == current
                PageHost(id: id, active: active) {
                    TaskView(
                        workspace: workspace, inbox: inbox, lead: id, navigation: navigation, active: active,
                        shown: active && navigation.windowShown
                    )
                    .disabled(!active)
                    .accessibilityHidden(!active)
                }
                .zIndex(active ? 1 : 0)
            }
        }
        .task {
            // After the window's first frames, a page per beat: building them all at once would hitch it.
            for count in 1...max(1, workspace.workspaces.count) {
                try? await Task.sleep(for: .milliseconds(300))
                warmed = count
            }
        }
        .onChange(of: current, initial: true) {
            guard let current else { return }
            var list = recent.filter { $0 != current && workspace.conversation($0) != nil }
            list.append(current)
            // One page let go a switch: a long one's view graph takes ~150 ms to tear down, several at once a second.
            let room = Double(MemoryWatch.footprint()) > Self.budget ? max(Self.floor, list.count - 1) : Self.kept
            if list.count > room { list.removeFirst(list.count - room) }
            recent = list
        }
    }
}

/// A page in a view graph of its own, hidden (no clicks, keys or drawing) while another is shown.
private struct PageHost<Content: View>: NSViewRepresentable {
    /// Its task: the host is named for it, so Zero Dev's checks tell a page's host from any other.
    let id: String
    let active: Bool
    @ViewBuilder let content: () -> Content

    func makeNSView(context: Context) -> NSHostingView<AnyView> {
        let host = NSHostingView(rootView: AnyView(content().environment(\.self, context.environment)))
        // Sized by the page's frame, never the other way round.
        host.sizingOptions = []
        host.identifier = NSUserInterfaceItemIdentifier("page \(id)")
        host.isHidden = !active
        return host
    }

    /// The page shown, and one just hidden (told it's hidden): a page staying hidden isn't given the window's environment
    /// again on every update of the window (25k updates a minute across kept pages); it catches up as it's shown.
    func updateNSView(_ host: NSHostingView<AnyView>, context: Context) {
        let wasHidden = host.isHidden
        host.isHidden = !active
        if active || !wasHidden { host.rootView = AnyView(content().environment(\.self, context.environment)) }
    }

    /// The size it's offered, never measured: measuring asked Auto Layout for the whole page's fitting size, every view
    /// of every kept page, on each layout of the window (seconds on a long conversation).
    func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSHostingView<AnyView>, context: Context) -> CGSize? {
        CGSize(width: proposal.width ?? 0, height: proposal.height ?? 0)
    }
}

private struct TaskView: View {
    let workspace: Workspace
    let inbox: InboxController
    let lead: String
    @Bindable var navigation: Navigation

    /// The page shown, as against one kept behind it.
    var active = true
    /// And on screen: the window open and not covered.
    var shown = true
    /// The page's width, for the panel's.
    @State private var page: Double = 1100
    /// Other tasks by id, for a message from one: its name, and opening it (a worker on its lead's page). Made with the
    /// page, not in its body: a new one each body run went down through the whole conversation.
    private let taskLink: TaskLink

    init(workspace: Workspace, inbox: InboxController, lead: String, navigation: Navigation, active: Bool, shown: Bool) {
        self.workspace = workspace
        self.inbox = inbox
        self.lead = lead
        self.navigation = navigation
        self.active = active
        self.shown = shown
        taskLink = TaskLink(
            name: { [workspace] id in workspace.names[id] },
            open: { [workspace, navigation] id in
                let lead = workspace.conversation(id)?.parent
                navigation.place = .task(lead ?? id)
                navigation.worker = lead == nil ? nil : id
            })
    }

    /// Whether a task is this lead's or under it, however deep: up its parents, each read on its own (TaskEntry), so
    /// the page doesn't redraw with every task's change.
    private func inTeam(_ id: String) -> Bool {
        var id: String? = id, seen: Set<String> = []
        while let current = id, seen.insert(current).inserted {
            if current == lead { return true }
            id = workspace.entry(current).conversation?.parent
        }
        return false
    }

    /// A link from the issues' board: where Zero's links go (LinearLinks.open).
    private func openLink(_ url: String) {
        if let link = URL(string: url) { LinearLinks.open(link) }
    }

    /// Another task, from this one (a branch): a worker of the same lead shows under it.
    private func open(_ id: String) {
        if let parent = workspace.conversation(id)?.parent, workspace.conversation(parent)?.parent == nil {
            navigation.place = .task(parent)
            navigation.worker = id
        } else {
            navigation.place = .task(id)
        }
    }

    var body: some View {
        let entry = workspace.entry(lead)
        // The worker shown, when it is one of this lead's: another page's worker is not this page's business.
        let worker = navigation.worker.flatMap { id in entry.conversation != nil && inTeam(id) ? id : nil }
        let conversation = workspace.entry(worker ?? lead).conversation
        // The lead's row, or the worker's own when a worker is shown: its status, place and asks are its own.
        let leadRow = entry.row
        let row = worker.flatMap { leadRow?.member($0) } ?? leadRow
        // The conversation, and beside it the panel (its details and tabs) when it's open.
        let width = PanelWidth.width(page: page, wanted: Panels.shared.wanted)
        HStack(spacing: 0) {
            ZStack {
                if let conversation, let live = workspace.live(conversation.id) {
                    ConversationView(
                        workspace: workspace, inbox: inbox, active: active, shown: shown,
                        queued: workspace.queued(conversation.id, board: row?.queued ?? []), held: row?.held ?? false,
                        paused: workspace.isPaused(conversation.id) ? row?.pausedHeld ?? 0 : nil, next: row?.next,
                        live: live, open: open
                    ).equatable().id(conversation.id).environment(\.taskLink, taskLink)
                        .environment(\.boardRoom, live.conversation.issues?.isEmpty == false ? IssueStrip.room : 0)
                    // Its issues' board, over the page's top.
                    if live.conversation.issues?.isEmpty == false {
                        IssueStrip(
                            workspace: workspace, inbox: inbox, navigation: navigation, conversation: live.conversation, row: row,
                            open: openLink
                        ).id(conversation.id)
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            if navigation.pane, let conversation {
                PanelDivider(page: page)
                SidePanel(workspace: workspace, inbox: inbox, navigation: navigation, task: lead, row: row, conversation: conversation)
                    .frame(width: width)
            }
        }
        .onGeometryChange(for: Double.self, of: { $0.size.width }) { page = $0 }
        // The title bar's tabs sit over the shown page's panel.
        .onChange(of: active ? width : nil, initial: true) { if active, Panels.shared.shown != width { Panels.shared.shown = width } }
    }
}

/// The window's title bar beside the back and forward arrows, from where the page starts: on a task's page its name,
/// and what can be done with it (stop a turn, the rest in a menu), and the pane's toggle. The bar names only what has
/// no title in its page (a task): the Inbox, All tasks and the rest say theirs in the page or its sidebar.
struct TitleBar: View {
    let workspace: Workspace
    @Bindable var navigation: Navigation
    /// How far in from the bar's own edge the page starts, with the sidebar at its standard width.
    let inset: CGFloat
    @AppStorage(SidebarWidth.key) private var sidebarWidth = SidebarWidth.standard

    var body: some View {
        HStack(spacing: 6) {
            if navigation.ready, case .task(let lead) = navigation.place,
                let conversation = workspace.conversation(navigation.worker ?? lead)
            {
                // The line between the sidebar and the title, there only when a title is.
                Rectangle().fill(Theme.stroke).frame(width: 1, height: 16).padding(.trailing, 12)
                // The title first, then the drag stretch with what's left (as siblings, each took half the bar), never
                // less than 40 pt of it to move the window by.
                title(lead: lead, worker: navigation.worker).onTapGesture(count: 2, perform: Self.doubleClicked).layoutPriority(1)
                drag.frame(minWidth: 40)
                actions(conversation)
                if navigation.pane {
                    // From the panel's left edge to the toggle: the panel's width less the toggle, its gap and the
                    // bar's end.
                    PanelTabStrip(task: lead).frame(width: max(0, Panels.shared.shown - 40))
                }
                BarButton(
                    symbol: "sidebar-right", help: navigation.pane ? "Hide panel" : "Show panel", shortcut: "⌥⌘B", selected: navigation.pane
                ) {
                    navigation.pane.toggle()
                }
            } else {
                drag
            }
        }
        .padding(.leading, max(0, inset + CGFloat(sidebarWidth - SidebarWidth.standard))).padding(.trailing, 4)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    /// The task's name; on a worker's page, its lead's name (quieter, truncating first), a chevron, then the worker's.
    @ViewBuilder private func title(lead: String, worker: String?) -> some View {
        let own = Text(name(of: worker ?? lead)).font(.system(size: 13, weight: .medium)).lineLimit(1).frame(minWidth: 0)
        if let worker, worker != lead {
            HStack(spacing: 6) {
                Text(name(of: lead)).font(.system(size: 13)).foregroundStyle(.secondary).lineLimit(1).frame(minWidth: 0)
                    .layoutPriority(0)
                NucleoIcon("chevron-right", size: 10).foregroundStyle(.tertiary)
                own.layoutPriority(1)
            }
        } else {
            own
        }
    }

    private func name(of session: String) -> String {
        workspace.board.first { $0.session == session }?.task ?? workspace.conversation(session).map(Workspace.label(of:)) ?? ""
    }

    /// The bar's empty stretch still moves the window and zooms it on a double-click, as a title bar does.
    private var drag: some View {
        Color.clear.contentShape(Rectangle()).gesture(WindowDragGesture()).allowsWindowActivationEvents(true)
            .simultaneousGesture(TapGesture(count: 2).onEnded(Self.doubleClicked))
    }

    /// What System Settings › Desktop & Dock says a title bar's double-click does: zoom, minimise, or nothing.
    static func doubleClicked() {
        guard let window = NSApp.keyWindow else { return }
        switch UserDefaults.standard.string(forKey: "AppleActionOnDoubleClick") {
        case "Minimize": window.miniaturize(nil)
        case "None": break
        default: window.zoom(nil)
        }
    }

    @ViewBuilder private func actions(_ conversation: Conversation) -> some View {
        // A menu-wide anchor: the menu hangs under the button, its right edge on the button's.
        let toggle = {
            let width = SelectorView.width(.menu)
            let anchor = CGRect(x: moreAnchor.maxX - width, y: moreAnchor.minY, width: width, height: moreAnchor.height)
            WorkspaceSelector.shared.toggle("more", kind: .menu, anchor: anchor) { ZeroContextMenu.sections(more(conversation)) }
        }
        BarButton(symbol: "dots", help: "More", selected: WorkspaceSelector.shared.open == "more", action: unlessClicked(toggle))
            .opensOnPress(toggle)
            .onGeometryChange(for: CGRect.self) {
                $0.frame(in: .global)
            } action: {
                moreAnchor = $0
            }
    }

    @State private var moreAnchor = CGRect.zero

    /// The ⋯ menu: the task's menu, as its sidebar row has it.
    private func more(_ conversation: Conversation) -> [[MenuItem]] {
        TaskMenu.items(conversation.id, in: workspace, navigation: navigation)
    }
}

/// A small icon button in a bar: grey, a soft square under the pointer, a firmer one while it's on.
private struct BarButton: View {
    let symbol: String
    /// An app's own icon in place of the symbol (the terminal app's).
    var image: Image? = nil
    let help: String
    var shortcut: String? = nil
    var selected = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Group {
                if let image { image.resizable().frame(width: 18, height: 18) } else { NucleoIcon(symbol, size: 15) }
            }
            .foregroundStyle(selected ? .primary : .secondary).frame(width: 28, height: 28)
        }
        .buttonStyle(Hovering(selected: selected, radius: 7, fill: Theme.chip))
        // In light the chip is the bar's own grey: a hairline shows it's on, as the rail's no-colour tile has.
        .overlay {
            if selected && scheme == .light { RoundedRectangle(cornerRadius: 7).strokeBorder(Theme.stroke).allowsHitTesting(false) }
        }
        .tip(help, shortcut: shortcut)
    }

    @Environment(\.colorScheme) private var scheme
}

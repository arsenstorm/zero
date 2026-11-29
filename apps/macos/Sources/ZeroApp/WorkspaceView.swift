import AppKit
import Carbon.HIToolbox
import SwiftUI
import ZeroCore

/// The workspace window, laid out as ChatGPT's: an outer rail (the inbox, the workspaces, settings) on the window's grey,
/// and a panel holding an inner sidebar and the page. A workspace's sidebar is its tasks (a lead session with its
/// workers); its page a new task, every task at once, or one. Everything comes from `Workspace`; nothing here knows a provider's protocol.
struct WorkspaceView: View {
    @Bindable var workspace: Workspace
    @Bindable var navigation: Navigation
    /// The inbox's asks and how they're answered: the panel's, shown here too.
    let inbox: InboxController
    let settings: () -> SettingsView
    /// New workspace's form, here so the rail shows the mark being made.
    @State private var newWorkspace = NewWorkspacePage.fresh

    var body: some View {
        ZStack {
            window.opacity(navigation.ready ? 1 : 0)
            if !navigation.ready { LoadingMark().frame(width: 64, height: 64).transition(.opacity) }
            DialogHost()
        }
        .frame(minWidth: least, minHeight: 600)
        // With the side panel open the window keeps room for both it and the conversation: wider if it must be.
        .onChange(of: [least, navigation.ready ? 1 : 0], initial: true) { fit(least) }
        // Loops named in messages read as pills, and pad links as their pads' titles: the names, for the renderer. Both
        // listed with the window, so their pages never show "none yet" before zerod answers.
        .task {
            await workspace.loadLoops(); await workspace.loadPads()
        }
        .task { await workspace.loadLater() }
        .onChange(of: workspace.loops.map(\.name), initial: true) { _, names in LoopNames.known = names }
        .onChange(of: workspace.pads, initial: true) { _, pads in
            PadNames.known = Dictionary(pads.map { ($0.id, $0.title) }, uniquingKeysWith: { first, _ in first })
        }
        // Each workspace opens on the task last open in it: kept as tasks are opened, and gone back to on a switch.
        .onChange(of: [navigation.place.key, navigation.worker ?? ""]) {
            guard case .task(let id) = navigation.place, let lead = workspace.conversation(id) else { return }
            let owner = home(of: lead)
            navigation.remember(id, worker: navigation.worker, in: owner)
            // A task of another workspace opened (a notification, the inbox, a link): the window goes to its workspace.
            // Remembered first, so arriving there keeps this task open.
            if owner != workspace.current { workspace.current = owner }
        }
        // The open task moved to another workspace (its ⋯ › Workspace, or the board catching up with a task opened
        // before it was placed): the window follows it there, as above.
        .onChange(of: openHome) { _, owner in
            guard let owner, owner != workspace.current, case .task(let id) = navigation.place else { return }
            navigation.remember(id, worker: navigation.worker, in: owner)
            workspace.current = owner
        }
        .onChange(of: workspace.current) { _, now in
            navigation.arrive(in: now) { id in workspace.conversation(id).map { home(of: $0) == now } ?? false }
        }
        // The rail and the strip above the panel: translucent grey over what's behind the window, blurred, as Codex's.
        .background {
            ZStack {
                BehindWindow(); Theme.railTint
            }
        }
        .ignoresSafeArea()
        // Behind the mark, everything the first screen needs: zerod and the inbox connected, the integrations,
        // the sidebar's tasks, loop names for the pills, and the page the window opens on with its words already
        // styled, so nothing loads or reflows once the window shows.
        .task {
            // zerod first, for as long as it takes to come back (an update restarts it, finishing running commands
            // first: seconds, not the 5 the window used to wait before showing empty, on a new task's page).
            let started = ContinuousClock.now
            while !workspace.connected, ContinuousClock.now < started + .seconds(30) {
                try? await Task.sleep(for: .milliseconds(30))
            }
            // Then the rest, from when it answered.
            let deadline = ContinuousClock.now + .seconds(4.5)
            func until(_ done: @autoclosure () -> Bool) async {
                while !done(), ContinuousClock.now < deadline { try? await Task.sleep(for: .milliseconds(30)) }
            }
            await workspace.loadIntegrations()
            await workspace.refreshBoard()
            await workspace.loadLoops()
            await workspace.loadPads()
            await until(inbox.store.connected)
            if case .task(let lead) = navigation.place {
                let id = navigation.worker ?? lead
                await until(workspace.conversation(id) != nil)
                await workspace.outline(id)
                if let live = workspace.live(id) { await MarkdownText.warm(live.conversation) }
            }
            show()
            // Then the other leads, behind the window: the first few's rails, and every one's styled words (off the
            // main thread), so a first visit doesn't style them in its build, nor show a long answer plain and then
            // restyle it taller once the page is up.
            for (index, row) in workspace.board.enumerated() {
                if index < 5 { await workspace.outline(row.session) }
                if let live = workspace.live(row.session) { await MarkdownText.warm(live.conversation) }
            }
        }
        // Never held on the mark for good: a zerod that doesn't come back shows the window as it is, saying so.
        .task {
            try? await Task.sleep(for: .seconds(35))
            show()
        }
    }

    @AppStorage(SidebarWidth.key) private var sidebarWidth = SidebarWidth.standard

    /// The narrowest the window may be: wider with the side panel open on a task.
    private var least: CGFloat {
        guard navigation.pane, case .task = navigation.place else { return 980 }
        return PanelWidth.windowLeast(sidebar: sidebarWidth)
    }

    private func fit(_ least: CGFloat) {
        guard let window = NSApp.windows.first(where: { $0.toolbar?.identifier == "Workspace" }) else { return }
        window.contentMinSize.width = least
        guard window.contentLayoutRect.width < least, !window.styleMask.contains(.fullScreen) else { return }
        var frame = window.frame
        frame.size.width += least - window.contentLayoutRect.width
        // Grown to the right, or to the left where the screen ends.
        if let screen = window.screen?.visibleFrame, frame.maxX > screen.maxX {
            frame.origin.x = max(screen.minX, screen.maxX - frame.width)
        }
        window.setFrame(frame, display: true)
    }

    /// A task's lead, however deep: what decides a worker's workspace, as zerod has it.
    private func root(_ conversation: Conversation) -> Conversation {
        var top = conversation
        while let parent = top.parent, let up = workspace.conversation(parent) { top = up }
        return top
    }

    /// The workspace the open task's page belongs in; none off a task's page.
    private var openHome: String? {
        guard case .task(let id) = navigation.place, let lead = workspace.conversation(id) else { return nil }
        return home(of: lead)
    }

    /// The workspace a task's page belongs in: as the board places its lead (zerod's word, which the sidebar lists it
    /// by), else as the conversation says. The conversation's field alone may be unset or stale, and fell back to Zero.
    private func home(of conversation: Conversation) -> String {
        let top = root(conversation)
        if let row = workspace.board.first(where: { $0.session == top.id }),
            workspace.workspaces.contains(where: { $0.id == row.workspace })
        {
            return row.workspace
        }
        return workspace.workspace(of: top)
    }

    /// Until zerod has given the rail its integrations and the sidebar its tasks, the window shows Zero's mark alone,
    /// with no arrows or title bar.
    private func show() {
        guard !navigation.ready else { return }
        withAnimation(.easeOut(duration: 0.2)) { navigation.ready = true }
        NSApp.windows.forEach { $0.toolbar?.validateVisibleItems() }
    }

    private var window: some View {
        HStack(spacing: 0) {
            Rail(navigation: navigation, inbox: inbox, workspace: workspace, draft: newWorkspace) { id in
                // A worker opens under its lead, as its row does.
                if let lead = workspace.conversation(id)?.parent {
                    navigation.place = .task(lead); navigation.worker = id
                } else {
                    navigation.place = .task(id)
                }
            }
            .zIndex(1) // its cards go over the panel
            ZStack {
                // The tasks (sidebar, kept pages) stay under the other places, hidden: back from one, or a workspace
                // switch from one, shows them as they were rather than building them again.
                tasks
                    .opacity(onTasks ? 1 : 0).allowsHitTesting(onTasks).disabled(!onTasks).accessibilityHidden(!onTasks)
                switch navigation.place {
                case .settings: settings()
                case .pads, .pad: ScratchpadsPage(workspace: workspace, navigation: navigation)
                case .loops, .loop: LoopsPage(workspace: workspace, navigation: navigation, store: inbox.store)
                case .later, .laterItem: LaterPage(workspace: workspace, navigation: navigation)
                case .newWorkspace:
                    NewWorkspacePage(
                        workspace: workspace, draft: $newWorkspace,
                        // Made, it's the workspace shown (zerod's save makes it current): its New task page.
                        created: { _ in navigation.place = .home },
                        cancel: { if navigation.canGoBack { navigation.goBack() } else { navigation.place = navigation.homePlace } },
                        openServers: { navigation.openSettings(SettingsView.Page.mcp.rawValue) }
                    )
                    .frame(maxWidth: .infinity, maxHeight: .infinity).background(Theme.card)
                case .inbox:
                    HStack(spacing: 0) {
                        InboxSidebar(controller: inbox)
                        Rectangle().fill(Theme.stroke).frame(width: 1)
                        AsksPage(controller: inbox).frame(maxWidth: .infinity, maxHeight: .infinity).background(Theme.card)
                    }
                default: EmptyView()
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(Theme.stroke))
            .padding(.top, 38).padding([.trailing, .bottom], 4) // under the window's buttons, as ChatGPT's
        }
        // Archiving asks first, in Zero's dialog over the window (as Linear asks before deleting), wherever it was asked.
        .zeroDialog(item: Binding(get: { workspace.archiving.map(Archiving.init) }, set: { workspace.archiving = $0?.id })) { asked in
            ArchiveDialog(workspace: workspace, id: asked.id) {
                if navigation.place == .task(asked.id) { navigation.place = .home }
            }
        }
        // A task's menu asked to rename it or pair it, wherever that menu opened.
        .zeroDialog(item: Bindable(TaskMenu.Asked.shared).renaming) { task in
            NameSheet(title: "Rename", name: task.name, action: "Rename") { name in
                Task { await workspace.rename(task.id, to: name, ticket: task.ticket) }
            }
        }
        .zeroDialog(item: Bindable(TaskMenu.Asked.shared).restarting) { task in
            RestartDialog { Task { await workspace.restartAgent(task.id) } }
        }
        .zeroDialog(item: Bindable(TaskMenu.Asked.shared).moving) { moving in
            MoveDialog(moving: moving) { Task { await workspace.move(moving.id, to: moving.folder) } }
        }
        .zeroDialog(item: Bindable(TaskMenu.Asked.shared).pairing) { task in
            PairSheet(task: task, others: workspace.board.filter { $0.session != task.id }) { other in
                Task { await workspace.introduce(task.id, to: other) }
            }
        }
        // What went wrong, or Zero updating: a toast in the window's corner, clear of the composer and of a turn's
        // heading (at the top, the update covered it), on a menu's card (Linear's); an error gone on a click or after
        // a while. Eased in and out, never popping in a frame.
        .overlay(alignment: .bottomTrailing) {
            ZStack(alignment: .bottomTrailing) {
                if let updating = workspace.updating {
                    UpdatingBar(updating: updating).transition(Motion.transition(.opacity.combined(with: .offset(y: 8))))
                } else if let error = workspace.lastError {
                    ErrorToast(text: error) { workspace.lastError = nil }
                        .transition(Motion.transition(.opacity.combined(with: .offset(y: 8))))
                } else if let copied = CopiedToast.shown {
                    CopiedToast(id: copied).transition(Motion.transition(.opacity.combined(with: .offset(y: 8))))
                }
            }
            .animation(.easeOut(duration: 0.15), value: workspace.lastError)
            .animation(.easeOut(duration: 0.15), value: CopiedToast.shown == nil)
            .animation(.easeOut(duration: 0.2), value: workspace.updating == nil)
            .padding(16)
        }
    }

    /// The window on the tasks: a task, New task, All tasks or an agent's page, rather than a place of its own.
    private var onTasks: Bool {
        switch navigation.place {
        case .settings, .pads, .pad, .loops, .loop, .later, .laterItem, .inbox, .newWorkspace: false
        default: true
        }
    }

    private var tasks: some View {
        HStack(spacing: 0) {
            TasksSidebar(workspace: workspace, navigation: navigation)
            Rectangle().fill(Theme.stroke).frame(width: 1)
            page.frame(maxWidth: .infinity, maxHeight: .infinity).background(Theme.card)
        }
        .coordinateSpace(.named("tasks"))
        // A task's details, beside the sidebar where the pointer rests on its row: over the page, since the
        // sidebar clips what it scrolls.
        .overlay(alignment: .topLeading) {
            TaskPeekCard(
                workspace: workspace,
                open: {
                    navigation.place = .task($0); navigation.worker = $1
                })
        }
    }

    /// The task pages always there, whatever the page shows: in the switch with New task and All tasks, a visit to
    /// either threw every kept page away, and each workspace switch after it built its task's page again.
    @ViewBuilder private var page: some View {
        let task: String? =
            if case .task(let id) = navigation.place, workspace.conversation(id) != nil { id } else { nil }
        ZStack {
            TaskPages(workspace: workspace, inbox: inbox, navigation: navigation, current: task)
                // A task opened that the app's copy lacks: fetched again, rather than New task in its place.
                .task(id: navigation.place) { if case .task(let id) = navigation.place, task == nil { workspace.refetch(missing: id) } }
                .background { if let task { TaskCopyKeys(id: navigation.worker ?? task, workspace: workspace) } }
            switch navigation.place {
            case .board: BoardView(workspace: workspace, navigation: navigation)
            case .agent(let name): AgentPage(controller: inbox, name: name).id(name)
            case _ where task != nil || !onTasks: EmptyView()
            default: NewTaskView(workspace: workspace, started: { navigation.place = .task($0) })
            }
        }
    }
}

/// The task being asked about, as the dialog's item.
private struct Archiving: Identifiable { let id: String }

/// Archiving puts a task away with every worker under it: the task named, what goes with it, and where it comes back
/// from. Return archives, Escape cancels.
/// Restart agent mid-turn: asked first, as the turn stops with it.
private struct RestartDialog: View {
    let restart: () -> Void
    @Environment(\.closeDialog) private var close

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            DialogTitle(text: "Restart agent?", detail: "Its current turn stops.")
            HStack(spacing: 8) {
                Spacer()
                DialogButton(title: "Cancel") { close() }
                DialogButton(title: "Restart", kind: .primary) {
                    close()
                    restart()
                }
            }
        }
        .frame(width: 340, alignment: .leading)
    }
}

/// Move to project, with files to take: they go into the project, none over one already there.
private struct MoveDialog: View {
    let moving: TaskMenu.Moving
    let move: () -> Void
    @Environment(\.closeDialog) private var close

    var body: some View {
        let name = Projects.name(of: moving.folder)
        VStack(alignment: .leading, spacing: 14) {
            // The folder named once, in the title, cut at 2 lines (round 18's rule): never a dialog grown by a long name.
            DialogTitle(
                text: "Move to “\(name)”?",
                detail:
                    "Its \(moving.files == 1 ? "file goes" : moving.files == 0 ? "files go" : "\(moving.files) files go") with it. If a file there has the same name, nothing moves.",
                lines: 2
            )
            HStack(spacing: 8) {
                Spacer()
                DialogButton(title: "Cancel") { close() }
                DialogButton(title: "Move", kind: .primary) {
                    close()
                    move()
                }
            }
        }
        .frame(width: 340, alignment: .leading)
    }
}

private struct ArchiveDialog: View {
    let workspace: Workspace
    let id: String
    let leaving: () -> Void
    @Environment(\.closeDialog) private var close
    /// What it and its workers left running is stopped as it's archived, unless unticked.
    @State private var stopLeft = true

    var body: some View {
        let workers = workspace.team(of: id).count
        let left = ([id] + workspace.team(of: id).map(\.id)).compactMap { session in workspace.left[session].map { (session, $0) } }
        let name = workspace.conversation(id).map { "\u{201C}\(Workspace.label(of: $0))\u{201D}" } ?? "this task"
        VStack(alignment: .leading, spacing: 14) {
            // The name cut at 2 lines (round 18's rule); what goes with it in the detail, so the cut never takes it.
            DialogTitle(
                text: "Archive \(name)?",
                detail: workers == 0
                    ? "Bring it back from Archived tasks."
                    : "\(workers == 1 ? "Its worker goes" : "Its \(workers) workers go") with it. Bring them back from Archived tasks.",
                lines: 2
            )
            if !left.isEmpty {
                leftRunning(left)
            }
            HStack(spacing: 8) {
                Spacer()
                DialogButton(title: "Cancel") { close() }
                DialogButton(title: "Archive", kind: .primary) {
                    close()
                    leaving()
                    let stopping = stopLeft ? left.map(\.0) : []
                    Task {
                        for session in stopping { await workspace.stopLeft(session) }
                        await workspace.archive(id)
                    }
                }
            }
        }
        .frame(width: 340, alignment: .leading)
    }

    /// What it left running (zerod's left.rs), and whether to stop it too.
    private func leftRunning(_ left: [(String, LeftRunning)]) -> some View {
        let things = left.flatMap(\.1.things)
        return VStack(alignment: .leading, spacing: 6) {
            Toggle("Stop what \(left.count > 1 ? "they" : "it") left running too", isOn: $stopLeft).toggleStyle(.dialogCheckbox)
            VStack(alignment: .leading, spacing: 4) {
                ForEach(things) { thing in
                    HStack(spacing: 7) {
                        NucleoIcon(LeftRunningLook.icon(thing.kind), size: 13).frame(width: 14, height: 14)
                        Text(thing.name).lineLimit(1).truncationMode(.middle)
                        Spacer(minLength: 4)
                        if thing.memory > 0 { Text(TaskDetails.bytes(thing.memory)).monospacedDigit() }
                    }
                }
            }
            .font(.system(size: 12)).foregroundStyle(.secondary)
            .padding(.leading, 24)
        }
        .padding(.top, 8)
    }
}

/// Where the page starts across the window with the sidebar at its standard width: the rail, the sidebar, its edge.
/// The title bar adds however far the sidebar has been dragged from that.
let pageStart: CGFloat = 48 + CGFloat(SidebarWidth.standard) + 1

/// The outer rail: the inbox (every workspace's) at the top, then the workspaces, each its glyph (or its coloured mark),
/// the one shown marked by a bar at the rail's edge, ⌥1 to ⌥9 switching between them; a + under them for a new one.
/// What tasks use, the accounts' usage and settings at the foot.
struct Rail: View {
    @Bindable var navigation: Navigation
    let inbox: InboxController
    let workspace: Workspace
    /// The workspace being made on New workspace: its mark where the + is, while the page is open.
    let draft: ZerodLink.Workspace
    /// Opens a task by its session (the Tasks card's).
    let open: (String) -> Void
    @State private var editing: ZerodLink.Workspace?
    /// The workspace being dragged and how far: the others make way, and it lands where it's let go.
    @State private var drag: (id: String, y: CGFloat)?
    /// A drag just ended: the release that ends it isn't a click on the mark.
    @State private var dragged = false
    /// From one workspace's mark to the next.
    private static let step: CGFloat = 32 + 6
    @State private var monitor: Any?
    /// Where the workspaces are scrolled: the bar's binding, and how the open one's tile is brought into view.
    @State private var position = ScrollPosition()
    /// The tiles' places and the scroll, for that reveal (`ColumnRows`, the sidebar's and the pads').
    @State private var places = ColumnRows()

    private var place: Navigation.Place { navigation.place }

    /// The rail's item for where the window is: the inbox, Settings, a workspace being made (the +), or else the
    /// workspace shown (its tasks, its notes and loops). The bar marks it.
    private var marked: String {
        switch place {
        case .inbox: "inbox"
        case .settings: "settings"
        case .newWorkspace: "new"
        default: "workspace:" + workspace.current
        }
    }

    /// The bar's move: ease-out cubic, quick; a jump under Reduce Motion.
    private static let slide = Animation.timingCurve(0.215, 0.61, 0.355, 1, duration: 0.2)

    var body: some View {
        VStack(spacing: 6) {
            // What agents are waiting on you for, in every workspace. Always to what's waiting on you, whichever of the
            // inbox's lists was open last.
            item("inbox", selected: marked == "inbox", help: "Inbox") {
                UserDefaults.standard.set(InboxFilter.waiting, forKey: InboxFilter.key)
                navigation.place = .inbox
            }
            .overlay(alignment: .topTrailing) { RailDot().opacity(AsksPage.waiting(inbox).isEmpty ? 0 : 1) }
            Rectangle().fill(Theme.stroke).frame(width: 18, height: 1).padding(.vertical, 2)
            // The workspaces scroll in the rail's own column: laid out in the rail itself, enough of them made the
            // rail taller than the window, and the window's content was pushed up under its title bar. The + stays
            // under them, always in view; a fade at an end with more beyond it, as the sidebar's list has.
            ScrollView(.vertical) {
                VStack(spacing: 6) {
                    ForEach(Array(workspace.workspaces.enumerated()), id: \.element.id) { index, space in
                        spaceItem(space, index: index).id(space.id).columnRow(space.id, in: places)
                    }
                }
                .frame(maxWidth: .infinity).padding(.vertical, 4)
            }
            .scrollBounceBehavior(.basedOnSize)
            // 3 pt out: clear of the tiles, in the room left before the sidebar card.
            .thinScrollbar(outset: 3, position: $position)
            .onScrollGeometryChange(for: ScrollGeometry.self, of: { $0 }) { [places] _, now in places.scroll = now }
            // The open workspace's tile in view, clear of the fades: its bar is the one place that says which is open.
            // The shared two-pass reveal (once laid out, again 0.3 s later): one scroll ran before the rail was laid out
            // again, and didn't take.
            .onChange(of: [workspace.current] + workspace.workspaces.map(\.id), initial: true) {
                places.reveal(workspace.current, position: $position, top: ScrollFades.edge, bottom: ScrollFades.edge)
            }
            .scrollFades()
            // No taller than its marks (a scroll view takes all the height offered): the + right under the last.
            .frame(maxHeight: CGFloat(workspace.workspaces.count) * Self.step + 2)
            .transformAnchorPreference(key: RailMarks.self, value: .bounds) { $0["scroll"] = $1 }
            .padding(.vertical, -4)
            // Its height first, up to its cap; the Spacer below takes the rest (shared equally, it scrolled in half).
            .layoutPriority(1)
            add
            Spacer(minLength: 0)
            RailTasks(workspace: workspace, open: open)
            RailUsage(workspace: workspace) { navigation.openSettings(SettingsView.Page.signins.rawValue) }
            // Zero's own trouble (HealthMonitor), said quietly: a dot on Settings, which then opens on General.
            let trouble = HealthMonitor.shared.trouble
            let help = trouble ? "Settings · General › Health has something to look at" : "Settings"
            item("gear", selected: marked == "settings", help: help, shortcut: "⌘,") {
                if trouble { navigation.openSettings(SettingsView.Page.general.rawValue) } else { navigation.place = .settings }
            }
            .overlay(alignment: .topTrailing) {
                RailDot(color: Theme.trouble.mark).opacity(trouble ? 1 : 0)
            }
            .keyboardShortcut(",", modifiers: .command)
        }
        .padding(.top, 50).padding(.bottom, 12)
        .frame(width: 48)
        .contentShape(Rectangle())
        // One bar for the whole rail, at its edge beside the item marked: it slides from item to item, never fading.
        .overlayPreferenceValue(RailMarks.self) { marks in
            GeometryReader { rail in
                // A workspace scrolled out of the rail's column has no bar beside the inbox or Settings.
                let scrolled = marked.hasPrefix("workspace:")
                if let mark = marks[marked],
                    !scrolled || marks["scroll"].map({ rail[$0].minY...rail[$0].maxY ~= rail[mark].midY }) ?? true
                {
                    // In the marked workspace's colour, if it has one, changing as it slides: never black beside red.
                    let space = marked == "new" ? draft : workspace.workspaces.first { "workspace:" + $0.id == marked }
                    Capsule().fill(space.flatMap { WorkspaceColors.color($0.color) } ?? Color.primary)
                        .frame(width: 3, height: 20).position(x: 1.5, y: rail[mark].midY)
                        .animation(Motion.animation(Self.slide), value: marked)
                }
            }
            .allowsHitTesting(false)
        }
        .onAppear(perform: watchOption)
        .onDisappear {
            if let monitor { NSEvent.removeMonitor(monitor) }; monitor = nil
        }
        .zeroDialog(item: $editing) { space in
            WorkspaceForm(
                workspace: space, model: workspace, save: { edited in Task { await workspace.saveWorkspace(edited) } },
                openServers: { navigation.openSettings(SettingsView.Page.mcp.rawValue) })
        }
    }

    /// A workspace: a click shows it (its tasks, from the inbox or Settings), and on the one shown, back to its tasks.
    private func spaceItem(_ space: ZerodLink.Workspace, index: Int) -> some View {
        let shown = marked == "workspace:" + space.id
        // A task in it needs the user: the bar's folded group lights by the same rule.
        let needs = workspace.board.contains { $0.workspace == space.id && $0.needsYouDot }
        let moving = drag?.id == space.id
        return Button {
            if !dragged { show(space.id) }
        } label: {
            WorkspaceMark(workspace: space, selected: shown, size: 17).frame(width: 32, height: 32)
        }
        .buttonStyle(Hovering(fill: .clear, hover: space.color.isEmpty ? Theme.railHover : .clear))
        .anchorPreference(key: RailMarks.self, value: .bounds) { ["workspace:" + space.id: $0] }
        .overlay(alignment: .topTrailing) { RailDot().opacity(needs ? 1 : 0) }
        // Its last task's page built while the pointer rests, as a sidebar row's is: the click only shows it.
        .onHover { inside in
            TaskPeek.shared.build(inside && space.id != workspace.current ? navigation.lastTask(in: space.id) : nil)
        }
        .tip(space.name, shortcut: index < 9 ? "⌥\(index + 1)" : nil, side: .right)
        .zeroContextMenu("workspace-\(space.id)") {
            [
                [MenuItem("Edit \(space.name)", "pen") { editing = space }],
                [
                    MenuItem("New workspace", "plus") { navigation.place = .newWorkspace },
                    MenuItem("Workspace settings", "sliders") { navigation.openSettings(SettingsView.Page.workspaces.rawValue) },
                ],
            ]
        }
        // Dragged up or down, the others make way (eased); the bar, placed from the mark, goes with it.
        .offset(y: moving ? drag?.y ?? 0 : shift(of: space.id))
        .animation(moving ? nil : Motion.animation(.easeOut(duration: 0.2)), value: dropIndex())
        .zIndex(moving ? 1 : 0)
        .simultaneousGesture(
            DragGesture(minimumDistance: 4)
                .onChanged { change in drag = (space.id, change.translation.height) }
                .onEnded { _ in land() })
    }

    /// Where the dragged workspace would land now: past each mark whose middle it has crossed.
    private func dropIndex() -> Int? {
        let ids = workspace.workspaces.map(\.id)
        guard let drag, let from = ids.firstIndex(of: drag.id) else { return nil }
        return min(max(from + Int((drag.y / Self.step).rounded()), 0), ids.count - 1)
    }

    /// While one is dragged, those between where it came from and where it would land move a place towards its start.
    private func shift(of id: String) -> CGFloat {
        let ids = workspace.workspaces.map(\.id)
        guard let drag, let from = ids.firstIndex(of: drag.id), let to = dropIndex(), let i = ids.firstIndex(of: id) else { return 0 }
        if from < to, i > from, i <= to { return -Self.step }
        if to < from, i >= to, i < from { return Self.step }
        return 0
    }

    /// Let go: the order as it now shows, kept by zerod; the mark settles into its place.
    private func land() {
        guard let drag else { return }
        var ids = workspace.workspaces.map(\.id)
        let to = dropIndex()
        dragged = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { dragged = false }
        withAnimation(Motion.animation(.easeOut(duration: 0.2))) {
            if let from = ids.firstIndex(of: drag.id), let to, to != from {
                ids.remove(at: from)
                ids.insert(drag.id, at: to)
                workspace.reorderWorkspaces(ids)
            }
            self.drag = nil
        }
    }

    /// Under the workspaces: a + to make one, on its own page (the bar beside it while that's open).
    /// The +; while New workspace is open, the mark being made in its place, where the workspace will be.
    private var add: some View {
        let open = place == .newWorkspace
        return Button {
            navigation.place = .newWorkspace
        } label: {
            if open {
                WorkspaceMark(workspace: draft, selected: true, size: 17).frame(width: 32, height: 32)
            } else {
                AddMark(open: open)
            }
        }
        .buttonStyle(Hovering(fill: .clear, hover: Theme.railHover))
        .anchorPreference(key: RailMarks.self, value: .bounds) { ["new": $0] }
        .tip("New workspace", side: .right)
    }

    /// The workspace shown: another, its tasks (the inbox and Settings left for them; a note open stays on its page's
    /// list, since the note is the other workspace's); the one shown, back to its tasks from its notes and loops.
    private func show(_ id: String) {
        if id == workspace.current {
            if !isTasks(place) { navigation.place = navigation.homePlace }
            return
        }
        switch place {
        case .inbox, .settings, .agent, .newWorkspace: navigation.place = .home
        case .pad: navigation.place = .pads
        case .loop: navigation.place = .loops
        case .laterItem: navigation.place = .later
        default: break
        }
        workspace.current = id
    }

    private func isTasks(_ place: Navigation.Place) -> Bool {
        switch place {
        case .home, .board, .task: true
        default: false
        }
    }

    /// The digit keys' places, 1 to 9: ⌥ with one shows that workspace, whatever the layout puts on the key.
    static let digits = [kVK_ANSI_1, kVK_ANSI_2, kVK_ANSI_3, kVK_ANSI_4, kVK_ANSI_5, kVK_ANSI_6, kVK_ANSI_7, kVK_ANSI_8, kVK_ANSI_9]

    /// ⌥1 to ⌥9 in the window show the workspaces, and only that, even while typing (the composer's type-anywhere
    /// leaves them alone); ⇧⌥ and the digit types what ⌥ and it would.
    private func watchOption() {
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask).subtracting(.capsLock)
            guard flags == .option || flags == [.option, .shift], let index = Self.digits.firstIndex(of: Int(event.keyCode)),
                event.window != nil, event.window === (NSApp.delegate as? AppDelegate)?.workspaceWindow
            else { return event }
            // ⇧⌥ and a digit: what ⌥ and the digit types on this layout (German's [ ] | { }, a British #), into the text.
            if flags.contains(.shift) {
                guard let text = event.window?.firstResponder as? NSTextView,
                    let typed = event.characters(byApplyingModifiers: .option), !typed.isEmpty
                else { return event }
                text.insertText(typed, replacementRange: NSRange(location: NSNotFound, length: 0))
                return nil
            }
            if index < workspace.workspaces.count { show(workspace.workspaces[index].id) }
            return nil
        }
    }

    private func item(_ symbol: String, selected: Bool, help: String, shortcut: String? = nil, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            NucleoIcon(symbol, fill: selected ? "glyph" : "outline", size: 17)
                .foregroundStyle(selected ? .primary : .secondary)
                .frame(width: 32, height: 32)
        }
        // Marked by the rail's bar, as the workspaces are: no fill of its own, the pointer's only.
        .buttonStyle(Hovering(hover: Theme.railHover))
        .anchorPreference(key: RailMarks.self, value: .bounds) { [symbol == "gear" ? "settings" : symbol: $0] }
        .tip(help, shortcut: shortcut, side: .right)
    }
}

/// Where each rail item that can be the place is, by its key ("inbox", "settings", "workspace:<id>"): for the bar.
private struct RailMarks: PreferenceKey {
    static let defaultValue: [String: Anchor<CGRect>] = [:]
    static func reduce(value: inout [String: Anchor<CGRect>], nextValue: () -> [String: Anchor<CGRect>]) {
        value.merge(nextValue()) { $1 }
    }
}

/// The rail's +: the glyph alone, in the secondary tone, the primary under the pointer or while its page is open.
private struct AddMark: View {
    let open: Bool
    @State private var hovering = false
    var body: some View {
        NucleoIcon("plus", size: 15).foregroundStyle(open || hovering ? .primary : .secondary)
            .frame(width: 32, height: 32).contentShape(Rectangle())
            .onHover { hovering = $0 }
    }
}

/// An error, said quietly: its icon and words on a menu's card, and a close button. It goes by itself after six
/// seconds (a new error starts the count again).
private struct ErrorToast: View {
    let text: String
    let close: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            NucleoIcon("triangle-warning", fill: "glyph", size: 14).foregroundStyle(.orange)
            Text(text).font(.system(size: 13)).foregroundStyle(Theme.menuText).fixedSize(horizontal: false, vertical: true)
            Button(action: close) {
                NucleoIcon("xmark", size: 11).foregroundStyle(Theme.menuIcon).frame(width: 18, height: 18).contentShape(Rectangle())
            }
            .buttonStyle(.plain).tip("Dismiss")
        }
        .padding(.leading, 12).padding(.trailing, 8).padding(.vertical, 10)
        .frame(maxWidth: 360, alignment: .leading)
        .modifier(MenuCard(radius: 12, linear: true))
        .task(id: text) {
            try? await Task.sleep(for: .seconds(6))
            if !Task.isCancelled { close() }
        }
    }
}

/// Zero's mark while the window gets ready: soft grey, with a brighter band of it sweeping across, corner to corner,
/// every 1.6 s, so a wait (an update restarting zerod) reads as loading. With Reduce Motion, it breathes instead.
private struct LoadingMark: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    private static let period = 1.6

    var body: some View {
        TimelineView(.animation) { context in
            let phase = context.date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: Self.period) / Self.period
            if reduceMotion {
                ZeroMark().foregroundStyle(.secondary).opacity(0.55 + 0.45 * (0.5 - 0.5 * cos(phase * 2 * .pi)))
            } else {
                // The band's middle, from just off one corner to just off the other, easing in and out.
                let eased = 0.5 - 0.5 * cos(phase * .pi)
                let at = -0.35 + 1.7 * eased
                ZeroMark().foregroundStyle(.tertiary)
                    .overlay {
                        ZeroMark().foregroundStyle(.primary)
                            .mask {
                                // Sampled along the diagonal (a gradient's stops must lie within it): bright at the band's
                                // middle, nothing 0.3 either side.
                                LinearGradient(
                                    stops: (0...20).map { step in
                                        let x = Double(step) / 20
                                        return .init(color: .black.opacity(max(0, 1 - abs(x - at) / 0.3)), location: x)
                                    }, startPoint: .topLeading, endPoint: .bottomTrailing)
                            }
                    }
            }
        }
    }
}

/// A scroll view's ends faded while there's more beyond them, 16 pt, and sharp where it ends: the rail's workspaces, a
/// docked card's long body. Without it, a line cut flat at the edge read as broken, not as more to scroll.
private struct ScrollFades: ViewModifier {
    static let edge: CGFloat = 16
    @State private var beyond = [false, false]
    func body(content: Content) -> some View {
        content
            .onScrollGeometryChange(for: [Bool].self) { geometry in
                let top = geometry.contentOffset.y + geometry.contentInsets.top
                return [top > 0.5, top + geometry.containerSize.height < geometry.contentSize.height - 0.5]
            } action: { _, now in
                beyond = now
            }
            .softEdges(top: beyond[0] ? Self.edge : 0, bottom: beyond[1] ? Self.edge : 0)
            .animation(.easeOut(duration: 0.15), value: beyond)
    }
}

extension View {
    func scrollFades() -> some View { modifier(ScrollFades()) }
}

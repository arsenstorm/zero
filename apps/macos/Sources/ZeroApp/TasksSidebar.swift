import AppKit
import SwiftUI
import ZeroCore

struct TasksSidebar: View {
    let workspace: Workspace
    @Bindable var navigation: Navigation
    private var place: Navigation.Place {
        get { navigation.place }
        nonmutating set { navigation.place = newValue }
    }
    /// Leads whose workers the user opened, one per line: the rest stay folded, new ones included.
    @AppStorage("openLeads") private var opened = ""
    /// Where each lead's row starts down the window's task area: where its hover card goes.
    /// Each row's top, for the peek card on hover: kept where writing it doesn't redraw the sidebar (rows moving in an
    /// animation write theirs every frame).
    @State private var tops = Tops()
    final class Tops {
        var y: [String: CGFloat] = [:];
        /// The list's own top in the same space, and where it's scrolled: a row's place in the list, for the reveal.
        /// Kept here, not in state: read only by the reveal, a scroll mustn't redraw the sidebar.
        var list: CGFloat = 0
        var scroll: ScrollGeometry?
        subscript(_ id: String) -> CGFloat? {
            get { y[id] }
            set { y[id] = newValue }
        }
    }
    /// How the tasks are ordered: by state (the board's own order), by name, or as they were dragged.
    @AppStorage("taskSort") private var sort = BoardRow.Sort.state
    /// The dragged order, one lead per line; tasks not in it yet go on top.
    @AppStorage("taskOrder") private var order = ""
    @State private var sortHovered = false
    /// The sort button's frame, where Zero's selector opens its menu.
    @State private var sortAnchor = CGRect.zero
    @State private var showingArchive = false

    /// The rows in the sidebar's order, the task open held where it was when it was opened (`held`).
    private func sorted(_ rows: [BoardRow]) -> [BoardRow] {
        BoardRow.kept(BoardRow.sorted(rows, by: sort, order: order), open: held?.session, at: held?.index)
    }

    /// This workspace's leads as the sidebar lists them.
    private var shownLeads: [BoardRow] { sorted(workspace.board.filter { $0.workspace == workspace.current }) }

    /// The task open and the place its row had as it was opened: reading it (Replied to Read) re-sorts it, and the row
    /// clicked moved away under the pointer, often out of view. Let go when another task opens.
    private struct Held { let session: String; let index: Int }
    @State private var held: Held?
    /// Until when a change to the rows shown (a lead unfolding, a re-sort) brings the open row into view again: just
    /// after it was opened, never while the user scrolls the list later.
    @State private var revealUntil = Date.distantPast
    /// Where the list is scrolled: ThinScrollbars' binding and the reveal's.
    @State private var position = ScrollPosition()

    /// The lead being dragged, as the control bar's dots are: how far the pointer has moved it.
    @State private var drag: (lead: String, y: CGFloat)?
    /// Each lead's group (it and its workers shown) as drawn, with the gap below it: groups differ in height.
    @State private var heights: [String: CGFloat] = [:]

    private func height(_ lead: String) -> CGFloat { (heights[lead] ?? 30) + 1 }

    /// Where the dragged lead would land now: past each group whose middle it has crossed.
    private func dropIndex(in ids: [String]) -> Int? {
        guard let drag, let from = ids.firstIndex(of: drag.lead) else { return nil }
        var (to, y) = (from, drag.y)
        while y > 0, to + 1 < ids.count, y > height(ids[to + 1]) / 2 { y -= height(ids[to + 1]); to += 1 }
        while y < 0, to > 0, -y > height(ids[to - 1]) / 2 { y += height(ids[to - 1]); to -= 1 }
        return to
    }

    /// While dragging, the groups between where it came from and where it would land make way by its height.
    private func shift(of lead: String, in ids: [String]) -> CGFloat {
        guard let drag, drag.lead != lead, let from = ids.firstIndex(of: drag.lead), let to = dropIndex(in: ids),
            let i = ids.firstIndex(of: lead)
        else { return 0 }
        if from < to, i > from, i <= to { return -height(drag.lead) }
        if to < from, i >= to, i < from { return height(drag.lead) }
        return 0
    }

    /// A press that moves 4 pt drags the lead; let go, it takes the slot it's over and the order is manual from then
    /// on. False if it never moved: a click.
    private func reorder(_ lead: String, in rows: [BoardRow]) -> TaskRow.Reorder {
        TaskRow.Reorder(
            changed: { y in if abs(y) >= 4 || drag != nil { drag = (lead, y) } },
            ended: {
                guard drag != nil else { return false }
                var ids = rows.map(\.session)
                let target = dropIndex(in: ids)
                withAnimation(Motion.animation(.snappy(duration: 0.25))) {
                    if let from = ids.firstIndex(of: lead), let target, target != from {
                        ids.remove(at: from)
                        ids.insert(lead, at: target)
                        order = BoardRow.arranged(ids, in: order)
                        sort = .manual
                    }
                    drag = nil
                }
                return true
            })
    }

    /// Leads that aren't on the board: finished and gone offline with nothing for the user. One running isn't (a task
    /// just started, before the board has it, is among the tasks: `starting`); one being archived isn't either.
    private func earlier(_ all: [Conversation]) -> [Conversation] {
        let ids = Set(all.map(\.id)), onBoard = Set(workspace.board.map(\.session))
        let saved = workspace.savedForLater
        return all.filter { lead in
            (lead.parent.map { !ids.contains($0) } ?? true) && !onBoard.contains(lead.id) && !workspace.putAway.contains(lead.id)
                && !saved.contains(lead.id) && lead.status == .offline
        }.reversed()
    }

    /// Leads started and running that the board hasn't got to yet: rows of their own, Working, until it has.
    private func starting(_ all: [Conversation]) -> [BoardRow] {
        let ids = Set(all.map(\.id)), onBoard = Set(workspace.board.map(\.session))
        return all.filter { lead in
            (lead.parent.map { !ids.contains($0) } ?? true) && !onBoard.contains(lead.id) && !workspace.putAway.contains(lead.id)
                && lead.status != .offline && workspace.workspace(of: lead) == workspace.current
        }
        .compactMap { BoardRow.starting(session: $0.id, task: Workspace.label(of: $0), workspace: workspace.current) }
    }

    var body: some View {
        SidebarColumn(title: workspace.currentWorkspace.name) {
            SidebarItem("New task", icon: "compose", selected: place == .home, shortcut: "⌘N") { place = .home }
                .keyboardShortcut("n", modifiers: .command)
            SidebarItem("All tasks", icon: "list-checkbox", selected: place == .board) { place = .board }
            // This workspace's notes and loops: their pages take the sidebar's place, with a way back to here.
            SidebarItem("Later", icon: "bookmark") { place = .later }
            SidebarItem("Scratchpads", icon: "note-3") { place = .pads }
            SidebarItem("Loops", icon: "repeat") { place = .loops }
            // Each lead's workers looked up once per update, not by searching every task for every row.
            let all = workspace.conversations
            let workersOf = Dictionary(grouping: all.filter { $0.parent != nil }, by: { $0.parent ?? "" })
            // Not before the first board: until then every lead looks like it isn't on it.
            let earlier = workspace.board.isEmpty ? [] : earlier(all).filter { workspace.workspace(of: $0) == workspace.current }
            // A list of its own per workspace: a switch swaps it at once, rather than animating every row out and
            // the other workspace's in (the list's .animation took a switch for tasks coming and going: 250 ms).
            ScrollView {
                taskList(all: all, workersOf: workersOf, earlier: earlier).id(workspace.current)
                    .onGeometryChange(for: CGFloat.self) {
                        $0.frame(in: .named("tasks")).minY
                    } action: { [tops] in
                        tops.list = $0
                    }
            }
            .onScrollGeometryChange(for: ScrollGeometry.self, of: { $0 }) { [tops] _, now in tops.scroll = now }
            // The task open, however it was opened (a link, a card, a report): its row scrolled into view. Again
            // once the window has gone to its workspace (just after, WorkspaceView), whose list holds the row.
            .onChange(of: [place.key, navigation.worker ?? "", workspace.current], initial: true) {
                hold()
                revealUntil = Date().addingTimeInterval(1.5)
                reveal()
            }
            // Its row where it's drawn: after its lead unfolds, or the list settles.
            .onChange(of: shownLeads.map(\.session) + [opened]) { if Date() < revealUntil { reveal() } }
            // In the sidebar's padding: at its edge, clear of the rows. Its position is the reveal's too.
            .thinScrollbar(outset: 10, remember: "sidebar.tasks", position: $position)
            .scrollIndicators(.never)
            .background { taskShortcuts }
            // Soft edges, as the conversation has: more above, more below.
            .softEdges(top: Self.fadeTop, bottom: Self.fadeBottom)
            // The list has the sidebar's whole height: what's said about the daemon lies over its foot, on a fade, and
            // the last task scrolls clear of it.
            .safeAreaInset(edge: .bottom, spacing: 0) { footer }
        }
    }

    /// Not lazy: a lazy stack reuses row views, and a task added at the top showed a reused row whose state icon
    /// wasn't its own (or none). A sidebar holds tens of tasks, not thousands.
    private func taskList(all: [Conversation], workersOf: [String: [Conversation]], earlier: [Conversation]) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            tasksHeader
            if workspace.board.isEmpty {
                Text("No tasks yet").font(.system(size: 13)).foregroundStyle(.secondary).padding(.leading, TaskRow.inset).frame(height: 30)
            }
            leads(all: all, workersOf: workersOf)
            if !earlier.isEmpty {
                SidebarHeading(text: "Earlier")
                ForEach(earlier) { lead in
                    // A task row, so its title is on the leads' edge, past the chevron's slot.
                    TaskRow(title: Workspace.label(of: lead), state: nil, selected: place == .task(lead.id)) { place = .task(lead.id) }
                        .zeroContextMenu("task-\(lead.id)") { TaskMenu.items(lead.id, in: workspace, navigation: navigation) }
                }
            }
        }
        // The last task clear of the fade at the foot.
        .padding(.bottom, 36)
        // Tasks coming and going move the rest smoothly, Earlier's included.
        .animation(
            Motion.animation(.snappy(duration: 0.25)),
            value: (workspace.board.map(\.session) + starting(all).map(\.session) + earlier.map(\.id)))
    }

    /// The heading where every sidebar's is, its sort button centred over the tasks' state icons below.
    private var tasksHeader: some View {
        HStack(spacing: 0) {
            Text("Tasks").font(.system(size: 13)).foregroundStyle(.secondary).padding(.leading, 10)
            Spacer()
            Button {
                WorkspaceSelector.shared.toggle("tasks", kind: .menu, anchor: sortAnchor, rows: taskMenuRows)
            } label: {
                NucleoIcon("sliders", size: 13).foregroundStyle(.secondary).frame(width: 24, height: 24)
                    .background(
                        sortHovered || WorkspaceSelector.shared.open == "tasks" ? Theme.hover : .clear,
                        in: RoundedRectangle(cornerRadius: 6)
                    )
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .onHover { sortHovered = $0 }
            .onGeometryChange(for: CGRect.self) {
                $0.frame(in: .global)
            } action: {
                sortAnchor = $0
            }
            // A row's state icon is 14 pt, 10 pt in from the edge: its centre is 17 pt in, as this 24 pt button's.
            .padding(.trailing, 5).tip("Sort, pause or unarchive tasks")
            .zeroDialog(isPresented: $showingArchive) { ArchiveSheet(workspace: workspace) }
        }
        // A 16 pt heading line with 18 above and 6 below, as SidebarHeading has, now 24 pt for the button.
        .padding(.top, 14).padding(.bottom, 2)
    }

    /// The Tasks heading's menu, in Zero's selector: how they're sorted, pausing them, and the archive.
    private func taskMenuRows() -> [SelectorSection] {
        // This workspace's tasks: for the night, or while you're away.
        let here = workspace.board.filter { $0.workspace == workspace.current }
        let running = here.filter { $0.ownState != .paused }.map(\.session)
        let paused = here.filter { $0.ownState == .paused }.map(\.session)
        let sorts: [(BoardRow.Sort, String, String)] = [
            (.state, "State", "circle-check"), (.name, "Name", "heading-1"),
            (.manual, "Manual (drag to arrange)", "ordered-list"),
        ]
        var pausing: [(id: String, title: String, glyph: String, selected: Bool, pick: () -> Void)] = []
        if !running.isEmpty {
            pausing.append(("pause", "Pause all tasks", "circle-pause:glyph", false, { Task { await workspace.pause(running) } }))
        }
        if !paused.isEmpty {
            pausing.append(
                ("resume", "Resume paused tasks", "arrow-rotate-clockwise:glyph", false, { Task { await workspace.unpause(paused) } }))
        }
        return ComposerRows.menu(
            [
                sorts.map { option, title, glyph in (option.rawValue, title, glyph, sort == option, { sort = option }) },
                pausing,
                [("archive", "Archived tasks…", "layers", false, { showingArchive = true })],
            ].filter { !$0.isEmpty })
    }

    /// The rows in a stack of their own, masked at its top: one arriving slides in from under the heading
    /// as the rest move down, rather than across it. The mask reaches well below, for the archive card.
    private func leads(all: [Conversation], workersOf: [String: [Conversation]]) -> some View {
        let opened = Set(opened.split(separator: "\n").map(String.init))
        // A worker open shows its lead's workers while it is, without opening the lead for good.
        let shown: String? = if case let .task(lead) = place, navigation.worker != nil { lead } else { nil }
        let rows = sorted(workspace.board.filter { $0.workspace == workspace.current } + starting(all))
        let holding = openRow
        return VStack(alignment: .leading, spacing: 1) {
            ForEach(rows) { row in
                leadGroup(
                    row, workers: workersOf[row.session] ?? [], open: opened.contains(row.session) || row.session == shown,
                    holding: holding, in: rows)
            }
        }
        .mask(alignment: .top) { Rectangle().padding(.bottom, -800) }
    }

    /// A lead and its workers move as one, with no gap between them: the branch runs unbroken.
    private func leadGroup(_ row: BoardRow, workers: [Conversation], open: Bool, holding: String?, in rows: [BoardRow]) -> some View {
        let ids = rows.map(\.session)
        return VStack(alignment: .leading, spacing: 0) {
            TaskRow(
                // As the board shows it: one not running says Offline, not the work it was last at.
                title: row.task, state: row.shownState,
                selected: place == .task(row.session) && navigation.worker == nil,
                fold: workers.isEmpty ? nil : open, why: row.why,
                action: {
                    // Its worker shown, the same task: back to the lead.
                    place = .task(row.session)
                    navigation.worker = nil
                }, toggle: { toggle(row.session) }, reorder: reorder(row.session, in: rows)
            )
            // Its own id, for the reveal: a row inside its lead's group isn't found by the group's.
            .id(row.session)
            .zeroContextMenu("task-\(row.session)") { TaskMenu.items(row.session, in: workspace, navigation: navigation) }
            .onGeometryChange(for: CGFloat.self) {
                $0.frame(in: .named("tasks")).minY
            } action: {
                tops[row.session] = $0
            }
            .onHover { inside in TaskPeek.shared.hover(row.session, top: tops[row.session] ?? 0, inside: inside && drag == nil) }
            // Its workers, a row each. Its issues aren't rows (not tasks of their own, a row with nothing to open):
            // they're in its details pane.
            if open {
                ForEach(Array(workers.enumerated()), id: \.element.id) { index, worker in
                    workerRow(worker, of: row, branch: index == workers.count - 1 ? .last : .middle, selected: holding == worker.id)
                }
            }
        }
        .onGeometryChange(for: CGFloat.self) {
            $0.size.height
        } action: {
            heights[row.session] = $0
        }
        .offset(y: drag?.lead == row.session ? drag!.y : shift(of: row.session, in: ids))
        .animation(drag?.lead == row.session ? nil : Motion.animation(.snappy(duration: 0.2)), value: dropIndex(in: ids))
        .zIndex(drag?.lead == row.session ? 1 : 0)
        // A task arriving slides in under the heading as the rest move down; one leaving fades.
        .transition(.asymmetric(insertion: Motion.transition(.move(edge: .top).combined(with: .opacity)), removal: .opacity))
    }

    private func workerRow(_ worker: Conversation, of row: BoardRow, branch: TaskRow.Branch, selected: Bool) -> some View {
        TaskRow(
            title: Workspace.label(of: worker),
            state: row.member(worker.id).map(\.shownState) ?? TaskRow.state(of: worker),
            selected: selected,
            // Its own why: the issue rows a member's row carries are its lead's.
            branch: branch,
            why: row.member(worker.id).map {
                var own = $0; own.issues = nil; return own.why
            } ?? "",
            action: {
                place = .task(row.session)
                navigation.worker = worker.id
            }
        )
        .id(worker.id)
        .zeroContextMenu("worker-\(worker.id)") { TaskMenu.items(worker.id, in: workspace, navigation: navigation) }
        .onGeometryChange(for: CGFloat.self) {
            $0.frame(in: .named("tasks")).minY
        } action: {
            tops[worker.id] = $0
        }
        .onHover { inside in TaskPeek.shared.hover(worker.id, top: tops[worker.id] ?? 0, inside: inside && drag == nil) }
    }

    /// ⌘1 to ⌘9: the first nine tasks as the sidebar shows them (this workspace's, leads only), as a browser's tabs.
    private var taskShortcuts: some View {
        let rows = shownLeads.prefix(9)
        return ForEach(Array(rows.enumerated()), id: \.element.session) { index, row in
            Button("") {
                place = .task(row.session); navigation.worker = nil
            }
            .keyboardShortcut(KeyEquivalent(Character(String(index + 1))), modifiers: .command)
        }
        .hidden()
    }

    /// The open task's row scrolled to, no further than needed (a worker's lead shows its workers meanwhile, `leads`).
    /// Through the scroll view's one position (ThinScrollbars binds it): a ScrollViewReader's scroll beside that
    /// binding moved nothing (round 4's log: the row drawn below the fold, unmoved after both). Not animated, as
    /// the pads' list reveals.
    private func reveal() {
        guard let row = openRow else { return }
        // No anchor: only as far as brings it into view, nothing when it's there. Again once a lead's workers have
        // unfolded (their rows' place known only then).
        DispatchQueue.main.async { position.scrollTo(id: row) }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) {
            position.scrollTo(id: row)
            DispatchQueue.main.async { clearOfFades(row) }
        }
    }

    private static let fadeTop: CGFloat = 20
    private static let fadeBottom: CGFloat = 28

    /// The open row brought out from under the list's soft edges (or the footer), once scrolled to: brought only to an
    /// edge, it sat dimmed, as a row that runs on below does. One clear of them already stays where it is.
    private func clearOfFades(_ row: String) {
        guard let g = tops.scroll, let top = tops[row].map({ $0 - tops.list }) else { return }
        let height = TaskRow.height
        let high = g.visibleRect.minY + max(g.contentInsets.top, Self.fadeTop)
        let low = g.visibleRect.maxY - max(g.contentInsets.bottom, Self.fadeBottom)
        let by: CGFloat = top + height > low ? top + height - low : top < high ? top - high : 0
        guard abs(by) > 0.5 else { return }
        // ScrollPosition's point is from the content's top; the offset has the top inset in it.
        position.scrollTo(y: max(0, g.contentOffset.y + g.contentInsets.top + by))
    }

    /// The row that holds the task open: its own, or for a worker's worker (no row of its own) the direct worker it's
    /// under; its lead's when it isn't under it.
    private var openRow: String? {
        guard case let .task(lead) = place else { return nil }
        guard let worker = navigation.worker else { return lead }
        let parents = Dictionary(
            workspace.conversations.compactMap { task in task.parent.map { (task.id, $0) } }, uniquingKeysWith: { first, _ in first })
        return BoardRow.sidebarRow(of: worker, under: lead, parents: parents) ?? lead
    }

    /// A task opened: its row held at the place it has now, as the user saw it; the one held before takes its own.
    private func hold() {
        guard case let .task(lead) = place else { held = nil; return }
        guard held?.session != lead else { return }
        // As `leads` lists them, those just starting included.
        let rows = sorted(workspace.board.filter { $0.workspace == workspace.current } + starting(workspace.conversations))
        held = rows.firstIndex { $0.session == lead }.map { Held(session: lead, index: $0) }
    }

    private func toggle(_ lead: String) {
        var set = Set(opened.split(separator: "\n").map(String.init))
        if set.contains(lead) { set.remove(lead) } else { set.insert(lead) }
        opened = set.sorted().joined(separator: "\n")
    }

    /// At the foot, while Zero can't reach its daemon: that, on a fade over the list's end. (What tasks use and the
    /// accounts' usage are in the rail.)
    @ViewBuilder private var footer: some View {
        if !workspace.connected {
            NucleoLabel("Connecting to Zero's daemon…", icon: "plug", size: 12)
                .font(.system(size: 11)).foregroundStyle(.secondary).lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 10).padding(.vertical, 10)
                .padding(.horizontal, 10).padding(.top, 22)
                .background(
                    LinearGradient(
                        stops: [.init(color: Theme.composer.opacity(0), location: 0), .init(color: Theme.composer, location: 0.5)],
                        startPoint: .top, endPoint: .bottom)
                )
                .padding(.horizontal, -10)
        }
    }
}

/// Two tasks to work together: the other picked from the board's, and both told about each other and how to reach it.
struct PairSheet: View {
    let task: TaskMenu.Named
    let others: [BoardRow]
    let pick: (String) -> Void
    @Environment(\.closeDialog) private var dismiss
    @State private var chosen: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            DialogTitle(
                text: "Work with another task",
                detail:
                    "\(task.name) and the task you pick each hear about the other and how to reach it, and settle between them what they can."
            )
            ScrollView {
                VStack(spacing: 2) {
                    ForEach(others, id: \.session) { row in
                        Button {
                            chosen = row.session
                        } label: {
                            HStack {
                                Text(row.task).font(.system(size: 13)).lineLimit(1)
                                Spacer()
                                NucleoIcon("check", size: 13).foregroundStyle(Theme.menuHot).opacity(chosen == row.session ? 1 : 0)
                            }
                            .padding(.horizontal, 10).frame(height: 30)
                            .background(chosen == row.session ? Theme.row : .clear, in: RoundedRectangle(cornerRadius: 8))
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            .thinScrollbar()
            .frame(maxHeight: 260)
            HStack {
                Spacer()
                DialogButton(title: "Cancel") { dismiss() }
                DialogButton(title: "Work together", kind: .primary, enabled: chosen != nil) {
                    if let chosen { pick(chosen) }
                    dismiss()
                }
            }
        }
        .frame(width: 380)
    }
}

/// A task's menu, the same wherever it opens (its sidebar row's right-click, its page's ⋯, the Board's ⋯): where it
/// opens, what it is, its session, and putting it away. A worker's has no workspace or Later of its own.
@MainActor enum TaskMenu {
    struct Named: Identifiable { let id: String; let name: String; let ticket: String? }
    /// The task being renamed, or paired with another: its dialog is the window's (WorkspaceView).
    @MainActor @Observable final class Asked {
        static let shared = Asked()
        var renaming: Named?
        var pairing: Named?
        /// Mid-turn: Restart agent asks first.
        var restarting: Named?
        /// Move to project with files in its folder: asked first.
        var moving: Moving?
    }

    /// A task to move into a project, and how many files go with it.
    struct Moving: Identifiable { let id: String; let folder: String; let files: Int }

    /// What the agent is asked when the user wants to know where it is: sent as Zero's, so the conversation shows its
    /// first line as a quiet event ("The user asked for a status update."), the rest under it.
    static let statusCheck = """
        The user asked for a status update.

        Where is this task now? Answer in two or three lines, then post the same as a Zero \
        note: `zero note "<where it is>"`, with --blocked and --needs "<what you need from the user>" if you're waiting \
        on them, --waiting if on something else, --done if it's finished, --merged once it's merged. Keep the task's \
        state pad current too. Then \
        carry on with what you were doing.
        """

    static func items(_ id: String, in workspace: Workspace, navigation: Navigation) -> [[MenuItem]] {
        let row = workspace.board.first { $0.session == id }
        let conversation = workspace.conversation(id)
        let worker = conversation?.parent != nil
        let task = Named(
            id: id, name: row?.task ?? conversation.map(Workspace.label(of:)) ?? id, ticket: row?.ticket ?? conversation?.ticket)
        // Workspace: every one in its own menu, the one it's in (the sidebar's) ticked; another moves it there.
        let moves =
            workspace.workspaces.count > 1 && !worker
            ? [
                MenuItem(
                    "Workspace", "layers",
                    children: workspace.workspaces.map { w in
                        var item = MenuItem(w.name, w.glyph) {
                            if w.id != workspace.current { Task { await workspace.place(id, in: w.id) } }
                        }
                        item.selected = w.id == workspace.current
                        return item
                    })
            ] : []
        // Resume only for a task you paused. One Zero parked (its agent stopped to save memory, idle or waiting on you)
        // is as a running one to you. Restart agent: a fresh process on the same conversation, asked first mid-turn.
        let busy = conversation.map { $0.status == .working || $0.status == .waiting || $0.status == .starting } ?? false
        let session =
            workspace.isPaused(id)
            ? [MenuItem("Resume", "media-play") { Task { await workspace.unpause([id]) } }]
            : [
                MenuItem("Pause", "circle-pause") { Task { await workspace.pause([id]) } },
                MenuItem("Restart agent", "arrow-rotate-clockwise") {
                    if busy { Asked.shared.restarting = task } else { Task { await workspace.restartAgent(id) } }
                },
            ]
        // Its lead: a worker let go of it, a task of its own put under another (not one of its own workers).
        let leads = worker ? [] : workspace.possibleLeads(of: id)
        let lead =
            worker
            ? [MenuItem("Detach from lead", "link-slash") { Task { await workspace.setParent(id, nil) } }]
            : leads.isEmpty
                ? []
                : [
                    MenuItem(
                        "Move under…", "unordered-list",
                        children: leads.map { other in
                            MenuItem(Workspace.label(of: other)) { Task { await workspace.setParent(id, other.id) } }
                        })
                ]
        // Out of its own new folder in ~/Zero: into a project (its files with it, asked first), or the folder made one
        // (this Mac's: a joined Mac's projects are its own to add to).
        let projects: [MenuItem] = Projects.folders.map { folder in
            MenuItem(Projects.name(of: folder), "folder") { move(id, from: conversation?.cwd ?? "", to: folder, in: workspace) }
        }
        let newProject: [MenuItem] =
            Joined.current != nil
            ? []
            : [MenuItem("New project from this folder", "folder-plus") { if let cwd = conversation?.cwd { Projects.add(cwd) } }]
        let toProject =
            worker || !(conversation.map { Projects.isTaskFolder($0.cwd) } ?? false)
            ? []
            : [
                MenuItem("Move to project", "folder", children: projects + newProject)
            ]
        let later =
            worker
            ? []
            : [
                MenuItem("Save for later", "bookmark") {
                    if navigation.place == .task(id) { navigation.place = .home }
                    Task { await workspace.saveForLater(id) }
                }
            ]
        // As Linear's: the task itself first, then what its agent does, then copying and opening it elsewhere, then
        // putting it away.
        return [
            [MenuItem("Rename task", "pen") { Asked.shared.renaming = task }] + statusItems(id, in: workspace) + moves + lead + toProject
                + [
                    MenuItem("Work with…", "link") { Asked.shared.pairing = task }
                ],
            [MenuItem("Ask for a status update", "message-check") { Task { await workspace.notify(id, text: statusCheck) } }] + session,
            [TaskCopyMenu.item(id, in: workspace)]
                + (conversation.map {
                    [OpenTarget.menuItem($0, in: workspace), OpenTarget.continueItem($0, in: workspace)].compactMap { $0 }
                }
                    ?? []),
            later + [MenuItem("Archive…", "archive") { workspace.archiving = id }],
        ]
    }

    /// Its files (none: nothing to ask) go with it; with some, the user says so first.
    private static func move(_ id: String, from cwd: String, to folder: String, in workspace: Workspace) {
        // A joined Mac's folder can't be counted from here: asked first, its files not counted (0).
        guard Joined.current == nil else { return Asked.shared.moving = Moving(id: id, folder: folder, files: 0) }
        let files = ((try? FileManager.default.contentsOfDirectory(atPath: cwd)) ?? []).filter { $0 != ".git" }.count
        if files == 0 {
            Task { await workspace.move(id, to: folder) }
        } else {
            Asked.shared.moving = Moving(id: id, folder: folder, files: files)
        }
    }

    /// Where a task stands, by the user's word when its agent can't know (the last of it was the user's own work): a
    /// "Status" row whose own menu has the states the user may set, each as the sidebar draws it, the one it's
    /// in checked.
    private static func statusItems(_ id: String, in workspace: Workspace) -> [MenuItem] {
        // A lead's row, or a worker in one.
        let now =
            workspace.board.first { $0.session == id }?.state
            ?? workspace.board.lazy.compactMap { $0.team?.first { $0.session == id }?.state }.first
        let states: [(BoardRow.State, String)] = [(.done, "done"), (.waiting, "waiting"), (.blocked, "blocked")]
        let choices = states.map { state, word in
            let look = TaskStateIcon.look(state)
            return MenuItem(look.name, glyph: look.symbol, tint: look.color.mark, selected: now == state) {
                Task { await workspace.setStatus(id, word) }
            }
        }
        return [MenuItem("Status", "circle-check", children: choices)]
    }
}

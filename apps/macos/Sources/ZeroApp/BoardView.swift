import AppKit
import SwiftUI
import ZeroCore

// The board: every task at once, most urgent first, as a list on a card (ListCard), hairlines between rows.

struct BoardView: View {
    let workspace: Workspace
    let navigation: Navigation

    var body: some View {
        // The workspace shown, as the sidebar: another workspace's tasks are there.
        let rows = workspace.board.filter { $0.workspace == workspace.current }
        // One place says nothing: a task's folder shows under its title only when there are several.
        let places = Set(rows.map(\.place).filter { !$0.isEmpty }).count > 1
        let (running, offline) = (rows.filter(\.online), rows.filter { !$0.online })
        // The page's name always, as the Inbox's and Settings' pages keep theirs empty. No tasks at all: the page's one
        // empty state, centred in the whole page (over the scroll view, which fills it), not the Running table's too.
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                PageTitle(text: "All tasks").padding(.bottom, 24)
                if !rows.isEmpty {
                    VStack(alignment: .leading, spacing: 32) {
                        // Nothing running: its line in the section's card, as Settings' "None yet", a row's height; no
                        // headings over nothing (they go on the first card with rows).
                        SettingsSection(title: "Running") {
                            if running.isEmpty {
                                ListCard(headed: false) {
                                    EmptyView()
                                } content: {
                                    Text("Nothing is running").font(.system(size: 13)).foregroundStyle(.secondary)
                                        .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 18).frame(height: 40)
                                }
                            } else {
                                table(running, places: places, head: true)
                            }
                        }
                        // Its columns are the card above's: their headings once, on the first card shown.
                        if !offline.isEmpty {
                            SettingsSection(title: "Not running") { table(offline, places: places, head: running.isEmpty) }
                        }
                    }
                }
            }
            .centredColumn(1040)
            .padding(.vertical, PageTitle.top)
        }
        .thinScrollbar(remember: "board")
        .overlay {
            if rows.isEmpty {
                EmptyState(
                    title: "No tasks yet", detail: "Each task is an agent at work on one thing you asked.", icon: "list-checkbox",
                    action: ("New task", { navigation.place = .home }))
            }
        }
    }

    private func table(_ rows: [BoardRow], places: Bool, head: Bool) -> some View {
        ListCard(headed: head) {
            Self.line(head: true, task: Text("Task"), state: Text("State"), now: Text("Latest"), actions: Text(""))
        } content: {
            VStack(spacing: 0) {
                ForEach(Array(rows.enumerated()), id: \.element.id) { index, row in
                    if index > 0 { Hairline() }
                    BoardRowView(workspace: workspace, navigation: navigation, row: row, places: places)
                }
            }
        }
    }

    /// One row of the table, the header included: the state's column fixed, the task and what it does now sharing what's
    /// left, the task never under 180.
    static func line(head: Bool, task: some View, state: some View, now: some View, actions: some View) -> some View {
        HStack(alignment: .center, spacing: 16) {
            task.frame(minWidth: 180, maxWidth: .infinity, alignment: .leading)
            state.frame(width: 150, alignment: .leading)
            now.frame(maxWidth: .infinity, alignment: .leading)
            actions.frame(width: 28)
        }
        .font(head ? .system(size: 12, weight: .medium) : .system(size: 13))
        .tracking(head ? -0.2 : 0)
        .foregroundStyle(head ? AnyShapeStyle(.secondary) : AnyShapeStyle(.primary))
        // One row height in both of a page's tables (the Inbox's too): its state pill's.
        .frame(minHeight: head ? 0 : 20).padding(.horizontal, 18).padding(.vertical, head ? 7 : 10)
        .contentShape(Rectangle())
    }

    /// What a task does now, its Markdown read as plain words: no link (the row is the button and opens the task), no
    /// bold, italic or code, which stood out of a quiet line.
    static func now(_ markdown: String) -> String {
        let read =
            (try? AttributedString(markdown: markdown, options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace)))
            ?? AttributedString(markdown)
        return String(read.characters)
    }

    /// A title's first line, "…" after it when more lines follow, as the sidebar and the panel cut it.
    static func firstLine(_ text: String) -> String {
        let lines = text.split(whereSeparator: \.isNewline)
        return String(lines.first ?? "") + (lines.count > 1 ? "…" : "")
    }
}

/// One task's row: its title (and folder), its state, what it does now, and its ⋯, quiet until the row is pointed at.
private struct BoardRowView: View {
    let workspace: Workspace
    let navigation: Navigation
    let row: BoardRow
    let places: Bool
    @State private var hovered = false

    var body: some View {
        Button {
            navigation.place = .task(row.session)
        } label: {
            BoardView.line(
                head: false,
                // One line each, the whole of it on hover: a title's first line, as the sidebar shows it. Its folder
                // under it on every row when there are several, so the rows keep one height.
                // The title is what tells rows apart, so it's cut last: the worker count goes on the place line when
                // there is one, and gives way before the title when there isn't.
                task: VStack(alignment: .leading, spacing: 1) {
                    HStack(spacing: 6) {
                        // Its whole on hover only when cut or longer than its first line: a tip on every row of 45
                        // showed at once from row to row.
                        CutText(text: BoardView.firstLine(row.task), whole: row.task).font(.system(size: 13, weight: .medium))
                            .layoutPriority(1)
                        if row.workers > 0 && !places { Text(workers).foregroundStyle(.secondary).lineLimit(1) }
                    }
                    // A row with no place keeps the line's room.
                    if places { Text(placeLine).font(.system(size: 12)).foregroundStyle(.secondary).lineLimit(1) }
                },
                // What it waits on the user for, in the pill's tip: a line under it changed the row's height.
                state: StateLabel(state: row.shownState).tip(needs ?? ""),
                now: CutText(text: BoardView.now(row.now ?? "")).foregroundStyle(.secondary),
                actions: Text(""))
        }
        .buttonStyle(Hovering(radius: 0, hover: Theme.row))
        // Over the row's last column, not in its label: a menu inside a button gives its clicks to the button.
        .overlay(alignment: .trailing) {
            RowActions(workspace: workspace, navigation: navigation, id: row.session, quiet: !hovered).padding(.trailing, 12)
        }
        .onHover { hovered = $0 }
    }

    private var workers: String { row.workers == 1 ? "1 worker" : "\(row.workers) workers" }

    /// Its folder, and its workers after it: "acme-docs · 3 workers".
    private var placeLine: String {
        let parts = [row.place, row.workers > 0 ? workers : ""].filter { !$0.isEmpty }
        return parts.isEmpty ? " " : parts.joined(separator: " · ")
    }

    /// What a blocked task waits on the user for: an open ask first, then what the agent handed over.
    private var needs: String? {
        if let first = row.asks.first { return first.title + (row.asks.count > 1 ? " (+\(row.asks.count - 1) more)" : "") }
        return row.needs
    }
}

/// A row's ⋯ at its end: the task's menu, as its sidebar row has it.
private struct RowActions: View {
    let workspace: Workspace
    let navigation: Navigation
    let id: String
    /// Tertiary while its row isn't pointed at: a column of the same mark at full strength said nothing.
    var quiet = false
    @State private var anchor = CGRect.zero

    var body: some View {
        let name = "board-" + id
        // A menu-wide anchor: the menu hangs under the button, its right edge on the button's.
        let toggle = {
            let width = SelectorView.width(.menu)
            WorkspaceSelector.shared.toggle(
                name, kind: .menu, anchor: CGRect(x: anchor.maxX - width, y: anchor.minY, width: width, height: anchor.height)
            ) { ZeroContextMenu.sections(TaskMenu.items(id, in: workspace, navigation: navigation)) }
        }
        Button(action: unlessClicked(toggle)) {
            NucleoIcon("dots", size: 15).frame(width: 30, height: 30)
        }
        .buttonStyle(Hovering(selected: WorkspaceSelector.shared.open == name))
        .foregroundStyle(quiet && WorkspaceSelector.shared.open != name ? AnyShapeStyle(.tertiary) : AnyShapeStyle(.secondary))
        .opensOnPress(toggle)
        .onGeometryChange(for: CGRect.self) {
            $0.frame(in: .global)
        } action: {
            anchor = $0
        }
        .tip("More")
    }
}

/// One line of text, cut short with an ellipsis when it doesn't fit. While `moving`, a line that doesn't fit glides
/// left to its end after a moment and stops there; it slides back when `moving` ends.
struct Marquee: View {
    let text: String
    let moving: Bool
    @State private var full: CGFloat = 0
    @State private var shown: CGFloat = 0
    @State private var offset: CGFloat = 0
    @State private var scrolling = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        Text(text).lineLimit(1)
            .opacity(scrolling ? 0 : 1)
            .frame(maxWidth: .infinity, alignment: .leading)
            .onGeometryChange(for: CGFloat.self) {
                $0.size.width
            } action: {
                shown = $0
            }
            .background(alignment: .leading) {
                Text(text).lineLimit(1).fixedSize().hidden()
                    .onGeometryChange(for: CGFloat.self) {
                        $0.size.width
                    } action: {
                        full = $0
                    }
            }
            .overlay(alignment: .leading) {
                if scrolling { Sliding(text: text, offset: offset) }
            }
            .clipped()
            // Moving from the start (a card's title) glides once it's measured.
            .onChange(of: moving) { glide() }
            .onChange(of: full) { glide() }
            .onChange(of: shown) { glide() }
    }

    /// The title as it slides: fading out into the end of its room rather than cut off there, and into its start
    /// once it leaves it, the fade whole within its first few points (worked out each frame of the slide), so a title
    /// that moves only a little still fades rather than being cut.
    private struct Sliding: View, Animatable {
        let text: String
        var offset: CGFloat
        var animatableData: CGFloat {
            get { offset }
            set { offset = newValue }
        }

        var body: some View {
            Color.clear
                .overlay(alignment: .leading) { Text(text).lineLimit(1).fixedSize().offset(x: offset) }
                .mask {
                    HStack(spacing: 0) {
                        LinearGradient(colors: [.clear, .black], startPoint: .leading, endPoint: .trailing).frame(
                            width: min(Self.fade, max(0, -offset * 4)))
                        Color.black
                        LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing).frame(width: Self.fade)
                    }
                }
        }

        static let fade: CGFloat = 14
    }

    private func glide() {
        let distance = full - shown
        if moving, distance > 0, !reduceMotion {
            guard offset != -distance else { return }
            scrolling = true
            // An ease-out that holds a steady pace (about 42 points a second) through its first half and slows only to
            // come to rest at the end: 30 points a second on average, so a long name takes longer at the same pace.
            withAnimation(.timingCurve(0.4, 0.5, 0.6, 1, duration: max(0.6, distance / 30)).delay(0.8)) { offset = -distance }
        } else if scrolling {
            withAnimation(.easeOut(duration: 0.2)) {
                offset = 0
            } completion: {
                if offset == 0 { scrolling = false }
            }
        }
    }
}

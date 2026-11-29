import SwiftUI
import ZeroCore

// Loops: named instructions an agent follows, kept by zerod (loops.rs) and named as @name in a message or a brief.
// The page lists them, edits one (its description and words), shows the loops it names and the sessions that ran it.

/// The loops' names, for messages' renderer: "@name" in a message is a pill that opens the loop.
@MainActor enum LoopNames {
    static var known: [String] = [] { didSet { if known != oldValue { LinkInputs.shared.changed() } } }
}

/// The scratchpads' titles by id, for the renderer: a zero://pad link in a message reads as its pad's title.
@MainActor enum PadNames {
    static var known: [String: String] = [:] { didSet { if known != oldValue { LinkInputs.shared.changed() } } }
}

struct LoopsPage: View {
    let workspace: Workspace
    @Bindable var navigation: Navigation
    /// The inbox's names for agents: a run by a task put away shows its name, never its key.
    let store: Store
    @State private var naming = false
    /// The loop the user asked to delete, until they confirm.
    @State private var deleting: ZerodLink.Loop?
    @State private var search = ""
    @FocusState private var searchFocus: Bool
    /// The row under the pointer: its ⋯ shows then, as while it's the open loop or its menu is open.
    @State private var hovered: String?

    /// The loop picked, else the list's first, as Later opens its first: kept once made, while it's in the list, so a
    /// loop added above it doesn't swap the page.
    private var shown: String? {
        if case .loop(let name) = navigation.place { return name }
        if let first, workspace.loopsHere.contains(where: { $0.name == first }) { return first }
        return workspace.loopsHere.first?.name
    }
    @State private var first: String?
    @State private var position = ScrollPosition()
    @State private var listed = ColumnRows()
    /// The open loop once the list has its row, for the reveal.
    private var listedOpen: String? {
        guard let shown, workspace.loopsHere.contains(where: { $0.name == shown }) else { return nil }
        return shown
    }

    /// A row's menu, its ⋯ and its right-click the same.
    private func menu(_ loop: ZerodLink.Loop) -> [[MenuItem]] {
        [
            [
                MenuItem("Copy name", "copy") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString("@" + loop.name, forType: .string)
                }
            ],
            [MenuItem("Delete…", "trash") { deleting = loop }],
        ]
    }

    /// A row's ⋯, as the pads Trash's rows have: shown under the pointer, on the open loop and while its menu is open;
    /// hidden, it keeps its place (nothing jumps).
    private func more(_ loop: ZerodLink.Loop) -> some View {
        let id = "loop-more-\(loop.name)"
        let shownNow = hovered == loop.name || shown == loop.name || WorkspaceSelector.shared.open == id
        return RowMoreMenu(menu: id) { menu(loop) }
            .padding(.trailing, 4)
            .opacity(shownNow ? 1 : 0)
            .allowsHitTesting(shownNow)
    }

    var body: some View {
        HStack(spacing: 0) {
            SidebarColumn(
                title: "Loops", back: { navigation.place = navigation.homePlace },
                actions: [SidebarAction(tip: "New loop", run: { naming = true })]
            ) {
                ListSearch(text: $search, focused: $searchFocus, enabled: !workspace.loopsHere.isEmpty)
                ScrollView {
                    VStack(alignment: .leading, spacing: 1) {
                        if found.isEmpty && !search.trimmingCharacters(in: .whitespaces).isEmpty { NoMatches() }
                        ForEach(found) { loop in
                            Button {
                                navigation.place = .loop(loop.name)
                            } label: {
                                VStack(alignment: .leading, spacing: 2) {
                                    CutText(text: "@" + loop.name).font(.system(size: 13))
                                    // No description keeps its line's room, so the name stays on the first line.
                                    CutText(text: loop.description.isEmpty ? " " : loop.description).font(.system(size: 12))
                                        .foregroundStyle(.secondary)
                                }
                                // One height, a description or none: it saves as it's typed, and the row jumped.
                                // Room for the ⋯ kept shown or not, so the name doesn't change its cut on hover.
                                .frame(maxWidth: .infinity, alignment: .leading).padding(.leading, 10).padding(.trailing, 32)
                                .frame(height: 42)
                            }
                            .buttonStyle(Hovering(selected: shown == loop.name))
                            .overlay(alignment: .trailing) { more(loop) }
                            .onHover { inside in
                                if inside { hovered = loop.name } else if hovered == loop.name { hovered = nil }
                            }
                            .columnRow(loop.name, in: listed)
                            .zeroContextMenu("loop-\(loop.name)") { menu(loop) }
                        }
                    }
                }
                // In the sidebar's padding, its position the reveal's too: the open loop's row scrolled into view, clear
                // of the soft edges, once the list has it (a loop opened from a Names token or an @name below the fold).
                .thinScrollbar(outset: 10, remember: "sidebar.loops", position: $position)
                .scrollIndicators(.never)
                .columnList(open: listedOpen, rows: listed, position: $position, remember: "sidebar.loops")
            }
            Rectangle().fill(Theme.stroke).frame(width: 1)
            Group {
                if let shown {
                    LoopEditor(workspace: workspace, navigation: navigation, store: store, name: shown).id(shown)
                } else if workspace.loopsLoaded {
                    // Nothing picked opens the first, so this is an empty list; before zerod's first answer, nothing.
                    EmptyState(
                        title: "No loops yet",
                        detail: "A loop is an instruction an agent follows when a message names it as @name.",
                        icon: "repeat", action: ("New loop…", { naming = true }))
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity).background(Theme.card)
        }
        .task(id: workspace.loopsVersion) { await workspace.loadLoops() }
        .onChange(of: workspace.loopsHere.map(\.name), initial: true) { _, names in
            if first.map({ !names.contains($0) }) ?? true { first = names.first }
        }
        .zeroDialog(isPresented: $naming) {
            NewLoopSheet(workspace: workspace) { navigation.place = .loop($0) }
        }
        // A loop has no trash to come back from, as a pad has: asked first.
        .zeroDialog(item: $deleting) { loop in
            DeleteLoopSheet(name: loop.name) {
                Task {
                    await workspace.deleteLoop(loop.name)
                    if shown == loop.name { navigation.place = .loops }
                }
            }
        }
    }

    /// The loops the search finds, by name or description.
    private var found: [ZerodLink.Loop] {
        let query = search.trimmingCharacters(in: .whitespaces).lowercased()
        guard !query.isEmpty else { return workspace.loopsHere }
        return workspace.loopsHere.filter { $0.name.contains(query) || $0.description.lowercased().contains(query) }
    }
}

/// "Delete @name?", in Zero's dialog.
private struct DeleteLoopSheet: View {
    let name: String
    let confirm: () -> Void
    @Environment(\.closeDialog) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            // A confirm names its item on two lines at most, cut at the end: a long name never grows the dialog.
            DialogTitle(text: "Delete @\(name)?", detail: "It goes at once: a loop has no trash.", lines: 2)
            HStack(spacing: 8) {
                Spacer()
                DialogButton(title: "Cancel") { dismiss() }
                DialogButton(title: "Delete", kind: .destructive) {
                    confirm(); dismiss()
                }
            }
        }
        .frame(width: 340)
    }
}

/// A new loop's name: typed as words, shown as the name zerod keeps, made only once zerod has it (its refusal shown here).
private struct NewLoopSheet: View {
    let workspace: Workspace
    let made: (String) -> Void
    @State private var name = ""
    @State private var problem: String?
    @State private var making = false
    @Environment(\.closeDialog) private var dismiss

    private var slug: String { LoopName.slug(name) }
    /// Why Create is off, when the name is typed but won't do.
    private var refusal: String? {
        if slug.count > LoopName.most { return "At most \(LoopName.most) characters" }
        if workspace.loops.contains(where: { $0.name == slug }) { return "@\(slug) exists already" }
        return nil
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            DialogTitle(text: "New loop")
            PromptField(prompt: "Name", text: $name, dialog: true).onSubmit(submit).firstField()
            // The name it will have, or why it can't: at the button row's left end, on the buttons' baseline, as every
            // form's error line, so it never adds height or moves the field.
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(problem ?? refusal ?? (slug.isEmpty ? " " : "@" + slug))
                    .foregroundStyle(
                        problem != nil || refusal != nil ? AnyShapeStyle(Theme.errorText) : AnyShapeStyle(.secondary)
                    )
                    .lineLimit(1).truncationMode(problem == nil && refusal == nil ? .middle : .tail)
                    .cutTip(problem ?? refusal ?? "").font(.system(size: 12))
                Spacer(minLength: 12)
                DialogButton(title: "Cancel") { dismiss() }
                DialogButton(title: "Create", kind: .primary, enabled: !slug.isEmpty && refusal == nil && !making, action: submit)
            }
        }
        .frame(width: FormDialog.width)
        .onChange(of: name) { problem = nil }
    }

    private func submit() {
        guard !slug.isEmpty, refusal == nil, !making else { return }
        let chosen = slug
        making = true
        Task {
            if let error = await workspace.saveLoop(chosen, description: "", body: "") {
                problem = error
                making = false
            } else {
                dismiss()
                made(chosen)
            }
        }
    }
}

/// One loop: its description and words, saved a moment after typing; the loops it names; the sessions that ran it.
private struct LoopEditor: View {
    let workspace: Workspace
    @Bindable var navigation: Navigation
    let store: Store
    let name: String
    @State private var loop: ZerodLink.Loop?
    @State private var description = ""
    @State private var text = ""
    @State private var saved = (description: "", text: "")
    @State private var problem: String?
    @State private var save: Task<Void, Never>?
    @State private var missing = false
    /// The line under the title being typed in: a field then, words on the page otherwise.
    @State private var describing = false
    @FocusState private var describeFocus: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let loop {
                // As a pad's page: the column inside, the editor's scroll view across the pane.
                header(loop).centredColumn(760)
                PadDocument(
                    text: $text, scrollToLine: .constant(nil), sectionLink: { _ in nil }, padLink: ("zero://loop/" + name, "@" + name),
                    linkName: "loop", memory: "loop"
                )
                .onChange(of: text) { _, now in if now != saved.text { scheduleSave() } }
                .onChange(of: description) { _, now in if now != saved.description { scheduleSave() } }
                // Over the foot of the text, as a pad's conflict, clear of the footer: it takes no room, so the text
                // doesn't move under the caret.
                .overlay(alignment: .bottom) {
                    if let problem { FloatingBanner { Banner(message: problem) } }
                }
                if !loop.children.isEmpty || !loop.uses.isEmpty { footer(loop).centredColumn(760) }
            } else if missing {
                EmptyState(title: "No such loop").frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .task { await load() }
        .task(id: workspace.loopsVersion) { await refresh() }
        .onDisappear { flush() }
    }

    private func header(_ loop: ZerodLink.Loop) -> some View {
        VStack(alignment: .leading, spacing: PageTitle.gap) {
            // The action centred on the title's first line, however many it takes, 12 pt from it at the least, as a
            // pad's and a Later note's.
            HStack(alignment: .top, spacing: 12) {
                PageTitle(text: "@" + loop.name).frame(maxWidth: .infinity, alignment: .leading)
                GhostButton(title: "Copy name", icon: "copy") {
                    NSPasteboard.general.clearContents(); NSPasteboard.general.setString("@" + loop.name, forType: .string)
                }
                .tip("Copy @\(loop.name) to name it in a message")
                .frame(height: PageTitle.lineHeight)
            }
            description(loop)
        }
        // Straight on to the formatting bar's row, as a pad's header.
        .padding(.top, PageTitle.top)
    }

    /// The line under the title, secondary as on every page: words, and a field only while it's typed in (the field
    /// drew its words in the primary colour on the page, whatever its style said).
    @ViewBuilder private func description(_ loop: ZerodLink.Loop) -> some View {
        if describing {
            PromptField(prompt: "What this loop is for, in a line", text: $description, font: PageTitle.subtitle)
                .foregroundStyle(.secondary).frame(height: PageTitle.subtitleHeight)
                .focused($describeFocus)
                .onAppear { describeFocus = true }
                .onSubmit { describeFocus = false }
                .onChange(of: describeFocus) { if !describeFocus { describing = false } }
        } else {
            Text(description.isEmpty ? "What this loop is for, in a line" : description).lineLimit(1).cutTip(description)
                .font(PageTitle.subtitle)
                .foregroundStyle(description.isEmpty ? .tertiary : .secondary)
                .frame(maxWidth: .infinity, alignment: .leading).frame(height: PageTitle.subtitleHeight).contentShape(Rectangle())
                .pointerStyle(.horizontalText)
                .onTapGesture { describing = true }
        }
    }

    /// The loops it names, and the sessions that ran it, latest first: each under its label, 6 pt below it.
    private func footer(_ loop: ZerodLink.Loop) -> some View {
        VStack(alignment: .leading, spacing: 16) {
            if !loop.children.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    GroupLabel(text: "Names")
                    // Wrapped onto more lines as they come; a name too long for the column cut in its middle.
                    TokenFlow(spacing: 6) {
                        ForEach(loop.children, id: \.self) { child in
                            Button {
                                navigation.place = .loop(child)
                            } label: {
                                Text("@" + child).lineLimit(1).truncationMode(.middle).cutTip("@" + child)
                            }
                            .buttonStyle(.plain).font(.system(size: 12.5, weight: .medium)).foregroundStyle(Theme.tokenText.asColor)
                            .padding(.horizontal, 6).padding(.vertical, 2).background(
                                Theme.tokenFill.asColor, in: RoundedRectangle(cornerRadius: 5)
                            )
                        }
                    }
                }
            }
            if !loop.uses.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    GroupLabel(text: "Run by")
                    // The latest five, and how many there are past them: the footer sits under the editor, out of its
                    // scroll, and twelve runs left the editor a third of the window.
                    VStack(alignment: .leading, spacing: 8) {
                        ForEach(Array(loop.uses.reversed().prefix(5).enumerated()), id: \.offset) { _, use in
                            useRow(use)
                        }
                        // The runs past the five shown, as every list's overflow line counts what it hides.
                        let hidden = loop.uses.count - 5
                        if hidden > 0 {
                            Text(hidden == 1 ? "1 more run" : "\(hidden) more runs").font(.system(size: 12)).foregroundStyle(.tertiary)
                        }
                    }
                }
            }
        }
        .padding(.vertical, 16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(alignment: .top) { Rectangle().fill(Theme.stroke).frame(height: 1) }
    }

    /// A session that ran it: its title on one line (the whole of it on hover), its role, state and when.
    private func useRow(_ use: ZerodLink.Loop.Use) -> some View {
        // The title and its role take what's left, the title cut first; the pills in one column, as the board's. One
        // height, the pill's, with a pill or none (an ended task's): the footer sits on the window's foot, and a row
        // that shrank as its task was put away moved the editor.
        HStack(spacing: 8) {
            HStack(spacing: 8) {
                if let named = title(of: use.session) {
                    Button {
                        navigation.place = .task(use.session)
                    } label: {
                        // Opens its task, so a link: medium on a dashed underline, as the details pane's.
                        TaskDetails.linked(BoardView.firstLine(named)).cutTip(BoardView.firstLine(named), whole: named)
                    }
                    .buttonStyle(.plain).font(.system(size: 13, weight: .medium))
                } else {
                    // Put away: nothing to open, so words, not a link; its name as the inbox says it, never its key.
                    let gone = store.displayName(of: "zerod-" + use.session)
                    CutText(text: gone).font(.system(size: 13)).foregroundStyle(.secondary)
                }
                Text(use.role).font(.system(size: 12)).foregroundStyle(.secondary).fixedSize()
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            Group {
                if let known = state(of: use.session) { StateLabel(state: known) }
            }
            .frame(width: 120, alignment: .leading)
            WhenText(date: Date(timeIntervalSince1970: TimeInterval(use.at) / 1000)).font(.system(size: 12))
                .monospacedDigit().foregroundStyle(.secondary).fixedSize()
        }
        .frame(height: 20)
    }

    /// A task still in Zero's lists, to open; nil once it's put away.
    private func title(of session: String) -> String? {
        if let row = workspace.board.first(where: { $0.session == session }) { return row.task }
        if let conversation = workspace.conversations.first(where: { $0.id == session }) { return Workspace.label(of: conversation) }
        return nil
    }

    /// As the board shows it: the lead's own state (a worker's ask is its own row's), Offline when it isn't running.
    private func state(of session: String) -> BoardRow.State? {
        if let row = workspace.board.first(where: { $0.session == session }) { return row.shownState }
        return workspace.board.lazy.compactMap { $0.member(session) }.first.map(\.shownState)
    }

    private func load() async {
        guard let fresh = await workspace.readLoop(name) else { missing = true; return }
        loop = fresh
        description = fresh.description
        text = fresh.body
        saved = (fresh.description, fresh.body)
    }

    /// Someone else's change (an agent's run recorded, an edit elsewhere), taken when nothing here is unsaved.
    private func refresh() async {
        guard let fresh = await workspace.readLoop(name) else { return }
        if text == saved.text && description == saved.description && save == nil {
            loop = fresh
            description = fresh.description
            text = fresh.body
            saved = (fresh.description, fresh.body)
        } else {
            loop = fresh
        } // what's typed here stays; the children and uses shown are the latest
    }

    private func scheduleSave() {
        save?.cancel()
        save = Task {
            try? await Task.sleep(for: .milliseconds(600))
            guard !Task.isCancelled else { return }
            await write()
            save = nil
        }
    }

    private func flush() {
        save?.cancel()
        save = nil
        if text != saved.text || description != saved.description { Task { await write() } }
    }

    private func write() async {
        let (description, text) = (description, text)
        if let error = await workspace.saveLoop(name, description: description, body: text) { problem = error; return }
        problem = nil
        saved = (description, text)
        if let fresh = await workspace.readLoop(name) { loop = fresh }
    }
}

/// Tokens in rows, a new row when the next doesn't fit, 6 pt between them both ways. Each is offered at most the row's
/// width, so a long one is cut to fit rather than run out of the column.
private struct TokenFlow: Layout {
    var spacing: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        let placed = arrange(subviews, width: width)
        let used = placed.map { $0.frame.maxX }.max() ?? 0
        return CGSize(width: proposal.width ?? used, height: placed.map { $0.frame.maxY }.max() ?? 0)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for item in arrange(subviews, width: bounds.width) {
            subviews[item.index].place(
                at: CGPoint(x: bounds.minX + item.frame.minX, y: bounds.minY + item.frame.minY),
                proposal: ProposedViewSize(item.frame.size))
        }
    }

    private func arrange(_ subviews: Subviews, width: CGFloat) -> [(index: Int, frame: CGRect)] {
        var out: [(index: Int, frame: CGRect)] = []
        var x: CGFloat = 0, y: CGFloat = 0, line: CGFloat = 0
        for index in subviews.indices {
            let ideal = subviews[index].sizeThatFits(.unspecified)
            let size = ideal.width > width ? subviews[index].sizeThatFits(ProposedViewSize(width: width, height: nil)) : ideal
            if x > 0 && x + size.width > width {
                x = 0
                y += line + spacing
                line = 0
            }
            out.append((index, CGRect(x: x, y: y, width: min(size.width, width), height: size.height)))
            x += size.width + spacing
            line = max(line, size.height)
        }
        return out
    }
}

private extension NSColor {
    var asColor: Color { Color(nsColor: self) }
}

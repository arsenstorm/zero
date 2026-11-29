import SwiftUI
import ZeroCore

// Later: things to come back to, kept by zerod (later.rs). Tasks saved whole (Save for later: paused, out of the
// sidebar until resumed), and notes, each in plain words with the artifact behind it: agents save them (`zero later
// save`), or the user writes one. An item's link is zero://later/<id>.

struct LaterPage: View {
    let workspace: Workspace
    @Bindable var navigation: Navigation
    @State private var writing = false
    /// A note asked about before it goes: Later has no trash.
    @State private var deleting: ZerodLink.LaterItem?
    @State private var search = ""
    @FocusState private var searchFocus: Bool
    /// The suggestions agents saved unasked, folded away until opened.
    @AppStorage("later.suggestionsOpen") private var suggestionsOpen = false

    private var shown: String? { if case .laterItem(let id) = navigation.place { id } else { nil } }
    /// This workspace's: an item saved from a task keeps that task's workspace; one with none (or one since deleted) is
    /// Zero's, as tasks are.
    private var here: [ZerodLink.LaterItem] {
        let known = Set(workspace.workspaces.map(\.id))
        return workspace.later.filter { $0.workspace(among: known) == workspace.current }
    }
    /// The list: this workspace's, and first an item of another workspace's opened here (a zero://later/ link), so
    /// what's open always has its row.
    private var listed: [ZerodLink.LaterItem] {
        let mine = here
        guard let shown, !mine.contains(where: { $0.id == shown }), let other = workspace.later.first(where: { $0.id == shown })
        else { return mine }
        return [other] + mine
    }
    /// What the search finds, by its note or the task it came from, as Pads' and Loops' searches find theirs.
    private var found: [ZerodLink.LaterItem] {
        let query = search.trimmingCharacters(in: .whitespaces).lowercased()
        guard !query.isEmpty else { return listed }
        return listed.filter { $0.note.lowercased().contains(query) || ($0.task ?? "").lowercased().contains(query) }
    }
    /// What's open: the one picked, else the first in the list, as Pads and Loops open theirs. That first is kept while
    /// it's listed, so a new item at the top never changes the open page.
    private var open: String? {
        if let shown { return shown }
        if let first, listed.contains(where: { $0.id == first }) { return first }
        return listFirst
    }
    @State private var first: String?
    @State private var position = ScrollPosition()
    /// The rows' frames, for the reveal (`columnList`).
    @State private var rowFrames = ColumnRows()
    /// The open item once the list has its row, for the reveal: one opened by a link before the list loads is
    /// revealed when it arrives.
    private var listedOpen: String? {
        guard let open, listed.contains(where: { $0.id == open }) else { return nil }
        return open
    }
    /// The list's first: its first note or task, else its first suggestion.
    private var listFirst: String? { listed.first { $0.suggested != true || $0.done }?.id ?? listed.first?.id }

    var body: some View {
        HStack(spacing: 0) {
            SidebarColumn(
                title: "Later", back: { navigation.place = navigation.homePlace },
                actions: [SidebarAction(tip: "New note", run: { writing = true })]
            ) {
                ListSearch(text: $search, focused: $searchFocus, enabled: !listed.isEmpty)
                ScrollView {
                    VStack(alignment: .leading, spacing: 1) {
                        let matches = found
                        if matches.isEmpty && !search.trimmingCharacters(in: .whitespaces).isEmpty { NoMatches() }
                        let suggested = matches.filter { $0.suggested == true && !$0.done }
                        ForEach(matches.filter { $0.suggested != true || $0.done }) { item in row(item) }
                        if !suggested.isEmpty {
                            // Unfolded while what's open is among them, so it always has its row.
                            let unfolded = suggestionsOpen || suggested.contains { $0.id == open }
                            Button {
                                suggestionsOpen = !unfolded
                            } label: {
                                // Its fold chevron first, as a sidebar's folds have it (Pads' folders, a lead's workers).
                                HStack(spacing: 7) {
                                    NucleoIcon("chevron-down", size: 10).rotationEffect(.degrees(unfolded ? 0 : -90)).frame(width: 10)
                                    Text("Suggested by agents")
                                    Spacer(minLength: 0)
                                    Text("\(suggested.count)").font(.system(size: 12)).monospacedDigit()
                                }
                                // SidebarHeading's type and gaps.
                                .font(.system(size: 13)).foregroundStyle(.secondary)
                                .padding(.horizontal, 10).padding(.top, 18).padding(.bottom, 6).contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .tip("Saved without you asking; keep the ones you want, the rest go a week after they were saved")
                            if unfolded { ForEach(suggested) { item in row(item) } }
                        }
                    }
                }
                .thinScrollbar(outset: 10, remember: "sidebar.later", position: $position)
                .scrollIndicators(.never)
                // The open item's row scrolled into view clear of the list's soft edges, as Pads and Loops do.
                .columnList(open: listedOpen, rows: rowFrames, position: $position, remember: "sidebar.later")
            }
            Rectangle().fill(Theme.stroke).frame(width: 1)
            Group {
                if let open {
                    LaterDetail(workspace: workspace, navigation: navigation, id: open).id(open)
                } else {
                    EmptyState(
                        title: "No notes yet",
                        detail: "Tasks you save for later wait here, paused, with the notes agents save for you.",
                        icon: "bookmark", action: ("New note…", { writing = true }))
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity).background(Theme.card)
        }
        .task { await workspace.loadLater() }
        .onChange(of: listed.map(\.id), initial: true) { _, ids in
            if first.map({ !ids.contains($0) }) ?? true { first = listFirst }
        }
        .zeroDialog(isPresented: $writing) {
            LaterWriter { note, artifact in
                let saved = await workspace.saveLater(note: note, artifact: artifact)
                guard let id = saved.id else {
                    // What failed first, then why, without the system's "(os error 13)".
                    let why = (saved.refused ?? "").replacing(#/ \(os error \d+\)$/#, with: "")
                    return why.isEmpty ? "Couldn't save the note" : "Couldn't save: " + why
                }
                navigation.place = .laterItem(id)
                return nil
            }
        }
        .zeroDialog(item: $deleting) { item in
            DeleteNoteSheet(note: item.note) {
                Task {
                    await workspace.deleteLater(item.id); if open == item.id { navigation.place = .later }
                }
            }
        }
    }

    private func resume(_ item: ZerodLink.LaterItem) {
        Task { if let session = await workspace.resumeLater(item.id) { navigation.place = .task(session) } }
    }

    private func row(_ item: ZerodLink.LaterItem) -> some View {
        Button {
            navigation.place = .laterItem(item.id)
        } label: {
            LaterRow(item: item)
        }
        .buttonStyle(Hovering(selected: open == item.id))
        .columnRow(item.id, in: rowFrames)
        .zeroContextMenu("later-\(item.id)") {
            [
                [MenuItem("Copy link", "link") { copy(item.link) }]
                    + (item.resume != nil && !item.done ? [MenuItem("Resume task", "media-play") { resume(item) }] : [])
                    + (item.suggested == true
                        ? [MenuItem("Keep", "bookmark") { Task { await workspace.editLater(item.id, ["keep": true]) } }] : [])
                    + [
                        MenuItem(item.done ? "Not done" : "Done", item.done ? "undo" : "check") {
                            Task { await workspace.editLater(item.id, ["done": !item.done]) }
                        }
                    ],
                [removal(item)],
            ]
        }
    }

    /// A suggestion dismissed and a saved task put back on hold at once, as on its page; a note asks first (no trash).
    private func removal(_ item: ZerodLink.LaterItem) -> MenuItem {
        let remove: () -> Void = {
            Task {
                await workspace.deleteLater(item.id); if open == item.id { navigation.place = .later }
            }
        }
        if item.suggested == true { return MenuItem("Dismiss", "xmark") { remove() } }
        if item.resume != nil && !item.done { return MenuItem("Put back", "undo") { remove() } }
        return MenuItem("Delete…", "trash") { deleting = item }
    }
}

/// A row: the note, then where it came from and when, done ones faded.
private struct LaterRow: View {
    let item: ZerodLink.LaterItem
    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(item.note).font(.system(size: 13)).lineLimit(1).strikethrough(item.done, color: .secondary)
            // The task it came from; when, on its page. None keeps its line's room, so the note stays on the first line.
            Text(source ?? " ").font(.system(size: 12)).foregroundStyle(.secondary).lineLimit(1)
        }
        .opacity(item.done ? 0.55 : 1)
        // Fixed, as Loops' two-line rows: the note in full is on its page.
        .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 10).frame(height: 42)
    }

    /// A saved task's note is that task's name: once is enough.
    private var source: String? { item.resume == nil ? item.task : nil }
}

/// One item: the note large, what to do with it, then the artifact in full; links, files and earlier versions.
private struct LaterDetail: View {
    let workspace: Workspace
    @Bindable var navigation: Navigation
    let id: String
    @State private var item: ZerodLink.LaterItem?
    @State private var version: Int?
    @State private var missing = false
    @State private var linksShown = false
    @State private var deleting = false
    private static let fewLinks = 3

    var body: some View {
        Group {
            // Outside the scroll view, so it sits in the pane's centre, as "No such scratchpad" and "No such loop" do.
            if missing && item == nil {
                EmptyState(title: "No such note").frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                page
            }
        }
        .task(id: version) { await load() }
        .zeroDialog(isPresented: $deleting) {
            DeleteNoteSheet(note: item?.note ?? "") {
                Task {
                    await workspace.deleteLater(id); navigation.place = .later
                }
            }
        }
        // Changed elsewhere (an agent editing it): read again, at the latest version.
        .onChange(of: workspace.later.first { $0.id == id }?.updated) {
            version = nil; Task { await load() }
        }
    }

    private var page: some View {
        ScrollView {
            if let item {
                VStack(alignment: .leading, spacing: 18) {
                    HStack(alignment: .top, spacing: 12) {
                        VStack(alignment: .leading, spacing: PageTitle.gap) {
                            // The note is the page's content, not only its title: shown whole.
                            PageTitle(text: item.note, lines: nil).textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
                            HStack(spacing: 4) {
                                // A saved task's title is already its name: Resume task is the way back to it.
                                if item.resume == nil, let task = item.task, let from = item.from {
                                    Button {
                                        navigation.place = .task(from)
                                    } label: {
                                        TaskDetails.linked(task)
                                    }
                                    // Primary, as every property link: the line around it is secondary.
                                    .buttonStyle(.plain).foregroundStyle(.primary).tip("Open the task it came from")
                                    Text("·")
                                }
                                // An agent's suggestion wasn't saved by the user: the word says whose it is, once.
                                let verb = item.suggested == true && !item.done ? "Suggested " : "Saved "
                                WhenText(date: item.createdAt) { verb + $0 }
                                if item.done { StatePill(text: "Done", color: Theme.done) }
                                if item.resume != nil && !item.done { StatePill(text: "Task", color: Theme.quiet) }
                            }
                            .font(PageTitle.subtitle).foregroundStyle(.secondary)
                            // A pill's height with or without one, as Pads' and Loops' lines: the actions under it
                            // stay put, and the line sits at one place on all three pages. "·" has a space's gaps (4).
                            .frame(height: PageTitle.subtitleHeight)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        // The rest of its actions at the title's end, centred on its first line, as a pad's and a loop's are.
                        RowMoreMenu(menu: "later-more") { more(item) }.frame(height: PageTitle.lineHeight)
                    }
                    actions(item)
                    if !item.links.isEmpty || !item.files.isEmpty {
                        VStack(alignment: .leading, spacing: 4) {
                            // A few, the rest a click away: a dozen pushed the artifact off the first screen.
                            let many = item.links.count + item.files.count > Self.fewLinks + 1
                            ForEach(many && !linksShown ? Array(item.links.prefix(Self.fewLinks)) : item.links, id: \.self) { link in
                                Button {
                                    if let url = URL(string: link) { LinearLinks.open(url) }
                                } label: {
                                    // Its end shows: where a link goes is at the end of its path.
                                    TaskDetails.linked(link).truncationMode(.middle)
                                }
                                .buttonStyle(.plain)
                            }
                            ForEach(
                                many && !linksShown ? Array(item.files.prefix(max(0, Self.fewLinks - item.links.count))) : item.files,
                                id: \.self
                            ) { file in
                                Button {
                                    HostFiles.open(file)
                                } label: {
                                    TaskDetails.linked((file as NSString).lastPathComponent)
                                }
                                .buttonStyle(.plain)
                            }
                            if many {
                                Button(linksShown ? "Hide links" : "Show all \(item.links.count + item.files.count) links") {
                                    linksShown.toggle()
                                }
                                .buttonStyle(.plain).font(.system(size: 12, weight: .medium)).foregroundStyle(.secondary)
                            }
                        }
                        .font(.system(size: 12.5)).foregroundStyle(.primary)
                    }
                    // Nothing under the actions when there's nothing behind the note.
                    if let artifact = item.artifact, !artifact.isEmpty {
                        Rectangle().fill(Theme.stroke).frame(height: 1)
                        MarkdownText(laterBody(artifact, note: item.note), size: 14, page: true)
                    }
                }
                .padding(.vertical, PageTitle.top)
                .centredColumn(760)
            }
        }
        .thinScrollbar(remember: "later." + id)
        .scrollIndicators(.never)
    }

    private func load() async {
        item = await workspace.laterItem(id, version: version)
        missing = item == nil
    }

    /// Its one main action under the title, with a suggestion's Keep and the versions; Send, Copy, Done and Delete are
    /// in the ⋯ at the title's end (`more`).
    @ViewBuilder private func actions(_ item: ZerodLink.LaterItem) -> some View {
        // A task saved whole: picked up where it was, its conversation and all, not started over from a note.
        if item.resume != nil && !item.done {
            DialogButton(title: "Resume task", kind: .primary, size: .compact) {
                Task { if let session = await workspace.resumeLater(item.id) { navigation.place = .task(session) } }
            }
        } else {
            // One row while it fits; narrower, the versions on a line of their own, so the row never pushes the window
            // wider.
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) {
                    leadingActions(item)
                    Spacer()
                    trailingActions(item)
                }
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 8) { leadingActions(item) }
                    HStack(spacing: 8) { trailingActions(item) }
                }
            }
        }
    }

    @ViewBuilder private func leadingActions(_ item: ZerodLink.LaterItem) -> some View {
        DialogButton(title: "Start a task from this", kind: .primary, size: .compact) {
            workspace.pendingDrafts["new"] = laterPickUp(item)
            navigation.place = .home
        }
        if item.suggested == true {
            GhostButton(title: "Keep", icon: "bookmark") {
                Task {
                    await workspace.editLater(item.id, ["keep": true]); await load()
                }
            }
            .tip("Keep it in Later; otherwise it goes a week after it was saved")
        }
    }

    /// The ⋯ menu: Send to a task, Copy, Done, then its removal as the last group: Put back for a saved task, Dismiss
    /// for a suggestion, Delete… for a note.
    private func more(_ item: ZerodLink.LaterItem) -> [[MenuItem]] {
        let saved = item.resume != nil && !item.done
        let tasks = workspace.board.filter { $0.workspace == workspace.current }
        var first: [MenuItem] = []
        if !saved && !tasks.isEmpty {
            let targets = tasks.map { row in
                MenuItem(row.task) {
                    Task {
                        await workspace.send(row.session, text: laterPickUp(item)); navigation.place = .task(row.session)
                    }
                }
            }
            first.append(MenuItem("Send to a task", "arrow-up-right", children: targets))
        }
        first.append(MenuItem("Copy", "copy") { copy(item.note + (item.artifact.map { "\n\n" + $0 } ?? "")) })
        // A suggestion is decided by Keep or Dismiss; Done comes once it is kept.
        if !saved && (item.suggested != true || item.done) {
            first.append(
                MenuItem(item.done ? "Not done" : "Done", item.done ? "undo" : "check") {
                    Task {
                        await workspace.editLater(item.id, ["done": !item.done]); await load()
                    }
                })
        }
        if saved {
            let back = MenuItem("Put back", "undo") {
                Task {
                    await workspace.deleteLater(item.id); navigation.place = .later
                }
            }
            return [first, [back]]
        }
        if item.suggested == true {
            let dismiss = MenuItem("Dismiss", "xmark") {
                Task {
                    await workspace.deleteLater(item.id); navigation.place = .later
                }
            }
            return [first, [dismiss]]
        }
        return [first, [MenuItem("Delete…", "trash") { deleting = true }]]
    }

    @ViewBuilder private func trailingActions(_ item: ZerodLink.LaterItem) -> some View {
        if item.versions.count > 1 {
            SettingChoice(
                id: "later-version",
                choices: [
                    item.versions.reversed().map { v in
                        (
                            title: "Version \(v.version) · " + When.stamp(Date(timeIntervalSince1970: TimeInterval(v.at))),
                            value: v.version
                        )
                    }
                ],
                selection: Binding(
                    get: { version ?? item.version }, set: { version = $0 == item.versions.last?.version ? nil : $0 })
            )
        }
    }
}

/// Writing one yourself: the note, and anything behind it. Open until zerod has it: a refused save (or zerod
/// restarting) keeps what was typed, with why beside the buttons.
private struct LaterWriter: View {
    /// Why it wasn't saved, or nil once it is.
    let save: @MainActor (String, String) async -> String?
    @Environment(\.closeDialog) private var dismiss
    @State private var note = ""
    @State private var artifact = ""
    @State private var saving = false
    @State private var refused: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            DialogTitle(text: "New note")
            // Titled fields with examples for prompts, as every form of two or more fields.
            DialogPart(title: "Note") {
                PromptField(prompt: "Rework the invoices export", text: $note, label: "Note", dialog: true, axis: .vertical)
                    // Two lines held from the start: typing never grows the dialog or moves its buttons.
                    .lineLimit(2, reservesSpace: true).firstField()
            }
            DialogPart(title: "Details") {
                // The pads' editor in a box: a fixed height, so the dialog doesn't grow as it's typed in.
                PadDocument(
                    text: $artifact, scrollToLine: .constant(nil), sectionLink: { _ in nil }, padLink: ("", ""), memory: "later.writer",
                    boxed: true, placeholder: "In Markdown (optional)"
                )
                // 16 pt less for the Note field's second line, so the dialog keeps its height.
                .frame(height: 142)
                .background(Theme.row, in: RoundedRectangle(cornerRadius: 8))
            }
            // Why a save was refused, at the row's left end on the buttons' baseline: it adds no height and moves no
            // field. The whole save failed, so it stands beside Create.
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                FormError(text: refused)
                Spacer(minLength: 12)
                DialogButton(title: "Cancel") { dismiss() }
                DialogButton(
                    // Create, as New loop and New folder: "Save" is for a form that edits a thing that exists.
                    title: "Create", kind: .primary, enabled: !saving && !note.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                ) {
                    saving = true
                    Task {
                        refused = await save(note, artifact)
                        saving = false
                        if refused == nil { dismiss() }
                    }
                }
            }
        }
        // The next edit clears why the last save was refused.
        .onChange(of: note) { refused = nil }
        .onChange(of: artifact) { refused = nil }
        .frame(width: FormDialog.width)
    }
}

private func copy(_ text: String) {
    NSPasteboard.general.clearContents()
    NSPasteboard.general.setString(text, forType: .string)
}

/// "Delete “<the note>”?", in Zero's dialog, as a loop's Delete asks: a note goes with its document, links and files.
/// Named by its first line, as its row reads it and as the pad's dialog names its pad.
private struct DeleteNoteSheet: View {
    let note: String
    let confirm: () -> Void
    @Environment(\.closeDialog) private var dismiss

    var body: some View {
        let name = note.split(whereSeparator: \.isNewline).first.map(String.init) ?? note
        VStack(alignment: .leading, spacing: 14) {
            // At most 2 lines, cut at the end, as every confirm that names its item.
            DialogTitle(
                text: name.isEmpty ? "Delete this note?" : "Delete “\(name)”?", detail: "It goes at once: Later has no trash.", lines: 2)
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

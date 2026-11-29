import AppKit
import SwiftUI
import ZeroCore

// Scratchpads: Markdown notes in folders, kept by zerod as files under ~/.zero/scratchpads and shared with agents
// through Zero's MCP server. A pad's link (zero://pad/<id>, #<section> for one heading) opens it here.

/// Copying links: plain (and as a URL, so apps that take links get one) or as Markdown with the pad's title.
enum PadLinks {
    static func copy(_ link: String, title: String, markdown: Bool = false) {
        let board = NSPasteboard.general
        board.clearContents()
        if markdown {
            board.setString("[\(title)](\(link))", forType: .string)
        } else {
            board.setString(link, forType: .string)
            if let url = URL(string: link) { board.writeObjects([url as NSURL]) }
        }
    }

    static func section(_ pad: String, _ slug: String) -> String { "zero://pad/\(pad)#\(slug)" }

    /// A zero://pad link's id and section.
    static func parse(_ url: URL) -> (id: String, section: String?)? {
        guard url.scheme == "zero", url.host() == "pad" else { return nil }
        let id = url.path().trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        return id.isEmpty ? nil : (id, url.fragment())
    }
}

struct ScratchpadsPage: View {
    let workspace: Workspace
    @Bindable var navigation: Navigation
    @State private var search = ""
    @FocusState private var searchFocus: Bool
    /// The folders shown open, one per line.
    @AppStorage("padsOpen") private var open = ""
    @State private var naming: Naming?
    /// The Trash folder at the list's foot shown open.
    @AppStorage("padsTrashOpen") private var trashOpen = false
    /// The trashed pad the user asked to delete for good, until they confirm.
    @State private var purging: PadSummary?

    /// What the name sheet is for.
    private enum Naming: Identifiable {
        case folder(in: String), rename(PadSummary)
        var id: String {
            switch self {
            case .folder(let parent): "folder:\(parent)";
            case .rename(let pad): "rename:\(pad.id)"
            }
        }
    }

    /// The pad picked, else the list's top pad as it's drawn (in an open folder or at the top level), as Later opens its
    /// first; with every pad in a closed folder, the first in the tree's order, its folders then opened.
    /// Kept once made, while it's in the list: opening or closing a folder to look in it swapped the editor's pad.
    private var shown: String? {
        if case .pad(let id) = navigation.place { return id }
        if let first, workspace.padsHere.contains(where: { $0.id == first }) { return first }
        return topPad
    }
    /// The row under the pointer, a pad's id or "folder:" and a folder's path: its ⋯ shows then.
    @State private var hovered: String?
    /// The first pick, kept (navigation.place stays .pads: it has no way to replace a place without a Back step).
    @State private var first: String?
    private var topPad: String? {
        let opened = Set(open.split(separator: "\n").map(String.init))
        return (firstPad(in: "", all: false, opened: opened) ?? firstPad(in: "", all: true, opened: opened))?.id
    }

    /// The first pad in the tree's order: each folder's (open, unless `all`) before the folder's own pads, as `tree` draws.
    private func firstPad(in folder: String, all: Bool, opened: Set<String>) -> PadSummary? {
        for child in workspace.padFolders where parent(of: child) == folder && (all || opened.contains(child)) {
            if let pad = firstPad(in: child, all: all, opened: opened) { return pad }
        }
        return workspace.padsHere.filter { $0.folder == folder }.min { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
    }
    /// The list's one scroll position (ThinScrollbars binds it): a ScrollViewReader's scroll beside it moved nothing.
    @State private var position = ScrollPosition()
    @State private var listed = ColumnRows()
    /// The open pad and its folder, once the list has it.
    private var shownPlace: PadPlace? {
        shown.flatMap { id in workspace.padsHere.first { $0.id == id }.map { PadPlace(id: id, folder: $0.folder) } }
    }
    private struct PadPlace: Equatable { let id: String, folder: String }

    var body: some View {
        HStack(spacing: 0) {
            SidebarColumn(
                title: "Scratchpads", back: { navigation.place = navigation.homePlace },
                actions: [
                    SidebarAction(icon: "folder-plus", tip: "New folder", run: { naming = .folder(in: "") }),
                    SidebarAction(tip: "New scratchpad", run: { create(in: "") }),
                ]
            ) {
                ListSearch(text: $search, focused: $searchFocus, enabled: !workspace.padsHere.isEmpty)
                ScrollView {
                    VStack(alignment: .leading, spacing: 1) { rows }
                }
                // In the sidebar's padding: at its edge, clear of the rows. Its position is the reveal's too.
                .thinScrollbar(outset: 10, remember: "sidebar.pads", position: $position)
                .scrollIndicators(.never)
                // The open pad's row scrolled into view clear of the list's soft edges, once the list has it.
                .columnList(open: shownPlace?.id, rows: listed, position: $position, remember: "sidebar.pads")
                // The first pick made once the list has pads, and again only when it's gone from it.
                .onChange(of: workspace.padsHere.map(\.id), initial: true) { _, ids in
                    if first.map({ !ids.contains($0) }) ?? true { first = topPad }
                }
                // The open pad shows in the list: its folders opened.
                .onChange(of: shownPlace, initial: true) { _, place in
                    guard let place else { return }
                    var path = ""
                    for part in place.folder.split(separator: "/") {
                        path = path.isEmpty ? String(part) : path + "/" + part
                        toggle(path, to: true)
                    }
                }
            }
            Rectangle().fill(Theme.stroke).frame(width: 1)
            Group {
                if let shown {
                    PadEditor(workspace: workspace, navigation: navigation, id: shown).id(shown)
                } else if workspace.padsLoaded && !workspace.padTrashHere.isEmpty {
                    // Every pad in the Trash, shown open in the list: not a first run, so no "yet" and no first-run line.
                    EmptyState(title: "No scratchpads", icon: "note-3", action: ("New scratchpad", { create(in: "") }))
                } else if workspace.padsLoaded {
                    // Nothing picked opens the first, so this is an empty list; before zerod's first answer, nothing.
                    EmptyState(
                        title: "No scratchpads yet",
                        detail: "Notes you and your agents share: copy a pad's link to hand it to one.",
                        icon: "note-3", action: ("New scratchpad", { create(in: "") }))
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity).background(Theme.card)
        }
        // Agents add and change pads too: read again when zerod says one changed, and every half minute for files
        // edited outside Zero.
        .task(id: workspace.padsVersion) {
            while !Task.isCancelled {
                await workspace.loadPads()
                try? await Task.sleep(for: .seconds(30))
            }
        }
        // Deleting for good can't be undone: asked first.
        .zeroDialog(item: $purging) { pad in
            PurgePadSheet(title: pad.title) { Task { await workspace.purgePad(pad.id) } }
        }
        .zeroDialog(item: $naming) { naming in
            switch naming {
            case .folder(let parent):
                NameSheet(title: parent.isEmpty ? "New folder" : "New folder in \(parent)", name: "", action: "Create") { name in
                    let path = parent.isEmpty ? name : "\(parent)/\(name)"
                    Task {
                        await workspace.makePadFolder(path); toggle(path, to: true); if !parent.isEmpty { toggle(parent, to: true) }
                    }
                }
            case .rename(let pad):
                NameSheet(title: "Rename", name: pad.title, action: "Rename") { name in Task { await workspace.renamePad(pad.id, to: name) }
                }
            }
        }
    }

    // The tree: each folder, with its folders and pads when it's open, then the top-level pads. A search shows matches
    // flat.

    @ViewBuilder private var rows: some View {
        let query = search.trimmingCharacters(in: .whitespaces).lowercased()
        if !query.isEmpty {
            let found = workspace.padsHere.filter { $0.title.lowercased().contains(query) || $0.folder.lowercased().contains(query) }
            if found.isEmpty { NoMatches() }
            ForEach(found) { pad in padRow(pad, depth: 0, showFolder: true) }
        } else {
            tree(in: "", depth: 0)
            // At the foot, only while it holds a pad: what was moved there, to put back or delete for good.
            if !workspace.padTrashHere.isEmpty { trash }
        }
    }

    @ViewBuilder private var trash: some View {
        Button {
            trashOpen.toggle()
        } label: {
            HStack(spacing: 7) {
                NucleoIcon("chevron-down", size: 10).foregroundStyle(.secondary)
                    .rotationEffect(.degrees(trashOpen || workspace.padsHere.isEmpty ? 0 : -90)).frame(width: 10)
                NucleoIcon("trash", size: 15).foregroundStyle(.secondary)
                Text("Trash").font(.system(size: 13)).lineLimit(1)
                Spacer(minLength: 0)
                Text("\(workspace.padTrashHere.count)").font(.system(size: 12)).foregroundStyle(.secondary).monospacedDigit()
            }
            .padding(.horizontal, 10).frame(height: 30)
        }
        .buttonStyle(Hovering())
        // With every pad in it, it's held open: a click that closed it would leave the list empty.
        .disabled(workspace.padsHere.isEmpty)
        // Open whenever there's nothing else: every pad in it, it's the page's one list.
        if trashOpen || workspace.padsHere.isEmpty {
            ForEach(workspace.padTrashHere) { pad in trashedRow(pad) }
        }
    }

    /// A trashed pad: not opened (it isn't a pad until it's back), its ⋯ menu the way back or out.
    private func trashedRow(_ pad: PadSummary) -> some View {
        let items: () -> [[MenuItem]] = {
            [
                // Opened where it went back to (its folders open, its row scrolled to), and only once it's there: a failed
                // restore opened "No such scratchpad".
                [
                    MenuItem("Put back", "undo") {
                        Task {
                            await workspace.restorePad(pad.id)
                            if workspace.padsHere.contains(where: { $0.id == pad.id }) { navigation.place = .pad(pad.id) }
                        }
                    }
                ],
                [MenuItem("Delete forever…", "trash") { purging = pad }],
            ]
        }
        return HStack(spacing: 7) {
            NucleoIcon("file-content", size: 15).foregroundStyle(.tertiary)
            CutText(text: pad.title).font(.system(size: 13)).foregroundStyle(.secondary)
            Spacer(minLength: 0)
            RowMoreMenu(menu: "pad-trash-\(pad.id)", items: items)
        }
        // The ⋯ 4 pt from the row's end, as a live row's.
        .padding(.leading, 10 + 14 + 17).padding(.trailing, 4).frame(height: 30)
        .contentShape(Rectangle())
        .zeroContextMenu("pad-trashed-\(pad.id)", items)
    }

    private func tree(in folder: String, depth: Int) -> AnyView {
        let opened = Set(open.split(separator: "\n").map(String.init))
        let children = workspace.padFolders.filter { parent(of: $0) == folder }
        return AnyView(
            Group {
                ForEach(children, id: \.self) { child in
                    folderRow(child, depth: depth, isOpen: opened.contains(child))
                    if opened.contains(child) { tree(in: child, depth: depth + 1) }
                }
                ForEach(
                    workspace.padsHere.filter { $0.folder == folder }.sorted {
                        $0.title.localizedStandardCompare($1.title) == .orderedAscending
                    }
                ) { pad in
                    padRow(pad, depth: depth, showFolder: false)
                }
            })
    }

    private func folderRow(_ folder: String, depth: Int, isOpen: Bool) -> some View {
        Button {
            toggle(folder, to: !isOpen)
        } label: {
            HStack(spacing: 7) {
                NucleoIcon("chevron-down", size: 10).foregroundStyle(.secondary).rotationEffect(.degrees(isOpen ? 0 : -90)).frame(width: 10)
                NucleoIcon("folder", size: 15).foregroundStyle(.secondary)
                CutText(text: name(of: folder)).font(.system(size: 13))
                Spacer(minLength: 0)
                // The ⋯ shows in the count's place: the count hidden keeps its room, and its least width keeps the
                // name clear of the ⋯ (as a pad row's 32 pt), so no name changes its cut on hover.
                Text("\(workspace.padsHere.filter { $0.folder == folder || $0.folder.hasPrefix(folder + "/") }.count)")
                    .font(.system(size: 12)).foregroundStyle(.secondary).monospacedDigit()
                    .frame(minWidth: 15, alignment: .trailing)
                    .opacity(folderMoreShown(folder) ? 0 : 1)
            }
            .padding(.leading, 10 + CGFloat(depth) * 14).padding(.trailing, 10).frame(height: 30)
        }
        .buttonStyle(Hovering())
        .overlay(alignment: .trailing) { folderMore(folder) }
        .onHover { inside in
            let key = "folder:" + folder
            if inside { hovered = key } else if hovered == key { hovered = nil }
        }
        .zeroContextMenu("pad-folder-\(folder)") { folderMenu(folder) }
    }

    private func folderMoreID(_ folder: String) -> String { "pad-folder-more-\(folder)" }
    /// A folder's ⋯ shows under the pointer and while its menu is open (a folder is never the open row).
    private func folderMoreShown(_ folder: String) -> Bool {
        hovered == "folder:" + folder || WorkspaceSelector.shared.open == folderMoreID(folder)
    }

    private func folderMore(_ folder: String) -> some View {
        let visible = folderMoreShown(folder)
        return RowMoreMenu(menu: folderMoreID(folder)) { folderMenu(folder) }
            .padding(.trailing, 4)
            .opacity(visible ? 1 : 0)
            .allowsHitTesting(visible)
    }

    /// A folder's menu, its ⋯ and its right-click the same.
    private func folderMenu(_ folder: String) -> [[MenuItem]] {
        [
            [
                MenuItem("New scratchpad here", "compose") { create(in: folder) },
                MenuItem("New folder inside…", "folder-plus") { naming = .folder(in: folder) },
            ],
            [MenuItem("Show in Finder", "folder") { NSWorkspace.shared.open(Self.root.appendingPathComponent(folder)) }],
        ]
    }

    private func padRow(_ pad: PadSummary, depth: Int, showFolder: Bool) -> some View {
        Button {
            navigation.place = .pad(pad.id)
        } label: {
            HStack(spacing: 7) {
                NucleoIcon("file-content", size: 15).foregroundStyle(.secondary)
                // The title is what was searched for: the folder name gives way first.
                CutText(text: pad.title).font(.system(size: 13)).layoutPriority(1)
                if showFolder && !pad.folder.isEmpty { CutText(text: pad.folder).font(.system(size: 12)).foregroundStyle(.secondary) }
                Spacer(minLength: 0)
            }
            // The folders' chevron gutter kept with no folder too, so rows don't move when the first is made.
            // Room for the ⋯ kept shown or not (as a loop's row), so no title changes its cut on hover.
            .padding(.leading, 10 + CGFloat(depth) * 14 + 17).padding(.trailing, 32)
            .frame(height: 30)
        }
        .buttonStyle(Hovering(selected: shown == pad.id))
        .overlay(alignment: .trailing) { more(pad) }
        .id(pad.id)
        .columnRow(pad.id, in: listed)
        .onHover { inside in
            if inside {
                hovered = pad.id
                workspace.prefetchPad(pad.id)
            } else if hovered == pad.id {
                hovered = nil
            }
        }
        .draggable(pad.link)
        .zeroContextMenu("pad-\(pad.id)") { menu(pad) }
    }

    /// A live pad's ⋯, by the loop rows' rule: shown under the pointer, on the open pad's row and while its menu is
    /// open; hidden, it keeps its room and takes no clicks. (A trashed row's is always shown: it's its only way in.)
    private func more(_ pad: PadSummary) -> some View {
        let id = "pad-more-\(pad.id)"
        let shownNow = hovered == pad.id || shown == pad.id || WorkspaceSelector.shared.open == id
        return RowMoreMenu(menu: id) { menu(pad) }
            .padding(.trailing, 4)
            .opacity(shownNow ? 1 : 0)
            .allowsHitTesting(shownNow)
    }

    /// "Move to folder", one submenu as "Move to workspace": the top level ("Scratchpads"), then each folder, less the
    /// pad's own. None when there's nowhere to go.
    private func moveToFolder(_ pad: PadSummary) -> [MenuItem] {
        let top: [(name: String, path: String)] = pad.folder.isEmpty ? [] : [("Scratchpads", "")]
        let folders = workspace.padFolders.filter { $0 != pad.folder }.map { (name: $0, path: $0) }
        let places = top + folders
        guard !places.isEmpty else { return [] }
        let children: [MenuItem] = places.map { place in
            MenuItem(place.name, "folder") { Task { await workspace.movePad(pad.id, to: place.path) } }
        }
        return [MenuItem("Move to folder", "folder-download", children: children)]
    }

    /// A live pad's menu, its ⋯ and its right-click the same.
    private func menu(_ pad: PadSummary) -> [[MenuItem]] {
        [
            [
                MenuItem("Copy link", "link") { PadLinks.copy(pad.link, title: pad.title) },
                MenuItem("Copy Markdown link", "copy") { PadLinks.copy(pad.link, title: pad.title, markdown: true) },
            ],
            [
                MenuItem("Rename…", "pen") { naming = .rename(pad) },
                MenuItem("Show in Finder", "folder") {
                    let file = Self.root.appendingPathComponent(pad.folder).appendingPathComponent(pad.title + ".md")
                    NSWorkspace.shared.activateFileViewerSelecting([file])
                },
            ],
            moveToFolder(pad)
                // Moved, it leaves this workspace's list; the user stays where they were. Folders are every
                // workspace's, so only pads move.
                + (workspace.workspaces.count > 1
                    ? [
                        MenuItem(
                            "Move to workspace", "layers",
                            children: workspace.workspaces.filter { $0.id != pad.workspace }.map { w in
                                MenuItem(w.name, w.glyph) { Task { await workspace.placePad(pad.id, in: w.id) } }
                            })
                    ] : []),
            [
                MenuItem("Move to Trash", "trash") {
                    Task {
                        await workspace.deletePad(pad.id)
                        if shown == pad.id { navigation.place = .pads }
                    }
                }
            ],
        ]
    }

    static let root = Paths.dir.appendingPathComponent("scratchpads")

    private func create(in folder: String) {
        Task {
            guard let pad = await workspace.createPad(in: folder) else { return }
            if !folder.isEmpty { toggle(folder, to: true) }
            navigation.place = .pad(pad.id)
        }
    }

    private func toggle(_ folder: String, to on: Bool) {
        var opened = Set(open.split(separator: "\n").map(String.init))
        if on { opened.insert(folder) } else { opened.remove(folder) }
        open = opened.sorted().joined(separator: "\n")
    }

    private func parent(of folder: String) -> String { folder.split(separator: "/").dropLast().joined(separator: "/") }
    private func name(of folder: String) -> String { folder.split(separator: "/").last.map(String.init) ?? folder }
}

/// A name asked for in Zero's dialog: a new folder's, a pad's new title, a task's.
struct NameSheet: View {
    let title: String
    @State var name: String
    let action: String
    let done: (String) -> Void
    /// Back to the name it had before the user's (an agent's own label), where there is one to go back to.
    var reset: (() -> Void)? = nil
    @Environment(\.closeDialog) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            DialogTitle(text: title)
            // Opens with the current name selected, so typing replaces it and an arrow key keeps it.
            PromptField(prompt: "Name", text: $name, dialog: true).onSubmit(submit).firstField()
            HStack(spacing: 8) {
                Spacer()
                if let reset {
                    DialogButton(title: "Use the default name") {
                        reset(); dismiss()
                    }
                }
                DialogButton(title: "Cancel") { dismiss() }
                DialogButton(title: action, kind: .primary, enabled: !name.trimmingCharacters(in: .whitespaces).isEmpty, action: submit)
            }
        }
        .frame(width: FormDialog.width)
    }

    private func submit() {
        let name = name.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty else { return }
        done(name)
        dismiss()
    }
}

/// One pad: its title (renamed when changed), what's in it, and its links. Typing saves a moment later, naming the
/// revision it started from; a pad changed meanwhile (an agent wrote to it) is reloaded when nothing is unsaved, and
/// otherwise asks which to keep.
private struct PadEditor: View {
    let workspace: Workspace
    @Bindable var navigation: Navigation
    let id: String
    @State private var pad: Pad?
    @State private var text = ""
    @State private var title = ""
    /// The text as last saved or loaded; typing makes `text` differ from it.
    @State private var saved = ""
    @State private var conflict: String?
    @State private var save: Task<Void, Never>?
    @State private var scrollTo: String?
    @State private var missing = false

    init(workspace: Workspace, navigation: Navigation, id: String) {
        self.workspace = workspace
        self.navigation = navigation
        self.id = id
        // Read before: shown in the first frame, not after a round trip to zerod.
        if let kept = workspace.cachedPad(id) {
            _pad = State(initialValue: kept)
            _text = State(initialValue: kept.content)
            _saved = State(initialValue: kept.content)
            _title = State(initialValue: kept.title)
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let pad {
                // The conversation's column: the page reads as a task's does, not as a sheet across the window. The
                // pad's scroll view takes the pane, its column inside it, so its bar is at the pane's edge.
                header(pad).centredColumn(760)
                PadDocument(
                    text: $text,
                    scrollToLine: Binding(
                        get: { scrollTo.flatMap { slug in pad.sections.first { $0.slug == slug }?.line } },
                        set: { if $0 == nil { scrollTo = nil } }),
                    sectionLink: { line in
                        pad.sections.last { $0.line <= line }.map { section in
                            (PadLinks.section(pad.id, section.slug), "\(pad.title) › \(section.title)")
                        }
                    }, padLink: (pad.link, pad.title), title: pad.title
                )
                .onChange(of: text) { _, now in if now != saved { scheduleSave() } }
            } else if missing {
                EmptyState(title: "No such scratchpad")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        // Over the foot of the pane, taking no room: shown while the user types, it moved the line being written.
        .overlay(alignment: .bottom) {
            if let conflict {
                FloatingBanner {
                    Banner(message: "Changed elsewhere while you were typing.") {
                        DialogButton(title: "Keep mine", size: .compact) { Task { await write(force: true) } }
                        DialogButton(title: "Take theirs", size: .compact) {
                            Task {
                                self.conflict = nil; await load()
                            }
                        }
                    }
                    .tip(conflict)
                }
            }
        }
        .task {
            if pad == nil { await load() } else { await refresh() }
            scrollTo = navigation.padSection
            navigation.padSection = nil
        }
        // Someone else's change (an agent's, through zerod) as it happens; one made outside Zero within half a minute.
        .task(id: workspace.padsVersion) {
            await refresh()
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(30))
                await refresh()
            }
        }
        .onChange(of: navigation.padSection) { _, section in
            if let section { scrollTo = section; navigation.padSection = nil }
        }
        .onDisappear { flush() }
    }

    @State private var linkAnchor = CGRect.zero

    private func links(_ pad: Pad) -> [[MenuItem]] {
        [
            [MenuItem("Copy Markdown link", "copy") { PadLinks.copy(pad.link, title: pad.title, markdown: true) }],
            pad.sections.isEmpty
                ? []
                : [
                    MenuItem(
                        "Link to a section", "link",
                        children: pad.sections.map { section in
                            MenuItem(String(repeating: "   ", count: max(0, section.level - 1)) + section.title) {
                                PadLinks.copy(
                                    PadLinks.section(pad.id, section.slug), title: "\(pad.title) › \(section.title)", markdown: true)
                            }
                        })
                ],
        ]
    }

    private func header(_ pad: Pad) -> some View {
        VStack(alignment: .leading, spacing: PageTitle.gap) {
            // The action centred on the title's first line, however many it takes, 12 pt from it at the least, as a
            // loop's and a Later note's.
            HStack(alignment: .top, spacing: 12) {
                titleField.frame(maxWidth: .infinity, alignment: .leading).layoutPriority(1)
                linkButtons(pad).fixedSize().frame(height: PageTitle.lineHeight)
            }
            // One line: the folder gives way in its middle, the time always shows.
            // A pad at the top shows the time alone: "Scratchpads" is the column's title beside it.
            HStack(spacing: 0) {
                if !pad.folder.isEmpty { Text(pad.folder).lineLimit(1).truncationMode(.middle).cutTip(pad.folder) }
                WhenText(date: Date(timeIntervalSince1970: TimeInterval(pad.updated))) {
                    (pad.folder.isEmpty ? "Edited " : " · Edited ") + $0
                }
                .lineLimit(1).fixedSize()
            }
            .font(PageTitle.subtitle).foregroundStyle(.secondary).frame(height: PageTitle.subtitleHeight)
        }
        // Straight on to the formatting bar's row: its own padding is the gap.
        .padding(.top, PageTitle.top)
    }

    @State private var editingTitle = false
    @FocusState private var titleFocused: Bool

    /// The title cut short to fit; a click makes it a field to rename the pad in.
    @ViewBuilder private var titleField: some View {
        if editingTitle {
            // At most the title's 2 lines, so a click doesn't change its height. A title is one line of words: a
            // newline typed or pasted becomes a space.
            let oneLine = Binding {
                title
            } set: {
                title = $0.replacingOccurrences(of: "\n", with: " ")
            }
            PromptField(prompt: "Untitled", text: oneLine, font: PageTitle.font, axis: .vertical).lineLimit(1...2)
                .focused($titleFocused)
                .onAppear { titleFocused = true }
                .onSubmit { titleFocused = false }
                .onChange(of: titleFocused) { _, now in
                    if !now { editingTitle = false; rename() }
                }
        } else {
            PageTitle(text: title.isEmpty ? "Untitled" : title)
                .foregroundStyle(title.isEmpty ? .tertiary : .primary)
                .contentShape(Rectangle())
                .onTapGesture { editingTitle = true }
                .pointerStyle(.horizontalText)
        }
    }

    /// Copy link and the chevron with the Markdown and section links: one control.
    private func linkButtons(_ pad: Pad) -> some View {
        HStack(spacing: 0) {
            GhostButton(title: "Copy link", icon: "link") { PadLinks.copy(pad.link, title: pad.title) }
                .tip("Copy this pad's link")
            // A Markdown link, and each section's, in Zero's menu under the chevron (its right edge on the chevron's).
            let open = {
                let width = SelectorView.width(.menu)
                WorkspaceSelector.shared.toggle(
                    "pad-links", kind: .menu,
                    anchor: CGRect(x: linkAnchor.maxX - width, y: linkAnchor.minY, width: width, height: linkAnchor.height)
                ) { ZeroContextMenu.sections(links(pad)) }
            }
            Button(action: unlessClicked(open)) {
                NucleoIcon("chevron-down", size: 10).frame(width: 26, height: 26)
            }
            .buttonStyle(Hovering(selected: WorkspaceSelector.shared.open == "pad-links", radius: 13)).foregroundStyle(.secondary)
            .opensOnPress(open)
            .onGeometryChange(for: CGRect.self) {
                $0.frame(in: .global)
            } action: {
                linkAnchor = $0
            }
            .tip("A Markdown link, or a section's")
        }
    }

    private func load() async {
        guard let fresh = await workspace.readPad(id) else { missing = true; return }
        pad = fresh
        title = fresh.title
        saved = fresh.content
        text = fresh.content
    }

    /// Someone else's change, taken when nothing here is unsaved.
    private func refresh() async {
        guard let fresh = await workspace.readPad(id), fresh.revision != pad?.revision else { return }
        if text == saved && save == nil {
            pad = fresh
            saved = fresh.content
            text = fresh.content
            if title == pad?.title || title.isEmpty { title = fresh.title }
        } else {
            pad?.sections = fresh.sections
        }
    }

    private func scheduleSave() {
        save?.cancel()
        save = Task {
            try? await Task.sleep(for: .milliseconds(600))
            guard !Task.isCancelled else { return }
            await write(force: false)
        }
    }

    /// Saves now what's waiting to be saved, as the page goes.
    private func flush() {
        guard save != nil, text != saved else { return }
        save?.cancel()
        let (id, content, revision, workspace) = (id, text, pad?.revision, workspace)
        Task { _ = try? await workspace.writePad(id, content: content, revision: revision) }
    }

    private func write(force: Bool) async {
        let content = text
        do {
            let written = try await workspace.writePad(id, content: content, revision: force ? nil : pad?.revision)
            pad = written
            saved = content
            conflict = nil
        } catch {
            conflict = error.localizedDescription
        }
        save = nil
    }

    private func rename() {
        let name = title.trimmingCharacters(in: .whitespaces)
        guard let pad, !name.isEmpty, name != pad.title else { title = pad?.title ?? title; return }
        Task {
            if let renamed = await workspace.renamePad(id, to: name) {
                self.pad?.title = renamed.title; title = renamed.title
            } else {
                title = pad.title
            }
        }
    }
}

/// A banner floated over the foot of a document page (a pad's conflict, a loop's error): in the page's column, 16 pt up,
/// lifted off the text under it.
struct FloatingBanner<Content: View>: View {
    @ViewBuilder let content: () -> Content
    var body: some View {
        content()
            .compositingGroup()
            .shadow(color: .black.opacity(0.12), radius: 10, y: 3)
            .centredColumn(760)
            .padding(.bottom, 16)
            .transition(Motion.transition(.opacity))
    }
}

/// A menu item that copies a Markdown link (a pad's text menu: the pad's, a section's).
final class LinkItem: NSMenuItem {
    let link: String, label: String
    init(title: String, link: String, label: String) {
        self.link = link
        self.label = label
        super.init(title: title, action: #selector(copyLink), keyEquivalent: "")
        target = self
    }
    required init(coder: NSCoder) { fatalError() }
    @objc func copyLink() { PadLinks.copy(link, title: label, markdown: true) }
}

extension NSAttributedString.Key {
    /// A Markdown mark (a heading's #, bold's **, code's backticks, a link's address): a scratchpad hides it away from
    /// the line being written.
    static let zeroMark = NSAttributedString.Key("zeroMark")
    /// A mark hidden now: its glyphs aren't drawn and take no room (PadTextField's layout manager).
    static let zeroHidden = NSAttributedString.Key("zeroHidden")
    /// A mark drawn as a glyph away from the line being written ("bullet", "box", "ticked"): its text kept, in clear ink,
    /// so it keeps its room and a click on a box still finds it.
    static let zeroGlyph = NSAttributedString.Key("zeroGlyph")
    /// A `zeroGlyph` drawn now (PadTextField's view draws it).
    static let zeroDrawn = NSAttributedString.Key("zeroDrawn")
    /// A line that folds to this height while its marks are hidden: a code fence, the title's heading.
    static let zeroCollapse = NSAttributedString.Key("zeroCollapse")
    /// A code block's language, on its opening fence: shown at the panel's corner while the fence is hidden.
    static let zeroCodeLanguage = NSAttributedString.Key("zeroCodeLanguage")
}

/// How Markdown is shown: the text stays as typed, its marks dimmed, its meaning styled.
enum MarkdownStyle {
    static let body = NSFont.systemFont(ofSize: 14)
    /// In a box of its own (Later's note): 13 pt, as every dialog field.
    static let boxedBody = NSFont.systemFont(ofSize: 13)
    static let mono = NSFont.monospacedSystemFont(ofSize: 12.5, weight: .regular)
    static let paragraph: NSParagraphStyle = {
        let style = NSMutableParagraphStyle()
        // Room between lines as spacing, not a line-height multiple: with the multiple, a click landed a line or so
        // below where it was made (the view's hit-testing and its drawing disagreed on where lines sit).
        style.lineSpacing = 5
        style.paragraphSpacing = 2
        return style
    }()
    static let base: [NSAttributedString.Key: Any] = [.font: body, .foregroundColor: NSColor.labelColor, .paragraphStyle: paragraph]
    /// A code block's lines, inset from the panel drawn behind them (RichLayoutManager reads the indent).
    static let codeParagraph: NSParagraphStyle = {
        let style = NSMutableParagraphStyle()
        style.lineSpacing = 3
        style.firstLineHeadIndent = 12
        style.headIndent = 12
        style.tailIndent = -12
        return style
    }()
    /// A heading: well clear of what's above it, close to its own text.
    static let headingParagraph: NSParagraphStyle = {
        let style = paragraph.mutableCopy() as! NSMutableParagraphStyle
        style.paragraphSpacingBefore = 16
        style.paragraphSpacing = 4
        return style
    }()
    /// A heading on the document's first shown line: nothing above it to keep clear of.
    static let firstHeadingParagraph: NSParagraphStyle = {
        let style = headingParagraph.mutableCopy() as! NSMutableParagraphStyle
        style.paragraphSpacingBefore = 0
        return style
    }()
    /// The empty line under a heading, 4 pt, so the heading sits with its text.
    static let gapParagraph: NSParagraphStyle = {
        let style = NSMutableParagraphStyle()
        style.minimumLineHeight = 4
        style.maximumLineHeight = 4
        return style
    }()
    /// How tall a code fence's line is while it's hidden: with the panel's reach, 12 pt round the code, as at its sides.
    static let fenceHeight: CGFloat = 4
    /// A quote's lines, beside the bar drawn at their left.
    static let quoteParagraph: NSParagraphStyle = {
        let style = paragraph.mutableCopy() as! NSMutableParagraphStyle
        style.firstLineHeadIndent = 14
        style.headIndent = 14
        return style
    }()

    private static func regex(_ pattern: String, _ options: NSRegularExpression.Options = [.anchorsMatchLines]) -> NSRegularExpression {
        try! NSRegularExpression(pattern: pattern, options: options)
    }
    private static let fence = regex("^(```|~~~)[^\\n]*\\n[\\s\\S]*?(^(```|~~~)[ \\t]*$|\\z)")
    private static let heading = regex("^(#{1,6})[ \\t]+.*$")
    private static let bold = regex("(\\*\\*|__)(?=\\S)(.+?)(?<=\\S)\\1")
    private static let italic = regex("(?<![*_\\w])([*_])(?=\\S)([^*_\\n]+?)(?<=\\S)\\1(?![*_\\w])")
    private static let strike = regex("~~(?=\\S)(.+?)(?<=\\S)~~")
    private static let code = regex("`[^`\\n]+`")
    private static let link = regex("\\[([^\\]\\n]+)\\]\\(([^)\\s]+)\\)")
    private static let bare = regex("(?<![(<\\[])\\b(zero|https?)://[^\\s)>\\]]+")
    private static let marker = regex("^[ \\t]*([-*+]|\\d+[.)])[ \\t]+(\\[[ xX]\\][ \\t]+)?")
    private static let mention = regex("(?<![\\w@/.])@([a-z0-9](?:[a-z0-9-]*[a-z0-9])?)")
    private static let quote = regex("^>[^\\n]*")
    private static let rule = regex("^(-{3,}|\\*{3,})[ \\t]*$")

    /// `title`: the page's header shows it, so a first line "# <title>" (and the empty lines after it) folds away
    /// while the caret isn't on it.
    /// `atStart`: the text is the document's first, so a heading on its first shown line has no room above it.
    /// `loops`: the loops' names, an @name of one shown as a token is in a message.
    /// `body`: the words' font, `boxedBody` in a box of its own.
    static func apply(
        to storage: NSTextStorage, title: String? = nil, atStart: Bool = true, loops: Set<String> = [], body: NSFont = MarkdownStyle.body
    ) {
        let text = storage.string
        let nsText = text as NSString
        let whole = NSRange(location: 0, length: nsText.length)
        storage.setAttributes(base.merging([.font: body]) { $1 }, range: whole)
        let folded = foldedTitle(nsText, title)
        let firstShown = atStart ? NSMaxRange(folded ?? NSRange(location: 0, length: 0)) : -1
        let dim = NSColor.tertiaryLabelColor
        var fenced: [NSRange] = []
        for match in fence.matches(in: text, range: whole) {
            fenced.append(match.range)
            // A panel behind it (RichLayoutManager), its text inset from the panel's edges; the fences dimmed, and
            // folded away off the line being written (each its own mark, so one shown doesn't show the other).
            storage.addAttributes(
                [.font: mono, .foregroundColor: NSColor.labelColor, .zeroCodeBlock: true, .paragraphStyle: codeParagraph],
                range: match.range)
            let open = nsText.lineRange(for: NSRange(location: match.range.location, length: 0))
            let close = nsText.lineRange(for: NSRange(location: max(match.range.location, NSMaxRange(match.range) - 1), length: 0))
            // Not closed yet (it runs to the end): its last line is code, not a fence.
            let closed = match.range(at: 2).location != NSNotFound && match.range(at: 2).length > 0 && close.location != open.location
            for line in closed ? [open, close] : [open] {
                storage.addAttributes(
                    [.foregroundColor: dim, .zeroMark: line.location, .zeroCollapse: fenceHeight], range: line)
            }
            let language = nsText.substring(with: open).trimmingCharacters(
                in: CharacterSet(charactersIn: "`~").union(.whitespacesAndNewlines))
            if !language.isEmpty, closed {
                storage.addAttribute(.zeroCodeLanguage, value: language, range: NSRange(location: open.location, length: 1))
            }
        }
        let outside = { (range: NSRange) in !fenced.contains { NSIntersectionRange($0, range).length > 0 } }
        for match in heading.matches(in: text, range: whole) where outside(match.range) {
            let level = match.range(at: 1).length
            // Under the page's 26 pt semibold title: lighter than it, so a document's H1 never reads as a second title.
            let size: CGFloat = [22, 18, 16, 15, 14, 14][level - 1]
            let line = nsText.lineRange(for: match.range)
            storage.addAttributes(
                [
                    .font: NSFont.systemFont(ofSize: size, weight: .semibold),
                    .paragraphStyle: line.location == firstShown ? firstHeadingParagraph : headingParagraph,
                ],
                range: line)
            storage.addAttribute(.foregroundColor, value: dim, range: match.range(at: 1))
            storage.addAttribute(
                .zeroMark, value: true,
                range: NSRange(location: match.range.location, length: min(match.range(at: 1).length + 1, match.range.length)))
            // An empty line under it is a 4 pt gap: the heading groups with what it heads.
            if NSMaxRange(line) < nsText.length, nsText.character(at: NSMaxRange(line)) == 10 {
                storage.addAttribute(.paragraphStyle, value: gapParagraph, range: NSRange(location: NSMaxRange(line), length: 1))
            }
            // An empty line over it too: its own 16 pt is the room above, and the line on top of it doubled that.
            let above = line.location - 1
            if above >= 0, nsText.character(at: above) == 10, above == 0 || nsText.character(at: above - 1) == 10 {
                storage.addAttribute(.paragraphStyle, value: gapParagraph, range: NSRange(location: above, length: 1))
            }
        }
        if let folded { storage.addAttributes([.zeroMark: -1, .zeroCollapse: CGFloat(0)], range: folded) }
        for match in bold.matches(in: text, range: whole) where outside(match.range) {
            let font = (storage.attribute(.font, at: match.range.location, effectiveRange: nil) as? NSFont) ?? body
            storage.addAttribute(.font, value: NSFontManager.shared.convert(font, toHaveTrait: .boldFontMask), range: match.range)
            for mark in [NSRange(location: match.range.location, length: 2), NSRange(location: NSMaxRange(match.range) - 2, length: 2)] {
                storage.addAttributes([.foregroundColor: dim, .zeroMark: true], range: mark)
            }
        }
        for match in italic.matches(in: text, range: whole) where outside(match.range) {
            let font = (storage.attribute(.font, at: match.range.location, effectiveRange: nil) as? NSFont) ?? body
            storage.addAttribute(.font, value: NSFontManager.shared.convert(font, toHaveTrait: .italicFontMask), range: match.range)
            for mark in [NSRange(location: match.range.location, length: 1), NSRange(location: NSMaxRange(match.range) - 1, length: 1)] {
                storage.addAttributes([.foregroundColor: dim, .zeroMark: true], range: mark)
            }
        }
        for match in strike.matches(in: text, range: whole) where outside(match.range) {
            storage.addAttribute(.strikethroughStyle, value: NSUnderlineStyle.single.rawValue, range: match.range(at: 1))
            for mark in [NSRange(location: match.range.location, length: 2), NSRange(location: NSMaxRange(match.range) - 2, length: 2)] {
                storage.addAttributes([.foregroundColor: dim, .zeroMark: true], range: mark)
            }
        }
        for match in code.matches(in: text, range: whole) where outside(match.range) {
            // A pill around the code, its backticks dimmed outside it.
            storage.addAttribute(.font, value: mono, range: match.range)
            storage.addAttribute(.zeroCode, value: true, range: NSRange(location: match.range.location + 1, length: match.range.length - 2))
            storage.addAttributes([.foregroundColor: dim, .zeroMark: true], range: NSRange(location: match.range.location, length: 1))
            storage.addAttributes(
                [.foregroundColor: dim, .zeroMark: true], range: NSRange(location: NSMaxRange(match.range) - 1, length: 1))
        }
        for match in marker.matches(in: text, range: whole) where outside(match.range) {
            storage.addAttribute(.foregroundColor, value: NSColor.secondaryLabelColor, range: match.range)
            let bullet = match.range(at: 1)
            let box = match.range(at: 2)
            let isBullet = "-*+".contains(nsText.substring(with: bullet))
            if box.location != NSNotFound {
                // A checklist's item: its box drawn as one, the bullet before it folded away, a ticked one's words quiet.
                let ticked = nsText.substring(with: NSRange(location: box.location + 1, length: 1)).lowercased() == "x"
                evenBox(storage, at: box.location, body: body)
                storage.addAttribute(
                    .zeroGlyph, value: ticked ? "ticked" : "box", range: NSRange(location: box.location, length: 3))
                if isBullet {
                    storage.addAttribute(
                        .zeroMark, value: true, range: NSRange(location: bullet.location, length: box.location - bullet.location))
                }
                if ticked {
                    let line = nsText.lineRange(for: match.range)
                    storage.addAttribute(
                        .foregroundColor, value: NSColor.tertiaryLabelColor,
                        range: NSRange(location: NSMaxRange(match.range), length: max(0, NSMaxRange(line) - NSMaxRange(match.range))))
                }
            } else {
                if isBullet { storage.addAttribute(.zeroGlyph, value: "bullet", range: bullet) }
                evenMarker(storage, NSRange(location: bullet.location, length: NSMaxRange(match.range) - bullet.location), body: body)
            }
        }
        for match in mention.matches(in: text, range: whole) where outside(match.range) {
            guard loops.contains(nsText.substring(with: match.range(at: 1))),
                storage.attribute(.zeroCode, at: match.range.location, effectiveRange: nil) == nil,
                storage.attribute(.zeroMark, at: match.range.location, effectiveRange: nil) == nil
            else { continue }
            // The token's ink, no fill: the line's height and the caret stay as they are.
            storage.addAttribute(.foregroundColor, value: Theme.tokenText, range: match.range)
            if let font = storage.attribute(.font, at: match.range.location, effectiveRange: nil) as? NSFont, font == body {
                storage.addAttribute(.font, value: NSFont.systemFont(ofSize: body.pointSize, weight: .medium), range: match.range)
            }
        }
        for match in quote.matches(in: text, range: whole) where outside(match.range) {
            storage.addAttributes(
                [.foregroundColor: NSColor.secondaryLabelColor, .zeroQuote: true, .paragraphStyle: quoteParagraph], range: match.range)
            let marker = (text as NSString).substring(with: match.range).prefix { $0 == ">" || $0 == " " }.count
            storage.addAttributes([.foregroundColor: dim, .zeroMark: true], range: NSRange(location: match.range.location, length: marker))
        }
        for match in rule.matches(in: text, range: whole) where outside(match.range) {
            storage.addAttributes([.foregroundColor: NSColor.clear, .zeroRule: true], range: match.range)
        }
        for match in link.matches(in: text, range: whole) where outside(match.range) {
            let target = (text as NSString).substring(with: match.range(at: 2))
            if let url = URL(string: target) {
                storage.addAttribute(.link, value: url, range: match.range(at: 1))
                medium(storage, match.range(at: 1), body: body)
            }
            storage.addAttributes(
                [.foregroundColor: dim, .zeroMark: true],
                range: NSRange(location: match.range(at: 1).location + match.range(at: 1).length, length: match.range(at: 2).length + 3))
            storage.addAttributes([.foregroundColor: dim, .zeroMark: true], range: NSRange(location: match.range.location, length: 1))
        }
        for match in bare.matches(in: text, range: whole) where outside(match.range) {
            if let url = URL(string: (text as NSString).substring(with: match.range)) {
                storage.addAttribute(.link, value: url, range: match.range)
                medium(storage, match.range, body: body)
            }
        }
        directed(storage, skipping: fenced)
        // Each character a font that has it (Arabic, Chinese, emoji): the styles above set the system font on all.
        storage.fixAttributes(in: whole)
    }

    /// The first line "# <title>" and the empty lines after it, when the page's header shows that title.
    private static func foldedTitle(_ text: NSString, _ title: String?) -> NSRange? {
        guard let title, !title.isEmpty, text.length > 0 else { return nil }
        let first = text.lineRange(for: NSRange(location: 0, length: 0))
        let words = text.substring(with: first).trimmingCharacters(in: .whitespacesAndNewlines)
        guard words == "# " + title.trimmingCharacters(in: .whitespaces) else { return nil }
        var end = NSMaxRange(first)
        while end < text.length, text.character(at: end) == 10 { end += 1 }
        return NSRange(location: 0, length: end)
    }

    /// A bullet's or a number's marker and its space as wide as a checklist's box and its space, so the words of every
    /// kind of list start at one x; a number's digits at one width (2 isn't narrower than 1).
    private static func evenMarker(_ storage: NSTextStorage, _ range: NSRange, body: NSFont) {
        guard range.length > 0 else { return }
        let digits = NSFont.monospacedDigitSystemFont(ofSize: body.pointSize, weight: .regular)
        storage.addAttribute(.font, value: digits, range: range)
        let width = { (words: String, font: NSFont) in NSAttributedString(string: words, attributes: [.font: font]).size().width }
        let box = max(width("[ ]", body), width("[x]", body), width("[X]", body)) + width(" ", body)
        let own = width((storage.string as NSString).substring(with: range), digits)
        storage.addAttribute(.kern, value: max(0, box - own), range: NSRange(location: NSMaxRange(range) - 1, length: 1))
    }

    /// Every box ("[ ]", "[x]") as wide as the widest, its middle letter kerned: drawn over, a ticked item's words
    /// started further right than an unticked one's.
    private static func evenBox(_ storage: NSTextStorage, at location: Int, body: NSFont) {
        let font = storage.attribute(.font, at: location, effectiveRange: nil) as? NSFont ?? body
        let width = { (box: String) in NSAttributedString(string: box, attributes: [.font: font]).size().width }
        let own = width((storage.string as NSString).substring(with: NSRange(location: location, length: 3)))
        let widest = max(width("[ ]"), width("[x]"), width("[X]"))
        storage.addAttribute(.kern, value: widest - own, range: NSRange(location: location + 1, length: 1))
    }

    /// Each line set the way it runs, by its first strong letter, as messages are (RichText's `directed`): an Arabic
    /// paragraph from the right. A code block keeps its lines as written.
    private static func directed(_ storage: NSTextStorage, skipping fenced: [NSRange]) {
        let text = storage.string as NSString
        var at = 0
        while at < text.length {
            let line = text.paragraphRange(for: NSRange(location: at, length: 0))
            at = NSMaxRange(line)
            guard Bidi.rightToLeft(text.substring(with: line)), !fenced.contains(where: { NSIntersectionRange($0, line).length > 0 })
            else { continue }
            storage.enumerateAttribute(.paragraphStyle, in: line) { value, range, _ in
                let turned = (value as? NSParagraphStyle)?.mutableCopy() as? NSMutableParagraphStyle ?? NSMutableParagraphStyle()
                turned.alignment = .right
                turned.baseWritingDirection = .rightToLeft
                storage.addAttribute(.paragraphStyle, value: turned, range: range)
            }
        }
    }

    /// A link in body text reads at medium weight (links in prose: the text's colour, medium, underlined).
    private static func medium(_ storage: NSTextStorage, _ range: NSRange, body: NSFont) {
        guard let font = storage.attribute(.font, at: range.location, effectiveRange: nil) as? NSFont, font == body else { return }
        storage.addAttribute(.font, value: NSFont.systemFont(ofSize: body.pointSize, weight: .medium), range: range)
    }
}

/// One line of text, the whole of it in a tip only when it's cut: a tip on every row of a long list showed at once from
/// row to row, cut or not.
struct CutText: View {
    let text: String
    /// More than the line says (a title's other lines): in the tip whether or not the line is cut.
    var whole: String? = nil

    var body: some View { Text(text).lineLimit(1).cutTip(text, whole: whole) }
}

extension View {
    /// A tip on `text` set in a line or a few: the whole of it, or `whole`, only when it's cut or `whole` says more. Its
    /// font set after this, so the measure and the text are set alike.
    func cutTip(_ text: String, whole: String? = nil) -> some View { modifier(CutTip(text: text, whole: whole ?? text)) }
}

private struct CutTip: ViewModifier {
    let text: String
    let whole: String
    @State private var full: CGFloat = 0
    @State private var shown = CGSize.zero

    /// The text laid out whole at the shown width (1 pt over, so a line that just fits doesn't wrap), against the shown
    /// height: cut when it needs more lines than the shown ones, whatever their limit (a page title has two).
    func body(content: Content) -> some View {
        content
            .onGeometryChange(for: CGSize.self) {
                $0.size
            } action: {
                shown = $0
            }
            .background(alignment: .topLeading) {
                Text(text).fixedSize(horizontal: false, vertical: true).frame(width: shown.width + 1, alignment: .topLeading)
                    .hidden()
                    .onGeometryChange(for: CGFloat.self) {
                        $0.size.height
                    } action: {
                        full = $0
                    }
            }
            .tip(full > shown.height + 0.5 || whole != text ? whole : "")
    }
}

/// A small heading over a group of properties: the details pane's section heading, primary and semibold.
struct GroupLabel: View {
    let text: String
    var body: some View { Text(text).font(.system(size: 12, weight: .semibold)) }
}

/// Where a column list's rows sit (Scratchpads', Loops', Later's, the tasks sidebar's), and where it's scrolled: read
/// only by its reveal, so a scroll doesn't redraw the list.
final class ColumnRows {
    var frames: [String: CGRect] = [:]
    var scroll: ScrollGeometry?
    /// The row last brought into view (or found in view): the open one. Not `open` as the page leaves: navigating
    /// away drops the pad's place, so the page's last look opens its first pad.
    var settled: String?

    /// `id`'s row scrolled into view through the list's one position (ThinScrollbars binds it; a ScrollViewReader's
    /// scroll beside it moved nothing), clear of the fades at the ends, by as little as that takes: nothing when it's
    /// there. Not at once: ThinScrollbars puts a list's remembered place back on the next turn, and a scroll to the row
    /// made before that replaced it, so every return to a page moved a list whose open row was in view. Again once
    /// what opens around it (folders, a lead's workers) has its place.
    func reveal(_ id: String, position: Binding<ScrollPosition>, top: CGFloat, bottom: CGFloat) {
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { self.bring(id, position: position, top: top, bottom: bottom) }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { self.bring(id, position: position, top: top, bottom: bottom) }
    }

    /// Brought only to an edge, the row sat under a fade (or the list's inset, a footer over it), dimmed as a row that
    /// runs on past it; one clear of them stays where it is. A row with no place yet is scrolled to by its id.
    private func bring(_ id: String, position: Binding<ScrollPosition>, top: CGFloat, bottom: CGFloat) {
        guard let g = scroll, let row = frames[id] else {
            position.wrappedValue.scrollTo(id: id)
            return
        }
        settled = id
        // The scroll view's space starts under its top inset (a list's margin): a list's first row at rest is at 0
        // there, 12 pt down on screen. On screen, so the fades' edges are where they're drawn.
        let minY = row.minY + g.contentInsets.top
        let maxY = row.maxY + g.contentInsets.top
        let high = max(g.contentInsets.top, top)
        let low = g.containerSize.height - max(g.contentInsets.bottom, bottom)
        let by: CGFloat = maxY > low ? maxY - low : minY < high ? minY - high : 0
        guard abs(by) > 0.5 else { return }
        // ScrollPosition's point is from the content's top; the offset has the top inset in it.
        let to = g.contentOffset.y + g.contentInsets.top + by
        // Up to a row that's clear at the list's top: the top, not a stop just short of it with the heading scrolled
        // away (the sidebar sat 52 pt down after a re-sort put the open task second).
        let atTop: CGFloat = minY + g.contentOffset.y + g.contentInsets.top
        let clearAtTop = atTop >= high && atTop + row.height <= low
        let y: CGFloat = by < 0 && clearAtTop ? 0 : max(0, to)
        position.wrappedValue.scrollTo(y: y)
    }
}

extension View {
    /// On a column list's row: where it sits in the list's visible rect.
    func columnRow(_ id: String, in rows: ColumnRows) -> some View {
        onGeometryChange(for: CGRect.self) {
            $0.frame(in: .scrollView)
        } action: { [rows] in
            rows.frames[id] = $0
        }
        // A row gone (its folder closed, its lead folded) has no place: a stale one moved the list for a row not shown.
        .onDisappear { [rows] in rows.frames[id] = nil }
    }

    /// On a column list's scroll view, after its `thinScrollbar(position:)`: as the tasks sidebar, its rows fade out at
    /// its top and foot, it keeps room for the fades at its ends, and the open row is brought into view clear of them.
    /// `remember`: the list's `thinScrollbar` name. Coming back to the page with the same row open keeps the place the
    /// list was left at, the row in view or not.
    func columnList(open: String?, rows: ColumnRows, position: Binding<ScrollPosition>, remember: String? = nil) -> some View {
        modifier(ColumnList(open: open, rows: rows, position: position, remember: remember))
    }
}

private struct ColumnList: ViewModifier {
    let open: String?
    let rows: ColumnRows
    @Binding var position: ScrollPosition
    let remember: String?
    static let fade: CGFloat = 12
    /// The row open when each list was last left (its `settled`), by the list's name. Back on the page with that row
    /// still open, the list stays where it was left (ThinScrollbars puts it back): a reveal on return moved a list the
    /// user had scrolled away from its open row (153 to 194, the row brought up from below).
    @MainActor static var left: [String: String] = [:]
    @State private var revealed = false

    func body(content: Content) -> some View {
        content
            .contentMargins(.vertical, Self.fade, for: .scrollContent)
            .onScrollGeometryChange(for: ScrollGeometry.self, of: { $0 }) { [rows] _, now in rows.scroll = now }
            .onChange(of: open, initial: true) { reveal() }
            .onDisappear { [rows] in if let remember { Self.left[remember] = rows.settled } }
            .softEdges(top: Self.fade, bottom: Self.fade)
    }

    private func reveal() {
        guard let open else { return }
        defer { revealed = true }
        if !revealed, let remember, Self.left[remember] == open {
            rows.settled = open
            return
        }
        rows.reveal(open, position: $position, top: Self.fade, bottom: Self.fade)
    }
}

extension PageTitle {
    /// One line of the title's font (26 pt semibold), from the font itself: a page's action is centred on the title's
    /// first line in this much room, on a pad, a loop and a Later note.
    static let lineHeight: CGFloat = {
        let font = NSFont.systemFont(ofSize: 26, weight: .semibold)
        return ceil(font.ascender - font.descender + font.leading)
    }()
}

/// "Delete “Title” forever?", in Zero's dialog.
private struct PurgePadSheet: View {
    let title: String
    let confirm: () -> Void
    @Environment(\.closeDialog) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            // A confirm names its item on two lines at most, cut at the end: a long name never grows the dialog.
            DialogTitle(text: "Delete “\(title)” forever?", detail: "It can't be put back.", lines: 2)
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

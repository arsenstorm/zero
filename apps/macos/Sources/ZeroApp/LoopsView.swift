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
    @State private var naming = false
    @State private var search = ""

    private var shown: String? { if case .loop(let name) = navigation.place { name } else { nil } }

    var body: some View {
        HStack(spacing: 0) {
            SidebarColumn(title: "Loops", back: { navigation.place = navigation.homePlace }, compose: ("New loop", { naming = true })) {
                ListSearch(text: $search).padding(.bottom, 6)
                ScrollView {
                    VStack(alignment: .leading, spacing: 1) {
                        ForEach(found) { loop in
                            Button {
                                navigation.place = .loop(loop.name)
                            } label: {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text("@" + loop.name).font(.system(size: 13)).lineLimit(1)
                                    if !loop.description.isEmpty {
                                        Text(loop.description).font(.system(size: 12)).foregroundStyle(.secondary).lineLimit(1)
                                    }
                                }
                                .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 10).frame(
                                    height: loop.description.isEmpty ? 30 : 42)
                            }
                            .buttonStyle(Hovering(selected: shown == loop.name))
                            .zeroContextMenu("loop-\(loop.name)") {
                                [
                                    [
                                        MenuItem("Copy name", "copy") {
                                            NSPasteboard.general.clearContents();
                                            NSPasteboard.general.setString("@" + loop.name, forType: .string)
                                        }
                                    ],
                                    [
                                        MenuItem("Delete", "trash") {
                                            Task {
                                                await workspace.deleteLoop(loop.name); if shown == loop.name { navigation.place = .loops }
                                            }
                                        }
                                    ],
                                ]
                            }
                        }
                    }
                    .padding(.bottom, 8)
                }
                .thinScrollbar(outset: 10, remember: "sidebar.loops")
                .scrollIndicators(.never)
            }
            Rectangle().fill(Theme.stroke).frame(width: 1)
            Group {
                if let shown {
                    LoopEditor(workspace: workspace, navigation: navigation, name: shown).id(shown)
                } else {
                    if workspace.loopsHere.isEmpty {
                        EmptyState(
                            title: "No loops yet",
                            detail: "A loop is an instruction an agent follows when a message names it as @name.",
                            icon: "animation-repeat", action: ("New loop…", { naming = true }))
                    } else {
                        EmptyState(title: "No loop open", icon: "animation-repeat")
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity).background(Theme.card)
        }
        .task(id: workspace.loopsVersion) { await workspace.loadLoops() }
        .zeroDialog(isPresented: $naming) {
            NewLoopSheet(workspace: workspace) { navigation.place = .loop($0) }
        }
    }

    /// The loops the search finds, by name or description.
    private var found: [ZerodLink.Loop] {
        let query = search.trimmingCharacters(in: .whitespaces).lowercased()
        guard !query.isEmpty else { return workspace.loopsHere }
        return workspace.loopsHere.filter { $0.name.contains(query) || $0.description.lowercased().contains(query) }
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
            TextField("Name", text: $name).textFieldStyle(.dialog).onSubmit(submit).firstField()
            // The name it will have, or why it can't: one line, kept, so the sheet doesn't jump.
            Text(problem ?? refusal ?? (slug.isEmpty ? " " : "@" + slug))
                .font(.system(size: 12)).foregroundStyle(problem != nil || refusal != nil ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary))
                .lineLimit(problem == nil ? 1 : 2).truncationMode(.middle).fixedSize(horizontal: false, vertical: true)
            HStack {
                Spacer()
                DialogButton(title: "Cancel") { dismiss() }
                DialogButton(title: "Create", kind: .primary, enabled: !slug.isEmpty && refusal == nil && !making, action: submit)
            }
        }
        .frame(width: 340)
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
    let name: String
    @State private var loop: ZerodLink.Loop?
    @State private var description = ""
    @State private var text = ""
    @State private var saved = (description: "", text: "")
    @State private var problem: String?
    @State private var save: Task<Void, Never>?
    @State private var missing = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let loop {
                // As a pad's page: the column inside, the editor's scroll view across the pane.
                Group {
                    header(loop)
                    if let problem { banner(problem) }
                }
                .centredColumn(760)
                PadDocument(
                    text: $text, scrollToLine: .constant(nil), sectionLink: { _ in nil }, padLink: ("zero://loop/" + name, "@" + name),
                    linkName: "loop", memory: "loop"
                )
                .onChange(of: text) { _, now in if now != saved.text { scheduleSave() } }
                .onChange(of: description) { _, now in if now != saved.description { scheduleSave() } }
                if !loop.children.isEmpty || !loop.uses.isEmpty { footer(loop).centredColumn(760) }
            } else if missing {
                EmptyState(title: "No such loop", detail: "It may have been deleted.").frame(maxWidth: .infinity).padding(.top, 40)
            }
        }
        .task { await load() }
        .task(id: workspace.loopsVersion) { await refresh() }
        .onDisappear { flush() }
    }

    private func header(_ loop: ZerodLink.Loop) -> some View {
        VStack(alignment: .leading, spacing: PageTitle.gap) {
            HStack(alignment: .center, spacing: 8) {
                PageTitle(text: "@" + loop.name)
                Spacer()
                GhostButton(title: "Copy name", icon: "copy") {
                    NSPasteboard.general.clearContents(); NSPasteboard.general.setString("@" + loop.name, forType: .string)
                }
                .tip("Copy @\(loop.name) to name it in a message")
            }
            TextField("What this loop is for, in a line", text: $description).textFieldStyle(.plain).font(PageTitle.subtitle)
                .foregroundStyle(.secondary)
        }
        .padding(.top, 28).padding(.bottom, 12)
    }

    /// The loops it names, and the sessions that ran it, latest first.
    private func footer(_ loop: ZerodLink.Loop) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            if !loop.children.isEmpty {
                HStack(spacing: 6) {
                    Text("Names").font(.system(size: 12.5)).foregroundStyle(.secondary)
                    ForEach(loop.children, id: \.self) { child in
                        Button("@" + child) { navigation.place = .loop(child) }
                            .buttonStyle(.plain).font(.system(size: 12.5, weight: .medium)).foregroundStyle(Theme.tokenText.asColor)
                            .padding(.horizontal, 6).padding(.vertical, 2).background(
                                Theme.tokenFill.asColor, in: RoundedRectangle(cornerRadius: 5))
                    }
                }
            }
            if !loop.uses.isEmpty {
                Text("Run by").font(.system(size: 12.5)).foregroundStyle(.secondary)
                ForEach(Array(loop.uses.reversed().prefix(12).enumerated()), id: \.offset) { _, use in
                    HStack(spacing: 8) {
                        Button(title(of: use.session)) { navigation.place = .task(use.session) }.buttonStyle(.plain).font(
                            .system(size: 13, weight: .medium))
                        Text(use.role).font(.system(size: 12)).foregroundStyle(.secondary)
                        if let known = state(of: use.session) { StateLabel(state: known) }
                        Spacer(minLength: 0)
                        WhenText(date: Date(timeIntervalSince1970: TimeInterval(use.at) / 1000)).font(.system(size: 12))
                            .foregroundStyle(.tertiary)
                    }
                }
            }
        }
        .padding(.vertical, 16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(alignment: .top) { Rectangle().fill(Theme.stroke).frame(height: 1) }
    }

    private func title(of session: String) -> String {
        if let row = workspace.board.first(where: { $0.session == session }) { return row.task }
        if let conversation = workspace.conversations.first(where: { $0.id == session }) { return Workspace.label(of: conversation) }
        return session
    }

    /// As the board shows it: a session not running shows Offline, not the work it was last at.
    private func state(of session: String) -> BoardRow.State? {
        if let row = workspace.board.first(where: { $0.session == session }) { return BoardView.shown(row.state, online: row.online) }
        return workspace.board.lazy.compactMap { $0.member(session) }.first.map { BoardView.shown($0.state, online: $0.online) }
    }

    private func banner(_ message: String) -> some View {
        HStack(spacing: 10) {
            NucleoIcon("triangle-warning", size: 14).foregroundStyle(Theme.amber.ink)
            Text(message).font(.system(size: 12.5))
            Spacer()
        }
        .padding(.horizontal, 14).padding(.vertical, 8)
        .background(Theme.orangeRow, in: RoundedRectangle(cornerRadius: 8))
        .padding(.bottom, 8)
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

private extension NSColor {
    var asColor: Color { Color(nsColor: self) }
}

import SwiftUI
import ZeroCore

// Workspaces: the user's work split by who it's for (zerod's workspaces.rs). Settings › Workspaces lists them; each
// has a name, a glyph and maybe a colour for its mark in the rail; a task is in the one it was started in or moved to.
// Zero is always there.

struct WorkspacesPage: View {
    let workspace: Workspace?
    /// Add workspace, from the list's heading: its dialog open.
    @Binding var adding: Bool
    /// Settings › MCP servers, from a workspace's form.
    var openServers: () -> Void = {}
    @State private var editing: ZerodLink.Workspace?

    var body: some View {
        if let workspace {
            // Add on the section's heading, as Devices and MCP servers have theirs.
            SettingsSection(
                title: "In the rail",
                accessory: AnyView(GhostButton(title: "Add workspace", icon: "plus", open: adding) { adding = true })
            ) {
                DraggableRows(ids: workspace.workspaces.map(\.id), move: { workspace.reorderWorkspaces($0) }) { id in
                    if let w = workspace.workspaces.first(where: { $0.id == id }) {
                        WorkspaceRow(
                            workspace: w, current: w.id == workspace.current, edit: { editing = w },
                            delete: w.id == "zero" ? nil : { Task { await workspace.deleteWorkspace(w.id) } })
                    }
                }
                .environment(\.cardBleed, 18)
            }
            // Where a search for Workspaces lands.
            .id(Setting.anchor(section: Setting.workspaces.section))
            .task(id: workspace.workspacesVersion) { await workspace.loadWorkspaces() }
            .zeroDialog(item: $editing) { w in
                WorkspaceForm(
                    workspace: w, model: workspace, save: { edited in Task { await workspace.saveWorkspace(edited) } },
                    openServers: openServers)
            }
            .zeroDialog(isPresented: $adding) {
                WorkspaceForm(workspace: ZerodLink.Workspace(name: ""), model: workspace) { made in
                    Task { await workspace.saveWorkspace(made) }
                }
            }
        }
    }
}

private struct WorkspaceRow: View {
    let workspace: ZerodLink.Workspace
    let current: Bool
    let edit: () -> Void
    let delete: (() -> Void)?
    @State private var hovered = false

    var body: some View {
        HStack(spacing: 12) {
            WorkspaceMark(workspace: workspace, size: 15).frame(width: 28)
            HStack(spacing: 8) {
                // One line, whatever the name holds: a row keeps its height.
                Text(workspace.name.replacingOccurrences(of: "\n", with: " ")).font(.system(size: 13, weight: .medium))
                    .lineLimit(1).truncationMode(.tail)
                if current {
                    StatePill(text: "Shown", color: Theme.quiet)
                }
            }
            Spacer(minLength: 8)
            HStack(spacing: 2) {
                Button(action: edit) { NucleoIcon("pen", size: 14).foregroundStyle(.secondary).frame(width: 28, height: 28) }.buttonStyle(
                    Hovering(radius: 7)
                ).tip("Edit")
                if let delete {
                    Button(action: delete) { NucleoIcon("trash", size: 14).foregroundStyle(.secondary).frame(width: 28, height: 28) }
                        .buttonStyle(Hovering(radius: 7)).tip("Delete: its tasks are Zero's again")
                }
            }
            .opacity(hovered ? 1 : 0)
        }
        .padding(.leading, 18).padding(.trailing, 10)
        .contentShape(Rectangle())
        .onHover { hovered = $0 }
        .onTapGesture(count: 2, perform: edit)
    }
}

/// A workspace's glyph: a Nucleo icon by name, or an emoji; Zero's mark when it has none.
struct WorkspaceGlyph: View {
    let glyph: String
    let size: CGFloat
    var stroke: CGFloat? = nil
    /// "glyph" for the filled form, where the icon has one (Zero's mark and an emoji have only theirs).
    var fill = "outline"

    static func isEmoji(_ glyph: String) -> Bool { glyph.unicodeScalars.first?.properties.isEmoji == true && glyph.count <= 2 }

    var body: some View {
        // Zero's mark in the box the icons beside it get, its own shape kept (a hexagon, narrower than it is tall):
        // never stretched to fill it.
        if glyph.isEmpty {
            ZeroMark(small: true).frame(width: size, height: size)
        } else if Self.isEmoji(glyph) {
            Text(glyph).font(.system(size: size - 1))
        } else {
            // An icon no longer bundled (since taken out of the palette) draws the palette's first, not a blank.
            let known = Nucleo.url(glyph) != nil
            NucleoIcon(known ? glyph : WorkspaceForm.icons[0], fill: fill, size: size, stroke: stroke)
        }
    }
}

/// A workspace in the rail: its glyph as the rail's icons are drawn, or, with a colour of its own, the glyph in white
/// on a tile of that colour. One mark either way, so a colour picked (or taken off) crossfades in: the tile from clear,
/// the glyph's tone with it. Selected with no colour, its glyph is the filled one, as the rail's marked items are,
/// crossfading from the outline.
struct WorkspaceMark: View {
    let workspace: ZerodLink.Workspace
    var selected = false
    var size: CGFloat = 17
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let tint = WorkspaceColors.color(workspace.color)
        let filled = selected
        ZStack {
            WorkspaceGlyph(glyph: workspace.glyph, size: size).opacity(filled ? 0 : 1)
            WorkspaceGlyph(glyph: workspace.glyph, size: size, fill: "glyph").opacity(filled ? 1 : 0)
        }
        .foregroundStyle(tint != nil ? Color.white : selected ? Color.primary : Color.secondary)
        .frame(width: size + 13, height: size + 13)
        .background {
            // No colour: a quiet tile, so every mark in the rail is one. In light, Theme.chip is the rail's own grey,
            // so a hairline draws its edge (a white fill would vanish on Settings' white card).
            RoundedRectangle(cornerRadius: 8).fill(tint ?? Theme.chip)
                .overlay(
                    RoundedRectangle(cornerRadius: 8).strokeBorder(Theme.stroke)
                        .opacity(tint == nil && scheme == .light ? 1 : 0)
                )
                // The system gradient's light at the top, as `.gradient` draws it, there only with a colour.
                .overlay(
                    LinearGradient(colors: [.white.opacity(0.18), .clear], startPoint: .top, endPoint: .bottom)
                        .clipShape(RoundedRectangle(cornerRadius: 8)).opacity(tint == nil ? 0 : 1))
        }
        // A fade, not a move: kept under Reduce Motion.
        .animation(.easeOut(duration: 0.15), value: workspace.color)
        .animation(.easeOut(duration: 0.15), value: filled)
    }
}

/// The colours a workspace's mark can take, by the name zerod keeps: the system's, so each suits light and dark.
enum WorkspaceColors {
    static let all: [(name: String, color: Color)] = [
        ("red", .red), ("orange", .orange), ("yellow", .yellow), ("green", .green), ("teal", .teal), ("blue", .blue),
        ("indigo", .indigo), ("purple", .purple), ("pink", .pink), ("gray", .gray),
    ]
    static func color(_ name: String) -> Color? { all.first { $0.name == name }?.color }
}

/// Name, icon, colour and the MCP servers its tasks get; Save, or Cancel.
struct WorkspaceForm: View {
    @State var workspace: ZerodLink.Workspace
    let model: Workspace
    let save: (ZerodLink.Workspace) -> Void
    /// Settings › MCP servers, where a server is given to some workspaces only.
    var openServers: () -> Void = {}
    @Environment(\.closeDialog) private var dismiss
    /// The MCP servers' switches as set here, by server: saved with the workspace.
    @State private var servers: [String: Bool] = [:]

    private var canSave: Bool { !workspace.name.trimmingCharacters(in: .whitespaces).isEmpty }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            DialogTitle(text: workspace.id.isEmpty ? "New workspace" : "Edit \(workspace.name)")
            if workspace.id != "zero" {
                HStack(spacing: 8) {
                    WorkspaceMark(workspace: workspace, selected: true, size: 17).frame(width: 30, height: 30).background(
                        workspace.color.isEmpty ? Theme.row : .clear, in: RoundedRectangle(cornerRadius: 8))
                    TextField("Name", text: $workspace.name).textFieldStyle(.dialog).firstField()
                }
            }
            field("Icon") {
                WorkspaceIconPicker(glyph: $workspace.glyph)
            }
            field("Colour") { WorkspaceColourPicker(color: $workspace.color) }
            // On, as Settings › Plain answers says; off, never for this workspace's tasks.
            field("Answers") {
                HStack(spacing: 8) {
                    Text("Plain answers").font(.system(size: 13))
                    Spacer(minLength: 8)
                    Switch(isOn: Binding(get: { workspace.plainAnswers ?? true }, set: { workspace.plainAnswers = $0 ? nil : false }))
                }
                .padding(.horizontal, 9).frame(height: 32)
                .padding(4).background(Theme.row, in: RoundedRectangle(cornerRadius: 10))
            }
            // Before it's made, a workspace has no id for a server to be given to: the New workspace page gives them.
            if !workspace.id.isEmpty {
                WorkspaceServersPicker(servers: model.mcpServers, on: $servers, workspace: workspace.id, all: model.workspaces.map(\.id)) {
                    dismiss()
                    openServers()
                }
            }
            HStack {
                Spacer()
                DialogButton(title: "Cancel") { dismiss() }
                DialogButton(title: "Save", kind: .primary, enabled: canSave) {
                    save(workspace); saveServers(); dismiss()
                }
            }
        }
        .frame(width: 400)
        // A new one (or one with Zero's mark, or an icon since taken out) starts on the first of Nucleo's; an emoji stays.
        .onAppear {
            if workspace.id != "zero" && !Self.icons.contains(workspace.glyph) && !WorkspaceGlyph.isEmoji(workspace.glyph) {
                workspace.glyph = Self.icons[0]
            }
        }
        .task { await model.loadMcpServers() }
    }

    private func saveServers() {
        let (on, id, model) = (servers, workspace.id, model)
        let all = model.workspaces.map(\.id)
        Task { await WorkspaceServersPicker.save(on, in: id, all: all, before: all, model: model) }
    }

    /// Zero's own icons, each once, by name.
    /// Icons that read as a workspace's logo: things and places, not the app's controls (arrows, headings).
    static let icons: [String] = [
        "layers", "suitcase", "house-4", "code", "terminal", "rocket", "globe", "shield", "lock", "key", "robot", "server",
        "folder", "brain", "puzzle-piece", "magnifier", "bolt-lightning", "sparkle", "wand-sparkle", "moon", "code-branch",
        "paper-plane", "bookmark", "note-3", "eye", "mobile", "monitor", "crown", "fire", "graduation-cap", "heart",
        "city-building", "book-open",
    ]

    private func field(_ label: String, @ViewBuilder content: @escaping () -> some View) -> some View {
        DialogPart(title: label, content: content)
    }
}

import SwiftUI
import ZeroCore

/// A new workspace, as a page of its own (the one form that makes one: the rail's + and Settings' Add workspace…): its
/// name, icon, colour, plain answers and the MCP servers its tasks get. The rail shows its
/// mark as it's made, where the + is. Create workspace makes it, shows it and opens its New task page; Cancel or Esc
/// goes back to where the window was.
struct NewWorkspacePage: View {
    let workspace: Workspace
    /// The form, kept by the window so the rail can show it.
    @Binding var draft: ZerodLink.Workspace
    /// Made: its id, to show it.
    let created: (String) -> Void
    let cancel: () -> Void
    /// Settings › MCP servers, where a server is given to some workspaces only.
    var openServers: () -> Void = {}
    /// The MCP servers' switches as set here, by server.
    @State var servers: [String: Bool] = [:]
    @State private var creating = false
    @State private var problem: String?

    static let fresh = ZerodLink.Workspace(name: "", glyph: WorkspaceForm.icons[0])

    private var name: String { draft.name.trimmingCharacters(in: .whitespaces) }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                PageTitle(text: "New workspace")
                form
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    FormError(text: problem)
                    Spacer(minLength: 12)
                    DialogButton(title: "Cancel", action: cancel).keyboardShortcut(.cancelAction)
                    DialogButton(title: "Create workspace", kind: .primary, enabled: !name.isEmpty && !creating, action: create)
                }
            }
            .frame(width: 400)
            .padding(.vertical, PageTitle.top)
            .frame(maxWidth: .infinity)
        }
        .thinScrollbar()
        .task { await workspace.loadMcpServers() }
        // Left, made or not: the next one starts blank.
        .onDisappear { draft = Self.fresh }
    }

    private var form: some View {
        VStack(alignment: .leading, spacing: 20) {
            DialogPart(title: "Name") {
                PromptField(prompt: "Personal, a client, a side project", text: $draft.name, label: "Name", dialog: true).firstField()
                    .onSubmit { if !name.isEmpty { create() } }
            }
            DialogPart(title: "Icon") {
                WorkspaceIconPicker(glyph: $draft.glyph)
            }
            DialogPart(title: "Colour") {
                WorkspaceColourPicker(color: $draft.color)
            }
            DialogPart(title: "Plain answers") {
                WorkspacePlainAnswers(value: $draft.plainAnswers)
            }
            WorkspaceServersPicker(
                servers: workspace.mcpServers, on: $servers, workspace: "", all: workspace.workspaces.map(\.id), configure: openServers)
        }
    }

    private func create() {
        guard !name.isEmpty, !creating else { return }
        creating = true
        Task {
            var made = draft
            made.name = name
            let before = workspace.workspaces.map(\.id)
            if let error = await workspace.saveWorkspace(made) {
                problem = error; creating = false; return
            }
            let id = workspace.current
            await WorkspaceServersPicker.save(servers, in: id, all: workspace.workspaces.map(\.id), before: before, model: workspace)
            created(id)
        }
    }
}

/// The icon grid and the colour row: the same 11 columns, spread across their tray, so neither leaves a gap at its
/// end and their cells line up (33 icons fill three rows; none and 10 colours, one).
private let pickerColumns = Array(repeating: GridItem(.flexible(), spacing: 2), count: 11)

/// Zero's own workspace icons (WorkspaceForm.icons), the one picked raised on the card's colour.
struct WorkspaceIconPicker: View {
    @Binding var glyph: String

    var body: some View {
        LazyVGrid(columns: pickerColumns, spacing: 2) {
            ForEach(WorkspaceForm.icons, id: \.self) { name in
                let on = glyph == name
                Button {
                    glyph = name
                } label: {
                    NucleoIcon(name, fill: on ? "glyph" : "outline", size: 16).foregroundStyle(on ? .primary : .secondary)
                        .frame(width: 32, height: 32)
                        .background(on ? Theme.card : .clear, in: RoundedRectangle(cornerRadius: 6))
                        .shadow(color: .black.opacity(on ? 0.08 : 0), radius: 1, y: 0.5)
                        .contentShape(Rectangle())
                }
                .buttonStyle(Hovering(radius: 6))
            }
        }
        .padding(4).background(Theme.row, in: RoundedRectangle(cornerRadius: 10))
    }
}

/// None, or one of the system's colours: a workspace's mark on a tile of it.
struct WorkspaceColourPicker: View {
    @Binding var color: String

    var body: some View {
        LazyVGrid(columns: pickerColumns, spacing: 2) {
            swatch("", .clear)
            ForEach(WorkspaceColors.all, id: \.name) { swatch($0.name, $0.color) }
        }
        .padding(4).background(Theme.row, in: RoundedRectangle(cornerRadius: 10))
    }

    private func swatch(_ name: String, _ tint: Color) -> some View {
        let on = color == name
        return Button {
            color = name
        } label: {
            Group {
                if name.isEmpty {
                    // None: an empty ring with a stroke across it.
                    Circle().strokeBorder(Color.secondary.opacity(0.5), lineWidth: 1)
                        .overlay(Rectangle().fill(Color.secondary.opacity(0.5)).frame(width: 1).rotationEffect(.degrees(45)))
                        .clipShape(Circle())
                } else {
                    Circle().fill(tint.gradient)
                }
            }
            .frame(width: 16, height: 16)
            .frame(width: 32, height: 32)
            .background(on ? Theme.card : .clear, in: RoundedRectangle(cornerRadius: 6))
            .shadow(color: .black.opacity(on ? 0.08 : 0), radius: 1, y: 0.5)
            .contentShape(Rectangle())
        }
        .buttonStyle(Hovering(radius: 6)).tip(name.isEmpty ? "None" : name.capitalized)
    }
}

/// The MCP servers a workspace's tasks get, under a heading with Configure for Settings › MCP servers: those given to
/// some workspaces only, a row each with its checkbox; those every workspace has aren't choices here. None to choose:
/// a quiet row.
struct WorkspaceServersPicker: View {
    let servers: [ZerodLink.McpServer]
    /// The switches as the user has set them here, by server; the rest as each server is now.
    @Binding var on: [String: Bool]
    /// The workspace's id; empty for one not made yet, which has what every workspace has.
    let workspace: String
    /// The workspaces there are (for a new one, those there were before it): a server on in all of them is every
    /// workspace's.
    let all: [String]
    let configure: () -> Void
    /// Its width: the page's 400 or a form dialog's, so the names line up with the icon grid above in either.
    @State private var width: CGFloat = 400

    var body: some View {
        // As DialogPart lays out Icon and Colour: the label, 6 pt, the tray.
        VStack(alignment: .leading, spacing: 6) {
            // A label's height, as Name's and Icon's: Configure overhangs it evenly instead of setting it.
            HStack {
                Text("MCP servers").font(.system(size: 12, weight: .semibold)).foregroundStyle(.secondary)
                Spacer()
                GhostButton(title: "Configure", icon: "sliders", action: configure)
            }
            .frame(height: 15)
            // By where each stood as zerod last said: those every workspace has aren't choices here, only named.
            let chosen = servers.filter { !$0.isShared(among: all) }, everywhere = servers.filter { $0.isShared(among: all) }
            if servers.isEmpty {
                Text("No MCP servers connected").font(.system(size: 13)).foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, CheckRow.gridInset(width)).frame(height: 32)
                    .padding(4).background(Theme.row, in: RoundedRectangle(cornerRadius: 10))
            } else if !chosen.isEmpty {
                VStack(spacing: 0) {
                    ForEach(Array(chosen.enumerated()), id: \.element.id) { index, server in
                        CheckRow(
                            name: server.name, first: index == 0, last: index == chosen.count - 1,
                            on: Binding(
                                get: { on[server.id] ?? server.standing(in: workspace, among: all) }, set: { on[server.id] = $0 }),
                            inset: CheckRow.gridInset(width))
                    }
                }
                .padding(4).background(Theme.row, in: RoundedRectangle(cornerRadius: 10))
            }
            if chosen.isEmpty, !everywhere.isEmpty {
                // Nothing to choose: said in the tray, so the heading isn't left over nothing. Which they are is
                // Settings' (Configure).
                Text("Every server is in every workspace").font(.system(size: 13)).foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, CheckRow.gridInset(width)).frame(height: 32)
                    .padding(4).background(Theme.row, in: RoundedRectangle(cornerRadius: 10))
            }
        }
        .onGeometryChange(for: CGFloat.self) {
            $0.size.width
        } action: {
            width = $0
        }
    }

    /// The switches as set here, saved: each server switched on or off in `workspace` (now made) of `all`, where that
    /// differs from what it is. `before`: the workspaces the picker went by (for a new one, those there were before it).
    static func save(_ on: [String: Bool], in workspace: String, all: [String], before: [String], model: Workspace) async {
        for var server in model.mcpServers {
            let wanted = on[server.id] ?? server.standing(in: workspace, among: before)
            guard wanted != server.isOn(in: workspace) else { continue }
            server.set(wanted, in: workspace, all: all)
            _ = await model.saveMcpServer(server, secrets: [:])
        }
    }
}

/// One of a tray's choices (a server for a workspace, a workspace for a server): its name and a checkbox at the row's
/// end. Flat either way: a raised tile says "the one picked", and any number can be on. The whole row switches it.
struct CheckRow: View {
    let name: String
    /// It starts or ends the tray: its fill takes the tray's corners there (10 less the tray's 4 of padding).
    let first: Bool
    let last: Bool
    @Binding var on: Bool
    /// In from the row's edge to its name: under the icon grid, `gridInset(_:)`.
    var inset: CGFloat = 9
    @State private var hovered = false

    /// Under the workspace's icon and colour grids, `width` wide: the name starts where the first icon does. The tray's
    /// 4 pt, then half of what an 11-column cell (2 pt between) leaves round a 16 pt icon: 8.9 at the page's 400.
    static func gridInset(_ width: CGFloat) -> CGFloat { ((width - 8 - 20) / 11 - 16) / 2 }

    var body: some View {
        let top: CGFloat = first ? 6 : 0, bottom: CGFloat = last ? 6 : 0
        // A button, not a tap: it takes keyboard focus and VoiceOver reads it.
        Button {
            on.toggle()
        } label: {
            row(top: top, bottom: bottom)
        }
        .buttonStyle(.plain)
        .accessibilityValue(on ? "On" : "Off")
        .onHover { hovered = $0 }
    }

    private func row(top: CGFloat, bottom: CGFloat) -> some View {
        HStack(spacing: 8) {
            let shown = name.replacing("\n", with: " ")
            Text(shown).font(.system(size: 13)).lineLimit(1).cutTip(shown)
            Spacer(minLength: 8)
            // Its state shown either way: without a control, a server switched off only greyed, and read as disabled.
            // The row is the one target (the button): the box only shows the state.
            Toggle(isOn: $on) { EmptyView() }.toggleStyle(.dialogCheckbox).allowsHitTesting(false)
        }
        .padding(.horizontal, inset).frame(height: 32)
        .background(
            hovered ? Theme.hover : .clear,
            in: UnevenRoundedRectangle(
                topLeadingRadius: top, bottomLeadingRadius: bottom, bottomTrailingRadius: bottom, topTrailingRadius: top)
        )
        .contentShape(Rectangle())
    }
}

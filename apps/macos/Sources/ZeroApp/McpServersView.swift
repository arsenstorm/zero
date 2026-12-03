import SwiftUI
import ZeroCore

// Settings › MCP servers: servers set up once in Zero and given to every task's CLI (Claude Code, Codex, OpenCode) as
// it starts, on top of the CLI's own; each for every workspace or only those it's put in. A value (an API key, a
// header) is kept in the Keychain unless said otherwise. Below them, Claude Code's own (read from its config), with a
// Sign in for one that needs it (Claude Code's own sign-in, run by zerod) and, for one not in Zero yet, Add to Zero:
// every CLI and account gets it from then on, Claude accounts' folders copied from the user's config only once.

struct McpServersPage: View {
    let workspace: Workspace?
    @State private var editing: ZerodLink.McpServer?
    /// The values of one of Claude Code's servers being brought into Zero, for the Keychain.
    @State private var given: [String: String] = [:]
    @State private var claudes: [ClaudeMcpServers.Server] = []
    /// Servers whose sign-in page was opened: waiting for Claude Code to say they're signed in.
    @State private var signingIn: Set<String> = []
    /// Zero's servers whose sign-in page was opened from here: waiting for zerod to hold their sign-in.
    @State private var zeroSigningIn: Set<String> = []

    var body: some View {
        VStack(alignment: .leading, spacing: 32) {
            if let workspace {
                // Adding as Devices and Accounts add: a quiet button by the heading, its form in a dialog.
                SettingsSection(
                    title: "Servers",
                    accessory: AnyView(
                        GhostButton(title: "Add server…", icon: "plus") {
                            given = [:]; editing = ZerodLink.McpServer()
                        })
                ) {
                    VStack(spacing: 0) {
                        ForEach(Array(workspace.mcpServers.enumerated()), id: \.element.id) { index, server in
                            if index > 0 { Hairline() }
                            row(server, in: workspace)
                        }
                        if workspace.mcpServers.isEmpty {
                            Text("None yet").font(.system(size: 13)).foregroundStyle(.secondary)
                                .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 18).frame(height: 58)
                        }
                    }
                    .bleedingCard()
                }
                .task {
                    await workspace.loadMcpServers(); await workspace.loadWorkspaces()
                }
                // zerod doesn't say when a sign-in ends: its list is read again every two seconds, for as long as zerod
                // gives a sign-in (5 minutes).
                .task(id: zeroSigningIn) {
                    for _ in 0..<150 where !zeroSigningIn.isEmpty && !Task.isCancelled {
                        try? await Task.sleep(for: .seconds(2))
                        await workspace.loadMcpServers()
                        zeroSigningIn = zeroSigningIn.filter { id in workspace.mcpServers.contains { $0.id == id && $0.signIn != .signedIn }
                        }
                    }
                    if !Task.isCancelled { zeroSigningIn = [] }
                }
                .zeroDialog(item: $editing) { server in McpServerForm(server: server, workspace: workspace, given: given) }
                if !claudes.isEmpty {
                    SettingsSection(title: "Claude Code's servers") {
                        VStack(spacing: 0) {
                            ForEach(Array(claudeGroups.enumerated()), id: \.element.first!.name) { index, entries in
                                if index > 0 { Hairline() }
                                claudeRow(entries, in: workspace)
                            }
                        }
                        .bleedingCard()
                    }
                }
            }
        }
        .task { claudes = ClaudeMcpServers.list() }
        // While a sign-in's page is open, Claude Code's word on it is read again every two seconds.
        .task(id: signingIn) {
            while !signingIn.isEmpty, !Task.isCancelled {
                try? await Task.sleep(for: .seconds(2))
                claudes = ClaudeMcpServers.list()
                signingIn = signingIn.filter { id in claudes.contains { $0.id == id && $0.needsSignIn } }
            }
        }
    }

    /// Claude Code's servers by name, in its order: one it has in several projects is one row. Its own (every project)
    /// first in each, as the one brought into Zero.
    private var claudeGroups: [[ClaudeMcpServers.Server]] {
        var order: [String] = []
        var byName: [String: [ClaudeMcpServers.Server]] = [:]
        for server in claudes {
            if byName[server.name] == nil { order.append(server.name) }
            byName[server.name, default: []].append(server)
        }
        return order.map { name in byName[name]!.sorted { $0.project == nil && $1.project != nil } }
    }

    /// One of Claude Code's own: read-only (`claude mcp` changes it), where it applies, and its sign-in state.
    private func claudeRow(_ entries: [ClaudeMcpServers.Server], in workspace: Workspace) -> some View {
        let server = entries[0]
        let scope =
            entries.contains { $0.project == nil }
            ? "Every project" : entries.compactMap(\.project).map { Projects.name(of: $0) }.joined(separator: ", ")
        let unsigned = entries.first { $0.needsSignIn }
        return HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(server.name).lineLimit(1).font(.system(size: 13, weight: .medium))
                Text(scope).lineLimit(1).truncationMode(.tail).font(.system(size: 12)).foregroundStyle(.secondary)
            }
            // One tip for the row (one tip shows at a time): its whole name, then its command.
            .tip("\(server.name)\n\(server.detail)")
            Spacer(minLength: 8)
            if entries.contains(where: { signingIn.contains($0.id) }) {
                pill("Waiting for sign-in…")
            } else if let unsigned {
                pill("Needs sign-in")
                DialogButton(title: "Sign in", size: .compact) {
                    Task {
                        guard let page = await workspace.mcpSignIn(unsigned.name, cwd: unsigned.project) else { return }
                        NSWorkspace.shared.open(page)
                        signingIn.insert(unsigned.id)
                    }
                }
            }
            // Under its own name, so the sign-in Claude Code keeps for it carries on. The row's one main action: Sign in
            // while it needs one, with Add to Zero in its ⋯; else Add to Zero.
            if !workspace.mcpServers.contains(where: { $0.name == server.name }) {
                let manage = {
                    given = server.values
                    editing = server.zeros
                }
                if unsigned == nil {
                    DialogButton(title: "Add to Zero", size: .compact, action: manage)
                        .tip("Given to every task, every account and every CLI from then on")
                } else {
                    RowMoreMenu(id: "claude-mcp-\(server.name)") { [[("manage", "Add to Zero", "plug", manage)]] }
                        .padding(.trailing, -8)
                }
            }
        }
        .padding(.horizontal, 18).padding(.vertical, 12)
    }

    private func row(_ server: ZerodLink.McpServer, in workspace: Workspace) -> some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(server.name).lineLimit(1).cutTip(server.name).font(.system(size: 13, weight: .medium))
                let invoked = server.url ?? ([server.command ?? ""] + server.args).joined(separator: " ")
                Text(invoked).lineLimit(1).truncationMode(.middle).cutTip(invoked)
                    .font(.system(size: 12, design: .monospaced)).foregroundStyle(.secondary)
            }
            Spacer(minLength: 8)
            // Where it applies, only when it's limited (every workspace is the default): the one it's in, or how many,
            // named in its tip. Its own width: the row's Spacer keeps the switches in one column, and a name is cut only
            // where a pill really starts.
            let names = server.workspaces.map { id in workspace.workspaces.first { $0.id == id }?.name ?? id }
            Group {
                switch names.count {
                case 0: EmptyView()
                case 1: pill(names[0])
                default: pill("\(names.count) workspaces").tip(names.joined(separator: ", "))
                }
            }
            .fixedSize()
            // Zero's sign-in to it: Sign in as the row's action while tasks wait for one, else in its ⋯. Its own width,
            // as the workspace's pill: the URL gives way first.
            Group {
                if zeroSigningIn.contains(server.id) {
                    pill("Waiting for sign-in…")
                } else if server.signIn == .needed {
                    pill("Needs sign-in")
                    DialogButton(title: "Sign in", size: .compact) { signIn(server, in: workspace) }
                } else if server.signIn == .signedIn {
                    pill("Signed in")
                }
            }
            .fixedSize()
            Switch(
                isOn: Binding(
                    get: { server.enabled },
                    set: { on in
                        var changed = server
                        changed.enabled = on
                        Task { _ = await workspace.saveMcpServer(changed, secrets: [:]) }
                    })
            ).tip(server.enabled ? "On: given to tasks as they start" : "Off")
            // The switch is the row's own control; Edit… and Reload in its ⋯, as Accounts has them.
            RowMoreMenu(id: "mcp-\(server.id)") {
                var rows: [(id: String, title: String, icon: String, run: () -> Void)] = [
                    (
                        "edit", "Edit…", "pen",
                        {
                            given = [:]
                            editing = server
                        }
                    )
                ]
                // Starts it again in the running tasks that have it.
                if server.command != nil, server.enabled {
                    rows.append(
                        (
                            "reload", "Reload in running tasks", "arrow-rotate-clockwise",
                            { Task { await workspace.reloadMcpServer(server) } }
                        ))
                }
                // Its page again while one is under way (a closed tab), or a new sign-in for one signed in. None for one
                // Zero hasn't seen ask: a server without sign-ins would be left waiting for one.
                let waiting = zeroSigningIn.contains(server.id)
                if waiting || server.signIn == .signedIn {
                    rows.append(
                        (
                            "signin", waiting ? "Open sign-in page" : "Sign in again", "key",
                            { signIn(server, in: workspace) }
                        ))
                }
                return [rows]
            }
            // The ⋯'s dots on the card's ⋯ column (24 in), as in rows with a 10 inset: its 28 frame has room of its own.
            .padding(.trailing, -8)
        }
        .padding(.horizontal, 18).padding(.vertical, 12)
    }

    /// Zero's own sign-in, as the ask for it gives: its page opened in the browser, every task given it once it's done.
    private func signIn(_ server: ZerodLink.McpServer, in workspace: Workspace) {
        Task {
            guard let page = await workspace.mcpSignIn(server.id, cwd: nil) else { return }
            NSWorkspace.shared.open(page)
            // Signed in already, it stays so until the new one replaces it: nothing to wait for here.
            if server.signIn != .signedIn { zeroSigningIn.insert(server.id) }
        }
    }

    private func pill(_ text: String) -> some View {
        StatePill(text: text, color: Theme.quiet)
    }
}

/// A server's settings: how it runs (a command, or a URL), its values and where each is kept, and its workspaces.
private struct McpServerForm: View {
    @State var server: ZerodLink.McpServer
    let workspace: Workspace
    /// Values it starts with, for the Keychain (one of Claude Code's servers brought in).
    var given: [String: String] = [:]
    @Environment(\.closeDialog) private var dismiss
    @State private var remote = false
    @State private var arguments = ""
    /// Keychain values typed here, by name: saved to the Keychain, never to zerod.
    @State private var secrets: [String: String] = [:]
    @State private var problem: String?
    /// Delete… picked: the buttons' row asks before it goes.
    @State private var deleting = false
    @State private var everywhere = true

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            DialogTitle(text: server.id.isEmpty ? "Add an MCP server" : "Edit \(server.name.replacing("\n", with: " "))", lines: 2)
            DialogPart(title: "Name") { PromptField(prompt: "CVE lookup", text: $server.name, label: "Name", dialog: true).firstField() }
            DialogChoice(options: [("Runs a command", false), ("At a URL", true)], selection: $remote)
            if remote {
                DialogPart(title: "URL") {
                    PromptField(
                        prompt: "https://…/mcp", text: Binding(get: { server.url ?? "" }, set: { server.url = $0 }), label: "URL",
                        dialog: true)
                }
                Text("One that signs in with OAuth needs no headers: Zero asks you to sign in when a task first needs it.")
                    .font(.system(size: 12.5)).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            } else {
                DialogPart(title: "Command") {
                    PromptField(
                        prompt: "npx, uvx or a path", text: Binding(get: { server.command ?? "" }, set: { server.command = $0 }),
                        label: "Command", dialog: true)
                }
                DialogPart(title: "Arguments") {
                    PromptField(prompt: "Separated by spaces", text: $arguments, label: "Arguments", dialog: true)
                }
                DialogPart(title: "Start when first used") {
                    SwitchTray(text: "Answers from what it said last time; starts on the first call", isOn: $server.lazy)
                }
            }
            values(remote ? "Headers" : "Environment", list: remote ? $server.headers : $server.env)
            DialogPart(title: "Workspaces") {
                // As a workspace picks its servers: rows in a tray, each box at its row's end.
                let shown = everywhere ? [] : workspace.workspaces
                VStack(spacing: 0) {
                    CheckRow(name: "Every workspace", first: true, last: shown.isEmpty, on: $everywhere)
                    ForEach(Array(shown.enumerated()), id: \.element.id) { index, w in
                        CheckRow(
                            name: w.name, first: false, last: index == shown.count - 1,
                            on: Binding(
                                get: { server.workspaces.contains(w.id) },
                                set: { on in
                                    server.workspaces.removeAll { $0 == w.id }
                                    if on { server.workspaces.append(w.id) }
                                }))
                    }
                }
                .padding(4).background(Theme.row, in: RoundedRectangle(cornerRadius: 10))
            }
            // Delete asks first, in the buttons' own row: the same height, so nothing moves. A refused save says why at the
            // row's left end (FormError), after Delete….
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                if deleting {
                    let asked = "Delete “\(server.name)”?"
                    Text(asked).lineLimit(1).cutTip(asked).font(.system(size: 13, weight: .medium))
                    Spacer()
                    DialogButton(title: "Cancel") { deleting = false }
                    DialogButton(title: "Delete", kind: .destructive) {
                        Task {
                            await workspace.deleteMcpServer(server); dismiss()
                        }
                    }
                } else {
                    if !server.id.isEmpty {
                        DialogButton(title: "Delete…", kind: .destructive) { deleting = true }
                    }
                    FormError(text: problem)
                    Spacer(minLength: 12)
                    DialogButton(title: "Cancel") { dismiss() }
                    // Every workspace off and none ticked would save as every workspace (an empty list): it waits for one.
                    let placed = everywhere || !server.workspaces.isEmpty
                    let named = !server.name.trimmingCharacters(in: .whitespaces).isEmpty
                    DialogButton(title: server.id.isEmpty ? "Add" : "Save", kind: .primary, enabled: named && placed) { save() }
                        .tip(named && !placed ? "Pick a workspace, or Every workspace" : "")
                }
            }
        }
        .frame(width: 520)
        .onAppear {
            remote = server.url != nil && server.command == nil
            arguments = server.args.joined(separator: " ")
            everywhere = server.workspaces.isEmpty
            if server.id.isEmpty { secrets = given }
        }
    }

    /// Each value: its name, where it's kept (the Keychain unless chosen otherwise) and, unless the server's command
    /// gets it itself, the value: masked for the Keychain (left empty, the kept one stays).
    private func values(_ title: String, list: Binding<[ZerodLink.McpServer.Value]>) -> some View {
        DialogPart(title: title) {
            ForEach(list.wrappedValue.indices, id: \.self) { i in
                HStack(spacing: 6) {
                    PromptField(prompt: "NAME", text: list[i].name, dialog: true).frame(width: 150)
                    SettingChoice(
                        id: "mcp-value-\(i)",
                        choices: [[("Keychain", ZerodLink.McpServer.Source.keychain), ("Zero's file", .file), ("Its command", .command)]],
                        selection: list[i].from)
                    switch list.wrappedValue[i].from {
                    case .keychain:
                        PromptField(
                            prompt: server.id.isEmpty ? "Value" : "Kept (type to change)",
                            text: Binding(
                                get: { secrets[list.wrappedValue[i].name] ?? "" },
                                set: { secrets[list.wrappedValue[i].name] = $0 }),
                            secure: true, dialog: true)
                    case .file:
                        PromptField(
                            prompt: "Value",
                            text: Binding(get: { list.wrappedValue[i].value ?? "" }, set: { list.wrappedValue[i].value = $0 }),
                            dialog: true)
                    case .command:
                        Text("Fetched by the server itself").font(.system(size: 12)).foregroundStyle(.tertiary).frame(
                            maxWidth: .infinity, alignment: .leading)
                    }
                    Button {
                        list.wrappedValue.remove(at: i)
                    } label: {
                        NucleoIcon("xmark", size: 11).foregroundStyle(.secondary)
                    }.buttonStyle(.plain)
                }
            }
            Button {
                list.wrappedValue.append(.init())
            } label: {
                NucleoLabel("Add", icon: "plus", size: 12).font(.system(size: 12))
            }
            .buttonStyle(.plain).foregroundStyle(.secondary)
        }
    }

    private func save() {
        if remote {
            server.command = nil; server.args = []; server.env = []; server.lazy = false
        } else {
            server.url = nil; server.headers = []; server.args = arguments.split(separator: " ").map(String.init)
        }
        if everywhere { server.workspaces = [] }
        server.env.removeAll { $0.name.trimmingCharacters(in: .whitespaces).isEmpty }
        server.headers.removeAll { $0.name.trimmingCharacters(in: .whitespaces).isEmpty }
        let kept = Set((server.env + server.headers).filter { $0.from == .keychain }.map(\.name))
        let typed = secrets.filter { kept.contains($0.key) }
        Task {
            if let error = await workspace.saveMcpServer(server, secrets: typed) { problem = error } else { dismiss() }
        }
    }
}

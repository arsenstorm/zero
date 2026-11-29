import AppKit
import SwiftUI
import ZeroCore

// A task's right side as a panel with tabs, as Codex's: the conversation narrows to a column on the left, the panel
// takes the rest. Its first tab is the task's details, always there; then the task's browser tabs, and + for a new
// one. Opened from the title bar's right end (⌥⌘B); its tabs sit in the title bar's row, above it.

// MARK: - Tabs, in the title bar

/// Details, the task's browser tabs, +: from the panel's left edge, in the title bar's row.
struct PanelTabStrip: View {
    let task: String
    #if ZERO_DEV
        /// The tab shown, in the window's content (top-left origin): where DevE2E clicks the strip, on a tab, never on
        /// the title bar around it (a drag).
        static var devSelected = CGRect.zero
    #endif

    var body: some View {
        let tabs = Panels.shared.tabs(task)
        let compact = PanelWidth.compactTabs(strip: Panels.shared.shown - 40, tabs: tabs.tabs.count)
        HStack(spacing: 2) {
            PanelTabButton(title: "Details", icon: "circle-info", selected: tabs.selected == nil, fixed: true) {
                Panels.shared.change(task) { $0.selected = nil }
            }
            ForEach(tabs.tabs) { tab in
                PanelTabButton(
                    title: tab.isNew ? "New tab" : tab.title.isEmpty ? SidePanel.shown(tab.url) : tab.title, icon: "globe",
                    agent: tab.openedBy != nil, selected: tabs.selected == tab.id, iconOnly: compact && tabs.selected != tab.id,
                    close: { SidePanel.close(tab.id, in: task) }
                ) {
                    Panels.shared.change(task) { $0.selected = tab.id }
                }
            }
            Button {
                Panels.shared.change(task) { $0.newTab() }
            } label: {
                NucleoIcon("plus", size: 14).foregroundStyle(.secondary).frame(width: 28, height: 28)
            }
            .buttonStyle(Hovering(radius: 7)).tip("New tab", shortcut: "⌘T").fixedSize()
            Spacer(minLength: 0)
        }
        .frame(height: 28)
        .background(PanelAnchor(task: task))
    }
}

/// A tab: its icon, its title cut short, and on a browser tab its ×, on the one shown or under the pointer. Browser
/// tabs share the row, 72 to 168 wide each (Safari's way); Details keeps its words.
private struct PanelTabButton: View {
    let title: String
    let icon: String
    /// Opened by an agent: its pixel mark in place of the globe.
    var agent = false
    let selected: Bool
    var fixed = false
    /// No room for a readable title: its icon alone, its title on hover.
    var iconOnly = false
    var close: (() -> Void)? = nil
    let action: () -> Void
    @State private var hovered = false

    var body: some View {
        if iconOnly {
            Button(action: action) {
                Group {
                    if agent { PixelIcon("px-robot", height: 12) } else { NucleoIcon(icon, size: 13) }
                }
                .foregroundStyle(.secondary).frame(width: 28, height: 28)
            }
            .buttonStyle(Hovering(radius: 7, fill: Theme.railHover, hover: Theme.railHover)).tip(title)
        } else {
            titled
        }
    }

    private var titled: some View {
        Button(action: action) {
            HStack(spacing: 6) {
                if agent {
                    PixelIcon("px-robot", height: 12).foregroundStyle(.secondary)
                } else {
                    NucleoIcon(icon, size: 13).foregroundStyle(.secondary)
                }
                Text(title).font(.system(size: 12.5, weight: selected ? .medium : .regular)).lineLimit(1).truncationMode(.tail)
                    .foregroundStyle(selected ? .primary : .secondary)
                if !fixed { Spacer(minLength: 0) }
                if let close {
                    Button(action: close) {
                        NucleoIcon("xmark", size: 10).foregroundStyle(.secondary).frame(width: 16, height: 16)
                    }
                    .buttonStyle(Hovering(radius: 4)).opacity(selected || hovered ? 1 : 0).tip("Close tab")
                }
            }
            .padding(.leading, 9).padding(.trailing, fixed ? 10 : 5)
            .frame(minWidth: fixed ? nil : 72, maxWidth: fixed ? nil : 168, minHeight: 28, maxHeight: 28)
            .background {
                if selected {
                    RoundedRectangle(cornerRadius: 7).fill(Theme.card).overlay(RoundedRectangle(cornerRadius: 7).strokeBorder(Theme.stroke))
                } else if hovered {
                    RoundedRectangle(cornerRadius: 7).fill(Theme.railHover)
                }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain).onHover { hovered = $0 }
        .fixedSize(horizontal: fixed, vertical: false)
        .tip(agent ? "Opened by its agent" : "")
        #if ZERO_DEV
            .onGeometryChange(for: CGRect?.self) {
                selected ? $0.frame(in: .global) : nil
            } action: {
                if let frame = $0 { PanelTabStrip.devSelected = frame }
            }
        #endif
    }
}

// MARK: - The panel

/// What the panel shows under its tabs: the details, or a tab's page under its address bar.
struct SidePanel: View {
    let workspace: Workspace
    let inbox: InboxController
    let navigation: Navigation
    /// The task the tabs belong to: the lead, whichever of its workers is shown.
    let task: String
    let row: BoardRow?
    let conversation: Conversation

    var body: some View {
        let tabs = Panels.shared.tabs(task)
        Group {
            if let tab = tabs.shown {
                VStack(spacing: 0) {
                    if WebPages.existing(tab.id)?.fullscreen != true {
                        BrowserBar(task: task, tab: tab)
                        Hairline()
                    }
                    if tab.isNew {
                        NewTabPage(workspace: workspace, row: row, conversation: conversation, closed: tabs.closed) { open($0) }
                    } else {
                        WebPageView(page: WebPages.page(for: tab, in: task, outside: Self.outside)).id(tab.id)
                    }
                }
            } else {
                // Its links go where Zero's links go (Open links in), unlike a new tab's, which open here.
                TaskDetails(workspace: workspace, inbox: inbox, navigation: navigation, row: row, conversation: conversation) {
                    if let url = URL(string: $0) { LinearLinks.open(url) }
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Theme.card)
        .background(PanelAnchor(task: task))
        // ⌘L while the panel shows: the address bar (a new tab's is focused already). ⌘T is the menu's (BrowserKeys).
        .background {
            Button("") { BrowserBar.focus.value += 1 }.keyboardShortcut("l", modifiers: .command).hidden()
            Button("") { Panels.shared.change(task) { $0.step(1) } }.keyboardShortcut(.tab, modifiers: .control).hidden()
            Button("") { Panels.shared.change(task) { $0.step(-1) } }.keyboardShortcut(.tab, modifiers: [.control, .shift]).hidden()
        }
    }

    /// A link clicked in the panel: in its app when Zero would open it in one (as the conversation's links open),
    /// else in a tab.
    private func open(_ url: String) {
        guard let link = URL(string: url), !Self.outside(link) else { return }
        Panels.shared.change(task) { $0.open(url) }
    }

    /// Opened in its app (Linear's, Slack's, Zero's own, another app's scheme), through the conversation's opener;
    /// false for a web page, which stays in the panel.
    static func outside(_ url: URL) -> Bool {
        guard let app = LinkRoute.app(url, linearApp: LinearLinks.inApp, slack: SlackLinks.teams) else { return false }
        LinearLinks.open(app)
        return true
    }

    static func close(_ id: String, in task: String) {
        Panels.shared.change(task) { $0.close(id) }
        WebPages.close(id)
    }

    /// An address without its scheme, as Safari shows it.
    static func shown(_ url: String) -> String {
        url.replacingOccurrences(of: "https://", with: "").replacingOccurrences(of: "http://", with: "")
    }
}

/// The side panel's keys and mouse buttons (AppDelegate): the menu's ⌘W, ⌘Z, ⌘⇧T and ⌘T, ⌘1 to ⌘9, and the mouse's
/// back and forward. Each is given the workspace window when it's key, else nil and the key keeps its meaning. ⌘W, ⌘Z
/// and ⌘1 to ⌘9 act on the panel only while it has the keyboard; anywhere else they keep Zero's meaning. Whether the
/// keyboard or the pointer is in the browser is decided here alone (`task(in:)`, `page(under:)`, `inPanel`), for any
/// engine that takes the panel's place.
@MainActor
enum BrowserKeys {
    /// The task whose panel the window shows (its lead's, the page in front, the panel open): set by AppDelegate from
    /// its navigation. Every page kept behind it has a panel of its own, hidden, so no panel can say it's the one shown.
    static var visible: () -> String? = { nil }
    /// The address bar being edited.
    static var address = false
    /// The panel's task, when the last click was in the panel (on Details, its tabs) or a key here just closed or
    /// picked a tab, so the keyboard is the panel's though no view in it holds it; a click elsewhere clears it.
    private static var kept: String?
    /// Where each task's panel and its tabs are in the window (PanelAnchor), so a click there is known to be in it.
    static let anchors = NSHashTable<PanelAnchorView>.weakObjects()

    /// The task whose panel has the keyboard: its page, its address bar, or nothing since a click or key of its.
    private static func task(in window: NSWindow) -> String? {
        guard let task = visible() else { return nil }
        let responder = window.firstResponder
        let field = (responder as? NSTextView)?.isFieldEditor == true
        return (address && field) || WebPages.holding(responder as? NSView) != nil || (kept == task && responder === window) ? task : nil
    }

    /// The panel's page under the pointer: the visible task's tab shown, if the pointer is on it. (Not a hit test: a
    /// SwiftUI window answers one with its hosting view, never the views inside.)
    private static func page(under event: NSEvent) -> WebPage? {
        guard let task = visible(), let tab = Panels.shared.tabs(task).selected, let page = WebPages.existing(tab) else { return nil }
        return shows(page.view, event) ? page : nil
    }

    /// The point is on this view, shown in the event's window.
    private static func shows(_ view: NSView, _ event: NSEvent) -> Bool {
        view.window === event.window && !view.isHiddenOrHasHiddenAncestor
            && view.bounds.contains(view.convert(event.locationInWindow, from: nil))
    }

    /// A click in the workspace window: in the panel (outside its page and address bar, which take the keyboard
    /// themselves), the keyboard leaves the composer for the panel; anywhere else, the panel lets it go.
    static func clicked(_ event: NSEvent) {
        guard let window = event.window, let task = visible(),
            anchors.allObjects.contains(where: { $0.task == task && shows($0, event) })
        else { kept = nil; return }
        if self.task(in: window) == nil { window.makeFirstResponder(nil) }
        kept = task
    }

    /// The pointer is on the panel's page.
    static func onPage(_ event: NSEvent) -> Bool { page(under: event) != nil }

    /// The mouse's back (-1) or forward (1), or a swipe: in the panel's page under the pointer; false leaves it to Zero.
    static func go(_ step: Int, under event: NSEvent) -> Bool {
        guard let page = page(under: event) else { return false }
        if step < 0 { page.back() } else { page.forward() }
        return true
    }

    /// ⌘1 to ⌘9 while the panel has the keyboard: its tab at that place (ahead of Zero's tasks); false leaves the key
    /// to Zero.
    static func select(_ position: Int, in window: NSWindow?) -> Bool {
        guard let window, let task = task(in: window) else { return false }
        let before = Panels.shared.tabs(task).selected
        Panels.shared.change(task) { $0.select(position: position) }
        // The page that had the keyboard leaves with its tab: the next key is still the panel's.
        if Panels.shared.tabs(task).selected != before { window.makeFirstResponder(nil); kept = task }
        return true
    }

    /// ⌘W: the tab shown closes; on Details, nothing (a repeated ⌘W never closes Zero while the panel has the
    /// keyboard). False leaves the key to the window.
    static func close(in window: NSWindow?) -> Bool {
        guard let window, let task = task(in: window) else { return false }
        guard let tab = Panels.shared.tabs(task).selected else { return true }
        SidePanel.close(tab, in: task)
        window.makeFirstResponder(nil)
        kept = task
        return true
    }

    /// ⌘Z: the tab last closed comes back, unless the keyboard is in text (the address, a field in the page), which
    /// undoes its typing as anywhere else.
    static func undo(in window: NSWindow?) -> Bool {
        guard let window, task(in: window) != nil, !(window.firstResponder is NSTextView),
            WebPages.holding(window.firstResponder as? NSView)?.editing != true
        else { return false }
        return reopen(in: window)
    }

    /// ⌘⇧T: the tab last closed comes back, wherever the keyboard is in the window, while the panel shows.
    static func reopen(in window: NSWindow?) -> Bool {
        guard window != nil, let task = visible() else { return false }
        var reopened = false
        Panels.shared.change(task) { reopened = $0.reopen() }
        if reopened { kept = task }
        return reopened
    }

    /// ⌘P: the page the panel shows, printed. False leaves the key to Zero.
    static func print(in window: NSWindow?) -> Bool {
        guard window != nil, let task = visible(), let tab = Panels.shared.tabs(task).selected, let page = WebPages.existing(tab)
        else { return false }
        page.print()
        return true
    }

    /// ⌘T: a new tab, its address bar ready to type in.
    static func newTab(in window: NSWindow?) -> Bool {
        guard window != nil, let task = visible() else { return false }
        Panels.shared.change(task) { $0.newTab() }
        BrowserBar.focus.value += 1
        return true
    }
}

/// Where a task's panel (or its tabs' strip) is in the window, for BrowserKeys: drawn behind it, never clicked.
struct PanelAnchor: NSViewRepresentable {
    let task: String

    func makeNSView(context: Context) -> PanelAnchorView {
        let view = PanelAnchorView()
        view.task = task
        BrowserKeys.anchors.add(view)
        return view
    }

    func updateNSView(_ view: PanelAnchorView, context: Context) { view.task = task }
}

final class PanelAnchorView: NSView {
    var task = ""
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
}

/// Back, forward, reload, the address, and the tab's menu: one row, its controls the title bar's size.
private struct BrowserBar: View {
    let task: String
    let tab: PanelTab
    /// Bumped by ⌘L: the address bar shown takes the keyboard.
    @MainActor static let focus = Bump()
    @State private var typed = ""
    @State private var editing = false
    @FocusState private var focused: Bool
    @State private var menuAnchor = CGRect.zero

    @MainActor @Observable final class Bump { var value = 0 }

    var body: some View {
        let page = tab.isNew ? nil : WebPages.existing(tab.id)
        HStack(spacing: 2) {
            button("arrow-left", "Back", page?.canGoBack == true) { page?.back() }
            button("arrow-right", "Forward", page?.canGoForward == true) { page?.forward() }
            button("arrow-rotate-clockwise", page?.loading == true ? "Stop" : "Reload", page != nil) { page?.reload() }
            address(page).padding(.horizontal, 6)
            Button(action: unlessClicked(menu)) {
                NucleoIcon("dots", size: 15).foregroundStyle(.secondary).frame(width: 28, height: 28)
            }
            .buttonStyle(Hovering(radius: 7)).opensOnPress(menu).tip("More")
            .onGeometryChange(for: CGRect.self) {
                $0.frame(in: .global)
            } action: {
                menuAnchor = $0
            }
        }
        .padding(.horizontal, 6).frame(height: 40)
        .onAppear { if tab.isNew { focused = true } }
        .onChange(of: tab.id) { if tab.isNew { focused = true } }
        .onChange(of: Self.focus.value) { focused = true }
    }

    /// The address as Safari shows it until clicked into; then the whole of it, to type over.
    private func address(_ page: WebPage?) -> some View {
        let url = page?.url ?? tab.url
        return HStack(spacing: 6) {
            if !tab.isNew, url.hasPrefix("https://"), !focused { NucleoIcon("lock", size: 11).foregroundStyle(.tertiary) }
            PromptField(prompt: "Search or enter an address", text: $typed, font: .system(size: 12.5)).focused($focused)
                // Primary while empty too, so its prompt is the same tertiary as every other field's.
                .foregroundStyle(focused || typed.isEmpty ? .primary : .secondary)
                .onSubmit {
                    guard let url = PanelAddress.url(from: typed) else { return }
                    focused = false
                    if let page { page.load(url) } else { Panels.shared.change(task) { $0.open(url) } }
                }
                .onExitCommand {
                    focused = false; typed = SidePanel.shown(url)
                }
        }
        .padding(.horizontal, 10).frame(height: 28).frame(maxWidth: .infinity)
        .background(Theme.field, in: RoundedRectangle(cornerRadius: 7))
        .overlay(RoundedRectangle(cornerRadius: 7).strokeBorder(focused ? Theme.selectedStroke : Theme.fieldEdge))
        .onChange(of: focused) {
            typed = focused ? url : SidePanel.shown(url)
            BrowserKeys.address = focused
        }
        .onDisappear { BrowserKeys.address = false }
        .onChange(of: url, initial: true) { if !focused { typed = SidePanel.shown(url) } }
    }

    private func menu() {
        let width = SelectorView.width(.menu)
        let anchor = CGRect(x: menuAnchor.maxX - width, y: menuAnchor.minY, width: width, height: menuAnchor.height)
        let (task, tab) = (task, tab)
        let url = WebPages.existing(tab.id)?.url ?? tab.url
        WorkspaceSelector.shared.toggle("panel-tab", kind: .menu, anchor: anchor) {
            ZeroContextMenu.sections(
                [
                    url.isEmpty
                        ? []
                        : [
                            MenuItem("Open in default browser", "arrow-up-right") {
                                if let link = URL(string: url) { NSWorkspace.shared.open(link) }
                            },
                            MenuItem("Copy link", "link") {
                                NSPasteboard.general.clearContents(); NSPasteboard.general.setString(url, forType: .string)
                            },
                        ],
                    [MenuItem("Close tab", "xmark") { SidePanel.close(tab.id, in: task) }],
                ].filter { !$0.isEmpty })
        }
    }

    private func button(_ icon: String, _ label: String, _ enabled: Bool, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            NucleoIcon(icon, size: 15).foregroundStyle(.secondary).frame(width: 28, height: 28).opacity(enabled ? 1 : 0.4)
        }
        .buttonStyle(Hovering(radius: 7)).disabled(!enabled).tip(label)
    }
}

// MARK: - The new-tab page

/// A new tab: what the task already points at (its pull request, ticket, followed threads, a server its commands left
/// running) and the tabs last closed, a click away. No tools: Open in and Continue are in Details.
private struct NewTabPage: View {
    let workspace: Workspace
    let row: BoardRow?
    let conversation: Conversation
    let closed: [PanelTab]
    let open: (String) -> Void

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                let links = TaskLinksList.of(conversation, row: row, in: workspace).filter { !$0.url.isEmpty }
                if !links.isEmpty {
                    section("This task") {
                        ForEach(links) { link in
                            NewTabRow(icon: link.icon, title: link.title, detail: link.detail ?? Self.host(link.url)) { open(link.url) }
                        }
                    }
                }
                let servers = (workspace.left[conversation.id]?.things ?? []).compactMap { thing in
                    thing.name.firstMatch(of: #/(localhost|127\.0\.0\.1):\d+/#).map { (String($0.0), thing.name) }
                }
                if !servers.isEmpty {
                    section("Left running") {
                        ForEach(servers, id: \.0) { server in
                            NewTabRow(icon: "server", title: server.0, detail: server.1) { open("http://" + server.0) }
                        }
                    }
                }
                if !closed.isEmpty {
                    section("Recently closed") {
                        ForEach(closed) { tab in
                            NewTabRow(
                                icon: "globe", title: tab.title.isEmpty ? SidePanel.shown(tab.url) : tab.title, detail: Self.host(tab.url)
                            ) {
                                open(tab.url)
                            }
                        }
                    }
                }
            }
            .frame(maxWidth: 440, alignment: .leading)
            .padding(.horizontal, 24).padding(.top, 28)
            .frame(maxWidth: .infinity)
        }
        .thinScrollbar()
        .background(Theme.composer)
    }

    static func host(_ url: String) -> String { URL(string: url)?.host() ?? url }

    private func section(_ title: String, @ViewBuilder rows: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(.system(size: 12, weight: .medium)).foregroundStyle(.secondary).padding(.leading, 2)
            VStack(spacing: 0) { rows() }
                .clipShape(RoundedRectangle(cornerRadius: 10))
                .background(Theme.card, in: RoundedRectangle(cornerRadius: 10))
                .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(Theme.stroke))
        }
    }
}

private struct NewTabRow: View {
    let icon: String
    let title: String
    let detail: String
    let action: () -> Void
    @State private var hovered = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 9) {
                NucleoIcon(icon, size: 14).foregroundStyle(.secondary).frame(width: 16)
                Text(title).font(.system(size: 12.5, weight: .medium)).lineLimit(1)
                Spacer(minLength: 8)
                Text(detail).font(.system(size: 12)).foregroundStyle(.secondary).lineLimit(1)
            }
            .padding(.horizontal, 10).frame(height: 34)
            .background(hovered ? Theme.hover : .clear)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain).onHover { hovered = $0 }
    }
}

// MARK: - The divider

/// The line between the conversation and the panel: dragged, it sets the panel's one width (whole points, within
/// both minimums); the width is kept for every task.
struct PanelDivider: View {
    /// The page's width, for the minimums.
    let page: Double
    @State private var start: Double?

    var body: some View {
        Rectangle().fill(Theme.stroke).frame(width: 1)
            .overlay {
                Color.clear.frame(width: 7).contentShape(Rectangle())
                    .pointerStyle(.columnResize)
                    .gesture(
                        DragGesture(minimumDistance: 1, coordinateSpace: .global)
                            .onChanged { drag in
                                let from = start ?? Panels.shared.shown
                                start = from
                                Panels.shared.wanted = PanelWidth.width(page: page, wanted: (from - drag.translation.width).rounded())
                            }
                            .onEnded { _ in start = nil })
            }
    }
}

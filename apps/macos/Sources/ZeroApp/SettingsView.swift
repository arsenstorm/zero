import AppKit
import Carbon.HIToolbox
import SwiftUI
import ZeroCore

/// Settings as the workspace window shows it: a sidebar of pages in groups, and the page itself in a column centred
/// in the rest. Each page is a card of rows in onboarding's style (what it is, one line on why, its control on the
/// right), so the two read as the same app.
struct SettingsView: View {
    @Bindable var settings: Settings
    let store: Store
    let inbox: InboxController
    var workspace: Workspace? = nil
    /// Where the window has been: each page opened here is a step back and forward retrace.
    var navigation: Navigation? = nil
    var showOnboarding: () -> Void = {}

    enum Page: String, CaseIterable, Identifiable {
        case general = "General", bar = "Inbox and control bar", devices = "Devices"
        case agents = "Agents", signins = "Accounts and models", chrome = "Browsers", desktop = "Desktop"
        case mcp = "MCP servers"
        case workspaces = "Workspaces", github = "GitHub", linear = "Linear", slack = "Slack"
        var id: String { rawValue }
        /// One each, none shared: the sidebar is scanned by its icons.
        var icon: String {
            switch self {
            case .general: "sliders"
            case .bar: "inbox"
            case .devices: "mobile"
            case .agents: "robot"
            case .signins: "circle-user"
            case .chrome: "globe"
            case .desktop: "cursor-rays"
            case .mcp: "plug"
            case .workspaces: "suitcase"
            case .github, .linear, .slack: ""
            }
        }
        /// GitHub, Linear and Slack: drawn with their own marks.
        var integration: Integration? { Integration(rawValue: rawValue.lowercased()) }
        /// The pages before the groups, which everyone meets: General (Zero's version and health at its foot), how
        /// agents work (Git among it), the workspaces, the inbox with the control bar, and the devices.
        static let top: [Page] = [.general, .agents, .workspaces, .bar, .devices]
        /// Then what agents run with, and the services Zero connects to. No heading names a page under it.
        static let groups: [(String, [Page])] = [
            ("Tools", [.signins, .chrome, .desktop, .mcp]), ("Connections", [.github, .linear, .slack]),
        ]
    }
    /// The page open, kept in the window's history (Navigation) so back and forward go between pages; on its own
    /// where there's no history (the settings window of its own).
    @State private var ownPage = Page.general
    private var page: Page {
        get { navigation.map { Page(rawValue: $0.settingsPage ?? "") ?? .general } ?? ownPage }
        nonmutating set { if let navigation { navigation.settingsPage = newValue.rawValue } else { ownPage = newValue } }
    }

    /// What the search field holds; while it holds words, the results stand in the page's place.
    @State private var query = ""
    /// The result ↑↓ are on, in the results' order.
    @State private var selected = 0
    @FocusState private var searching: Bool
    /// The setting being opened, until its page is laid out and scrolled to it.
    @State private var opening: Setting?
    /// The row lit where a result landed.
    @State private var lit: Setting?

    private var searched: Bool { !query.trimmingCharacters(in: .whitespaces).isEmpty }
    private var results: [(page: String, entries: [SettingsEntry])] { SettingsSearch.results(Setting.shown(with: settings), for: query) }

    var body: some View {
        HStack(spacing: 0) {
            SidebarColumn(title: "Settings") {
                ListSearch(text: $query, focused: $searching, prompt: "Search settings", move: move, submit: openSelected)
                    .padding(.bottom, 6)
                ForEach(Page.top) { item($0) }
                ForEach(Page.groups, id: \.0) { group, pages in
                    SidebarHeading(text: group)
                    ForEach(pages) { item($0) }
                }
            }
            Rectangle().fill(Theme.stroke).frame(width: 1)
            if searched {
                SettingsResults(query: query, results: results, selected: $selected) { open($0) }
                    .frame(maxWidth: .infinity).background(Theme.card)
            } else {
                pageView
            }
        }
        .onChange(of: query) { selected = 0 }
    }

    /// A page's row: while results show, none is the place you're on, and a click leaves the search for the page.
    @ViewBuilder private func item(_ item: Page) -> some View {
        let go = {
            query = ""
            page = item
        }
        if let integration = item.integration {
            SidebarItem(title: item.rawValue, selected: item == page && !searched, action: go) { integration.icon(size: 15) }
        } else {
            SidebarItem(item.rawValue, icon: item.icon, selected: item == page && !searched, action: go)
        }
    }

    private func move(_ by: Int) {
        let count = results.map(\.entries.count).reduce(0, +)
        guard count > 0 else { return }
        selected = min(max(selected + by, 0), count - 1)
    }

    private func openSelected() {
        let all = results.flatMap(\.entries)
        if all.indices.contains(selected) { open(all[selected]) }
    }

    /// A result: its page, scrolled to it and lit (land); the search put away.
    private func open(_ entry: SettingsEntry) {
        guard let setting = Setting(rawValue: entry.id) else { return }
        opening = setting
        query = ""
        searching = false
        page = setting.page
    }

    private var pageView: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    PageTitle(text: page.rawValue)
                        .padding(.bottom, 24)
                    content
                }
                // The document pages' column (Later, Scratchpads, Loops), so the title keeps its place between pages.
                // Centred in the width the scroll view offers. (containerRelativeFrame here took the window's
                // width, wider than the page, and pushed the sidebar off the window's left edge.)
                .centredColumn(760)
                .padding(.vertical, PageTitle.top)
            }
            .frame(maxWidth: .infinity)
            .thinScrollbar()
            .background(Theme.card)
            .onAppear {
                scroll(proxy, to: navigation?.settingsSection)
                land(proxy)
            }
            .onChange(of: navigation?.settingsSection) { _, section in scroll(proxy, to: section) }
            .onChange(of: opening) { land(proxy) }
            .environment(\.settingLit, lit)
        }
        // Each page from its top: no offset kept between pages or visits.
        .id(page)
    }

    /// To the setting being opened, once its page is laid out, its fold opened: its section's heading first, so a row
    /// not shown now (Thresholds while nothing is checked) still lands where it would be; then its row, lit, fading.
    private func land(_ proxy: ScrollViewProxy) {
        guard let setting = opening else { return }
        opening = nil
        if let key = setting.unfolds { UserDefaults.standard.set(true, forKey: key) }
        DispatchQueue.main.async {
            DispatchQueue.main.async {
                proxy.scrollTo(Setting.anchor(section: setting.section), anchor: .top)
                guard !setting.isSection else { return }
                proxy.scrollTo(setting.rawValue, anchor: UnitPoint(x: 0.5, y: 0.35))
                lit = setting
                DispatchQueue.main.asyncAfter(deadline: .now() + 1.2) {
                    guard lit == setting else { return }
                    withAnimation(.easeOut(duration: 0.8)) { lit = nil }
                }
            }
        }
    }

    /// To a section a link asked for (Check for Updates…: About), once laid out.
    private func scroll(_ proxy: ScrollViewProxy, to section: String?) {
        guard let section else { return }
        navigation?.settingsSection = nil
        DispatchQueue.main.async { DispatchQueue.main.async { proxy.scrollTo(section, anchor: .top) } }
    }

    @ViewBuilder private var content: some View {
        switch page {
        case .general: GeneralPage(settings: settings, workspace: workspace, showOnboarding: showOnboarding) { page = $0 }
        case .bar: InboxPage(settings: settings, store: store, inbox: inbox, workspace: workspace)
        case .devices: DevicesPage()
        case .agents: AgentsPage(settings: settings)
        case .signins: SignInsPage(workspace: workspace)
        case .chrome: if let workspace { BrowserRows(workspace: workspace) }
        case .desktop: DesktopPage()
        case .mcp: McpServersPage(workspace: workspace)
        case .workspaces:
            Sections {
                WorkspacesPage(workspace: workspace, add: navigation.map { nav in { nav.place = .newWorkspace } }) {
                    page = .mcp
                }
                FoldersPage(inbox: inbox)
            }
        case .github, .linear, .slack: IntegrationPage(integration: page.integration!, workspace: workspace)
        }
    }
}

/// How wide the inner sidebars are: one width for all of them, dragged at their right edge between these.
enum SidebarWidth {
    static let key = "sidebarWidth"
    static let standard: Double = 250
    static let range: ClosedRange<Double> = 200...420
}

/// An inner sidebar: its title, small, at the top (a page reached from the tasks' sidebar has a way back beside it), then
/// its rows, on the sidebar's grey. Its right edge drags it wider or narrower.
struct SidebarColumn<Content: View>: View {
    let title: String
    /// Back to where it was reached from (the tasks' sidebar), as a chevron before the title.
    var back: (() -> Void)? = nil
    /// What to make here (a note, a loop, a pad and a folder), as buttons at the title line's end.
    var actions: [SidebarAction] = []
    @ViewBuilder let content: () -> Content
    @AppStorage(SidebarWidth.key) private var width = SidebarWidth.standard
    /// The width when the drag began.
    @State private var dragged: Double?

    var body: some View {
        VStack(alignment: .leading, spacing: 1) {
            SidebarTitle(title: title, back: back, actions: actions).padding(.bottom, 4)
            content()
        }
        .padding(.horizontal, 10).padding(.top, 8)
        .frame(width: width)
        .frame(maxHeight: .infinity, alignment: .top)
        .background(Theme.composer)
        // The edge to drag: a thin strip along it, inside the sidebar so the page doesn't take its clicks.
        .overlay(alignment: .trailing) {
            Color.clear.frame(width: 6).contentShape(Rectangle())
                .pointerStyle(.columnResize)
                .gesture(
                    DragGesture(minimumDistance: 1, coordinateSpace: .global)
                        .onChanged { drag in
                            let start = dragged ?? width
                            dragged = start
                            // Whole points: a fraction puts everything in it between pixels (hairlines read thicker).
                            width = min(
                                max((start + drag.translation.width).rounded(), SidebarWidth.range.lowerBound),
                                SidebarWidth.range.upperBound)
                        }
                        .onEnded { _ in dragged = nil })
        }
    }
}

/// A button on a sidebar's title line: a new one of what the list holds.
struct SidebarAction {
    var icon = "compose"
    let tip: String
    let run: () -> Void
}

/// Where the sidebar is (the workspace, Settings, a page): its name in the rows' line, in from the edge as their text
/// is, so the rows below keep their places whether or not it has a way back.
struct SidebarTitle: View {
    let title: String
    var back: (() -> Void)? = nil
    var actions: [SidebarAction] = []

    var body: some View {
        HStack(spacing: 4) {
            if let back {
                Button(action: back) {
                    NucleoIcon("chevron-right", size: 12).rotationEffect(.degrees(180)).foregroundStyle(.secondary).frame(
                        width: 22, height: 22
                    ).contentShape(Rectangle())
                }
                .buttonStyle(Hovering(radius: 6)).tip("Back to tasks").padding(.leading, -5)
            }
            Text(title).font(.system(size: 13, weight: .semibold)).lineLimit(1)
            if !actions.isEmpty {
                Spacer(minLength: 0)
                HStack(spacing: 2) {
                    ForEach(actions, id: \.icon) { action in
                        Button(action: action.run) {
                            NucleoIcon(action.icon, size: 15).foregroundStyle(.secondary).frame(width: 22, height: 22).contentShape(
                                Rectangle())
                        }
                        .buttonStyle(Hovering(radius: 6)).tip(action.tip)
                    }
                }
                .padding(.trailing, -5)
            }
        }
        .padding(.horizontal, 10).frame(height: 30, alignment: .leading)
    }
}

struct SidebarHeading: View {
    let text: String
    var body: some View {
        Text(text).font(.system(size: 13)).foregroundStyle(.secondary)
            .padding(.horizontal, 10).padding(.top, 18).padding(.bottom, 6)
    }
}

/// A sidebar row, as ChatGPT's: plain text, the one you are on on a soft grey pill, a lighter one under the pointer.
/// With no icon, text alone (a recent task); a trailing icon (a task's state) keeps every row's text on one edge.
struct SidebarItem<Icon: View>: View {
    let title: String
    var selected = false
    var trailing = false
    /// Its key, said in a tip.
    var shortcut: String? = nil
    let action: () -> Void
    @ViewBuilder var icon: Icon

    var body: some View {
        Button(action: action) {
            HStack(spacing: 9) {
                if Icon.self != EmptyView.self && !trailing { icon.font(.system(size: 13)).frame(width: 18) }
                Text(title).font(.system(size: 13)).lineLimit(1)
                Spacer(minLength: 0)
                if trailing { icon.font(.system(size: 12)) }
            }
            .foregroundStyle(.primary)
            .padding(.horizontal, 10).frame(height: 30)
        }
        .buttonStyle(Hovering(selected: selected))
        .tip(shortcut == nil ? "" : title, shortcut: shortcut)
    }
}

/// A button that keeps still when pressed (no dimming) and shows a background under the pointer, and a firmer one
/// when it is the selected place.
struct Hovering: ButtonStyle {
    var selected = false
    var radius: CGFloat = 8
    var fill = Theme.chip
    var hover = Theme.hover

    func makeBody(configuration: Configuration) -> some View { Tile(label: configuration.label, style: self) }

    private struct Tile<Label: View>: View {
        let label: Label
        let style: Hovering
        @State private var hovering = false
        /// Its right-click menu open: lit as under the pointer while the pointer is on the menu.
        @Environment(\.menuShown) private var menuShown
        var body: some View {
            label
                .background(
                    style.selected ? style.fill : hovering || menuShown ? style.hover : .clear,
                    in: RoundedRectangle(cornerRadius: style.radius)
                )
                .contentShape(RoundedRectangle(cornerRadius: style.radius))
                .onHover { hovering = $0 }
        }
    }
}

extension SidebarItem where Icon == NucleoIcon {
    init(_ title: String, icon: String, selected: Bool = false, shortcut: String? = nil, action: @escaping () -> Void) {
        self.init(title: title, selected: selected, shortcut: shortcut, action: action) { NucleoIcon(icon, size: 15) }
    }
}

extension SidebarItem where Icon == EmptyView {
    init(_ title: String, selected: Bool = false, action: @escaping () -> Void) {
        self.init(title: title, selected: selected, action: action) { EmptyView() }
    }
}

/// Nothing to show: an icon in a soft circle, what would show here, and maybe the way to start one.
struct EmptyState: View {
    let title: String
    /// What would show here: for a first run only. Beside a list the user has, the title alone.
    var detail: String? = nil
    var icon = "triangle-warning"
    var action: (title: String, run: () -> Void)?

    var body: some View {
        VStack(spacing: 14) {
            NucleoIcon(icon, size: 26).foregroundStyle(.secondary)
                .frame(width: 64, height: 64).background(Theme.row, in: Circle())
            VStack(spacing: 6) {
                Text(title).font(.system(size: 17, weight: .semibold))
                if let detail {
                    Text(detail).font(.system(size: 13)).foregroundStyle(.secondary).multilineTextAlignment(.center).frame(maxWidth: 300)
                }
            }
            if let action { DialogButton(title: action.title, action: action.run) }
        }
    }
}

/// A page's title. `font` for a title that is a field or runs to more lines; `Subtitle` for the line under it.
struct PageTitle: View {
    static let font = Font.system(size: 26, weight: .semibold)
    let text: String
    /// Every page's one rule: at most 2 lines, then "…", the whole title in its tip when cut. nil only where the
    /// title is the page's content (a Later note), shown whole.
    var lines: Int? = 2
    var body: some View { Text(text).lineLimit(lines).truncationMode(.tail).cutTip(text).font(Self.font) }

    /// The line under a page's title (where it's from, when it was edited): 13 secondary, 6 under the title.
    static let subtitle = Font.system(size: 13)
    static let gap: CGFloat = 6
    /// That line's height, a state pill's, with or without one: on Later, Pads and Loops it sits at one place.
    static let subtitleHeight: CGFloat = 22
    /// From the page's top to its title (or its first heading), on every page: going from a pad to Settings moved it.
    static let top: CGFloat = 36
}

extension View {
    /// Zero's one card for content on a page: its surface, rounded 14, with a hairline edge. Settings' rows (`Rows`)
    /// and a page's lists (`ListCard`) sit on it.
    func settingsCard() -> some View {
        background(Theme.card, in: RoundedRectangle(cornerRadius: 14))
            .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(Theme.stroke))
    }

    /// A column at most `width` wide, centred in what's left, its contents to its leading edge.
    func centredColumn(_ width: CGFloat) -> some View {
        frame(maxWidth: width, alignment: .leading).padding(.horizontal, 36).frame(maxWidth: .infinity)
    }
}

/// A list on a page (the Board's tables, the Inbox's): Settings' card, its column headings as 12 medium secondary words
/// over a hairline, no strip. Bled out by its rows' 18 pt, so their text lines up with the page's. Rows under the
/// pointer take `Theme.row`, square but at the card's corners.
struct ListCard<Header: View, Content: View>: View {
    /// Off, no headings and no line under them: a list whose one row says what it is (the Inbox with one card open).
    var headed = true
    @ViewBuilder let header: () -> Header
    @ViewBuilder let content: () -> Content

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if headed {
                header()
                Hairline()
            }
            content()
        }
        .clipShape(RoundedRectangle(cornerRadius: 14))
        .settingsCard()
        .padding(.horizontal, -18)
    }
}

/// Rows with a hairline between them, on a card.
struct Rows<Content: View>: View {
    @ViewBuilder let content: () -> Content
    var body: some View {
        _VariadicView.Tree(Divided()) { content() }
    }
    private struct Divided: _VariadicView_MultiViewRoot {
        func body(children: _VariadicView.Children) -> some View {
            VStack(spacing: 0) {
                ForEach(Array(children.enumerated()), id: \.offset) { index, child in
                    if index > 0 { Hairline() }
                    child.environment(\.rowEnds, (index == 0, index == children.count - 1)).padding(.horizontal, 18)
                }
            }
            .bleedingCard()
        }
    }
}

/// The Mac's own switch at the size System Settings draws it (44 by 20): the switch macOS gives SwiftUI is 54 by 24
/// whatever its control size, large beside a row's 13 point words.
struct Switch: View {
    @Binding var isOn: Bool
    var body: some View {
        Toggle("", isOn: $isOn).labelsHidden().toggleStyle(.switch).scaleEffect(44 / 54).frame(width: 44, height: 20)
    }
}

/// A row's ⋯: its secondary and destructive actions (Rename…, Edit…, Remove…) in Zero's menu, under the button's
/// trailing end. The row's one main action stays a visible button beside it; Accounts, Devices and MCP servers share
/// this. `rows` are groups of (id, title, icon, action), a line between groups: put Remove… and Leave… last.
struct RowMoreMenu: View {
    let id: String
    let content: () -> [SelectorSection]
    @State private var frame = CGRect.zero

    init(id: String, rows: @escaping () -> [[(id: String, title: String, icon: String, run: () -> Void)]]) {
        self.id = id
        content = { ComposerRows.menu(rows().map { group in group.map { ($0.id, $0.title, $0.icon, false, $0.run) } }) }
    }

    /// Zero's menu items, for a menu with a submenu (Later's Send to a task). Its own label, so a call with rows is never
    /// read both ways.
    init(menu id: String, items: @escaping () -> [[MenuItem]]) {
        self.id = id
        content = { ZeroContextMenu.sections(items()) }
    }

    var body: some View {
        Button {
            let width = SelectorView.width(.menu)
            WorkspaceSelector.shared.toggle(
                id, kind: .menu, anchor: CGRect(x: frame.maxX - width, y: frame.minY, width: width, height: frame.height)
            ) {
                content()
            }
        } label: {
            NucleoIcon("dots", size: 14).foregroundStyle(.secondary).frame(width: 28, height: 28).contentShape(Rectangle())
        }
        .buttonStyle(Hovering(selected: WorkspaceSelector.shared.open == id, radius: 6, fill: Theme.hover)).tip("More")
        .accessibilityLabel("More")
        .onGeometryChange(for: CGRect.self) {
            $0.frame(in: .global)
        } action: {
            frame = $0
        }
    }
}

/// A row's "are you sure", in place of its controls: Cancel, then the destructive action (Remove, Leave).
struct RowConfirm: View {
    let action: String
    var tip = ""
    let cancel: () -> Void
    let confirm: () -> Void

    var body: some View {
        HStack(spacing: 6) {
            DialogButton(title: "Cancel", size: .compact, action: cancel)
            DialogButton(title: action, kind: .destructive, size: .compact, action: confirm).tip(tip)
        }
    }
}

/// A heading's quiet button (Add workspace, Add account): an icon and words, a soft fill under the pointer or while
/// what it opened is open.
struct GhostButton: View {
    let title: String
    let icon: String
    var open = false
    /// A disclosure (it opens in place): its `chevron-right` turns 90° while open, and it keeps no fill then.
    var turns = false
    /// Another title it takes (Show / Hide), so the button keeps one width as it changes.
    var sizedFor: String?
    let action: () -> Void
    @State private var hovered = false
    @Environment(\.isEnabled) private var enabled

    var body: some View {
        Button(action: action) {
            label.font(.system(size: 12.5, weight: .medium)).foregroundStyle(.secondary)
                .padding(.horizontal, 9).frame(height: 26)
                .background(enabled && ((open && !turns) || hovered) ? Theme.hover : .clear, in: Capsule())
                .contentShape(Capsule())
                .opacity(enabled ? 1 : 0.4)
        }
        .buttonStyle(.plain).fixedSize()
        .onHover { hovered = $0 }
    }

    @ViewBuilder private var label: some View {
        if turns {
            HStack(spacing: 6) {
                NucleoIcon(icon, size: 10).rotationEffect(.degrees(open ? 90 : 0))
                // Trailing: the words end on the column every header action ends on, whichever is shown.
                ZStack(alignment: .trailing) {
                    if let sizedFor { Text(sizedFor).hidden() }
                    Text(title)
                }
            }
        } else {
            NucleoLabel(title, icon: icon, size: 12)
        }
    }
}

/// A setting's choice: what's chosen and a chevron, on a chip that opens Zero's selector as a plain menu, as a
/// composer's chip opens it; groups of choices with a line between. A soft fill under the pointer and while it's open.
struct SettingChoice<Value: Hashable>: View {
    /// The selector's name for this chip, one per setting.
    let id: String
    let choices: [[(title: String, value: Value)]]
    @Binding var selection: Value
    /// A choice's own mark before its title (a terminal app's icon), where it has one.
    var icon: (Value) -> Image? = { _ in nil }
    /// A line on each choice, under its title: given, the choices open as a short list rather than a menu (which has
    /// no room for one).
    var detail: ((Value) -> String)? = nil
    @State private var anchor = CGRect.zero
    @State private var hovered = false

    var body: some View {
        let open = WorkspaceSelector.shared.open == id
        let chosen = choices.joined().first { $0.value == selection } ?? choices.first?.first
        Button {
            WorkspaceSelector.shared.toggle(id, kind: detail == nil ? .menu : .project, anchor: anchor, rows: { sections })
        } label: {
            HStack(spacing: 5) {
                if let mark = chosen.flatMap({ icon($0.value) }) { mark.resizable().frame(width: 16, height: 16) }
                // "Blow (default)" says so in the menu; the chip names the choice alone, so it doesn't widen.
                Text(chosen.map { $0.title.replacingOccurrences(of: " (default)", with: "") } ?? "").font(.system(size: 13))
                    .lineLimit(1)
                NucleoIcon("chevron-down", size: 10).foregroundStyle(.secondary).rotationEffect(.degrees(open ? 180 : 0))
            }
            .padding(.horizontal, 8).frame(height: 28)
            .background(open || hovered ? Theme.hover : .clear, in: Capsule())
            .contentShape(Capsule())
        }
        .buttonStyle(.plain).fixedSize()
        .onHover { hovered = $0 }
        .onGeometryChange(for: CGRect.self) {
            $0.frame(in: .global)
        } action: {
            anchor = $0
        }
    }

    private var sections: [SelectorSection] {
        choices.enumerated().map { index, group in SelectorSection(id: "\(index)", title: "", icon: nil, rows: group.map(row)) }
    }

    private func row(_ choice: (title: String, value: Value)) -> SelectorRow {
        SelectorRow(
            id: "\(choice.value)", title: choice.title, provider: nil, providerIcon: nil, detail: detail?(choice.value), context: nil,
            levels: [], defaultLevel: nil, modelID: nil, selected: choice.value == selection, pick: { selection = choice.value },
            image: icon(choice.value))
    }
}

/// How far a card reaches past its column, so its rows' text starts where the text around it does.
extension EnvironmentValues { @Entry var cardBleed: CGFloat = 0 }

/// A heading over a card: what the rows under it are about, with a mark before it and a button at its end if it has
/// them. Its cards bleed past the column (bleedingCard).
struct SettingsSection<Content: View>: View {
    let title: String
    var icon: AnyView? = nil
    var accessory: AnyView? = nil
    @ViewBuilder let content: () -> Content
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 7) {
                if let icon { icon }
                Text(title).font(.system(size: 13, weight: .semibold))
                if let accessory { Spacer(); accessory }
            }
            // One height for every heading, with or without its icon or buttons (Add account's 26 pt): otherwise the
            // first heading of a page sat lower on a page whose headings had them, and moved between pages.
            .frame(height: 26)
            content()
        }
        .environment(\.cardBleed, 18)
        // Where a search result for the section, or a row in it that isn't shown, lands.
        .id(Setting.anchor(section: title))
    }
}

/// A card that bleeds past its column by its own inset, so its rows' text (18 in) lines up with the headings.
private struct BleedingCard: ViewModifier {
    @Environment(\.cardBleed) private var bleed
    func body(content: Content) -> some View { content.settingsCard().padding(.horizontal, -bleed) }
}

extension View {
    func bleedingCard() -> some View { modifier(BleedingCard()) }
}

/// One setting: what it is, a line or two on what it does, its control on the right. A logo when the row is a tool's.
struct SettingRow<Control: View>: View {
    /// The setting it is, as search finds it: what it lands on and lights.
    var setting: Setting? = nil
    var picture: Image? = nil
    let title: String
    let detail: String
    /// More on it, after the detail: the guide's page, say.
    var more: (title: String, url: URL)? = nil
    @ViewBuilder let control: () -> Control
    @Environment(\.settingLit) private var lit
    @Environment(\.rowEnds) private var ends

    var body: some View {
        if let setting {
            // Lit edge to edge where a search result landed, square but for the card's own corners at its ends.
            let top: CGFloat = ends.first ? 14 : 0, bottom: CGFloat = ends.last ? 14 : 0
            row.background(
                Theme.chip.opacity(lit == setting ? 1 : 0)
                    .clipShape(
                        UnevenRoundedRectangle(
                            topLeadingRadius: top, bottomLeadingRadius: bottom, bottomTrailingRadius: bottom, topTrailingRadius: top)
                    )
                    .padding(.horizontal, -18)
            )
            .id(setting.rawValue)
        } else {
            row
        }
    }

    private var row: some View {
        HStack(spacing: 12) {
            if let picture {
                picture.resizable().aspectRatio(contentMode: .fit).frame(width: 20, height: 20).clipShape(RoundedRectangle(cornerRadius: 5))
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(title).lineLimit(1).cutTip(title).font(.system(size: 13, weight: .medium))
                // A title that says it all has no detail ("Archive done tasks").
                if !detail.isEmpty {
                    Text(detail).font(.system(size: 12)).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                }
                if let more {
                    Button {
                        NSWorkspace.shared.open(more.url)
                    } label: {
                        TaskDetails.linked(more.title).font(.system(size: 12))
                    }
                    .buttonStyle(.plain).padding(.top, 2)
                }
            }
            Spacer(minLength: 16)
            // A fixed slot, so a spinner turning into a button moves nothing beside it; a wider control widens it.
            control().frame(minWidth: 128, alignment: .trailing)
        }
        .padding(.vertical, 12)
        // A title-only row keeps the height of one with a detail line.
        .frame(minHeight: 58)
    }
}

extension SettingRow {
    /// The setting's row, its name and line from the index (Setting); `detail` for a line that says its state.
    init(
        _ setting: Setting, detail: String? = nil, picture: Image? = nil, more: (title: String, url: URL)? = nil,
        @ViewBuilder control: @escaping () -> Control
    ) {
        self.init(
            setting: setting, picture: picture, title: setting.title, detail: detail ?? setting.detail, more: more, control: control)
    }
}

/// The pages' sections, one under another.
struct Sections<Content: View>: View {
    @ViewBuilder let content: () -> Content
    var body: some View { VStack(alignment: .leading, spacing: 32) { content() } }
}

/// The version, and an update when there is one: installed only on the user's click, saying what it does to agents.
struct UpdateRow: View {
    var body: some View {
        let updater = Updater.shared
        switch updater.state {
        case .unchecked, .checking:
            SettingRow(setting: .updates, title: "Zero \(updater.current)", detail: "Checking for updates…") { EmptyView() }
        case .upToDate:
            SettingRow(setting: .updates, title: "Zero \(updater.current)", detail: "Up to date.") {
                DialogButton(title: "Check for updates", size: .compact) { Task { await updater.check() } }
            }
        case .failed(let problem):
            SettingRow(setting: .updates, title: "Zero \(updater.current)", detail: problem) {
                DialogButton(title: "Check again", size: .compact) { Task { await updater.check() } }
            }
        case .available(let release):
            SettingRow(
                setting: .updates, title: "Zero \(release.version) is available",
                detail: "Updating restarts Zero: running agents pause between steps for a few seconds, then carry on."
            ) {
                DialogButton(title: "Update and restart", size: .compact) { Task { await updater.install(release) } }
            }
        case .installing(let release):
            SettingRow(
                setting: .updates, title: "Updating to Zero \(release.version)…", detail: "Zero quits and opens again as the new version."
            ) {
                EmptyView()
            }
        }
    }
}

private struct GeneralPage: View {
    @Bindable var settings: Settings
    let workspace: Workspace?
    let showOnboarding: () -> Void
    let go: (SettingsView.Page) -> Void
    /// Each state's sound, in its dialog.
    @State private var eachState = false

    var body: some View {
        Sections {
            SetupChecklist(workspace: workspace, go: go)
            SettingsSection(title: "Zero") {
                Rows {
                    SettingRow(.launchAtLogin) {
                        Switch(isOn: Binding(get: { settings.launchAtLogin }, set: { settings.setLaunchAtLogin($0) }))
                    }
                    // Beside the app's own login item; shown only while it's off.
                    if settings.zerodAgent != .on { ZerodAgentRow(state: settings.zerodAgent) }
                }
            }
            SettingsSection(title: "Notifications") {
                Rows {
                    notification(.notifyNeedsYou, .needsYou, $settings.notifyNeedsYou)
                    notification(.notifyTrouble, .trouble, $settings.notifyTrouble)
                    notification(.notifyFinished, .finished, $settings.notifyFinished)
                }
            }
            AboutSections(settings: settings, showOnboarding: showOnboarding)
        }
        .zeroDialog(isPresented: $eachState) { StateSoundsSheet(settings: settings) }
    }

    private func notification(_ setting: Setting, _ kind: AlertKind, _ on: Binding<Bool>) -> some View {
        SettingRow(setting) {
            HStack(spacing: 8) {
                KindSound(settings: settings, kind: kind) { eachState = true }
                Switch(isOn: on)
            }
        }
    }
}

/// What's left to set up, while the two that matter aren't done: the plugin and an account. Optional ones (a phone,
/// Chrome) are listed with them, and go with the card.
private struct SetupChecklist: View {
    let workspace: Workspace?
    let go: (SettingsView.Page) -> Void
    @State private var plugin = ClaudePlugin.isInstalled
    @State private var installing = false
    @State private var chrome = false

    var body: some View {
        if !plugin || workspace?.signins.isEmpty != false {
            SettingsSection(title: "Set up Zero") {
                Rows {
                    step("Zero plugin in your agents", "So they ask you here instead of waiting in a terminal.", done: plugin) {
                        if installing {
                            Spinner().frame(width: 12, height: 12)
                        } else {
                            DialogButton(title: "Install", size: .compact) {
                                installing = true
                                Task {
                                    _ = await ClaudePlugin.install() ?? AgentMCP.install()
                                    plugin = ClaudePlugin.isInstalled
                                    installing = false
                                }
                            }
                        }
                    }
                    step(
                        "An account for an agent", "Claude, ChatGPT or an API key, for your agents to run as.",
                        done: workspace?.signins.isEmpty == false
                    ) {
                        DialogButton(title: "Add account", size: .compact) { go(.signins) }
                    }
                    step("Your phone (optional)", "Your tasks and asks on your iPhone.", done: !Phones.shared.devices.isEmpty) {
                        DialogButton(title: "Pair", size: .compact) { go(.devices) }
                    }
                    step("Chrome for agents (optional)", "Agents use Chrome, each task in tabs of its own.", done: chrome) {
                        DialogButton(title: "Set up", size: .compact) { go(.chrome) }
                    }
                }
            }
            .task { chrome = await workspace?.browsers().contains { $0 != "Firefox" } ?? false }
        }
    }

    private func step(_ title: String, _ detail: String, done: Bool, @ViewBuilder action: () -> some View) -> some View {
        let action = action()
        return SettingRow(title: title, detail: detail) {
            if done { StatePill(text: "Done", color: Theme.done) } else { action }
        }
    }
}

/// A kind of notification's sound: the system's sounds and None, played as it's picked, or each of its states' own
/// (the dialog), which is what it shows when they differ.
private struct KindSound: View {
    @Bindable var settings: Settings
    let kind: AlertKind
    let eachState: () -> Void
    private static let each = "*"

    var body: some View {
        let standard = Settings.defaultSound(Settings.soundKinds.first { $0.kind == kind }!.states[0])
        let sounds = Settings.sounds.map { (title: $0 == standard ? "\($0) (default)" : $0, value: $0) }
        // ponytail: the selector's menu doesn't scroll; these 17 rows are about 500 pt, cut off where neither side of
        // the chip has that room. Let the menu kind scroll (Selector.swift) if a screen that short turns up.
        SettingChoice(
            id: "sound-" + kind.rawValue,
            choices: [sounds, [(title: "None", value: "")], [(title: "Each state's sound…", value: Self.each)]],
            selection: Binding(
                get: { settings.sound(for: kind) ?? Self.each },
                set: { sound in
                    if sound == Self.each { eachState(); return }
                    settings.setSound(sound, for: kind)
                    if !sound.isEmpty { Chime.play(sound) }
                }))
    }
}

/// Each state's own sound, for those who'd rather tell them apart than hear one a kind.
private struct StateSoundsSheet: View {
    @Bindable var settings: Settings
    @Environment(\.closeDialog) private var dismiss
    static let states: [(state: BoardRow.State, name: String)] = [
        (.needsYou, "Needs you"), (.handed, "Over to you"), (.trouble, "In trouble"), (.blocked, "Blocked"), (.answered, "Replied"),
        (.waiting, "Waiting"), (.done, "Done"),
    ]

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            DialogTitle(
                text: "Each state's sound",
                detail: "A task's notification plays the sound of the state it came to."
            )
            VStack(spacing: 4) {
                ForEach(Self.states, id: \.state) { row in
                    HStack {
                        Text(row.name).font(.system(size: 13))
                        Spacer()
                        SoundPicker(settings: settings, state: row.state)
                    }
                }
            }
            HStack {
                Spacer()
                DialogButton(title: "Done", kind: .primary) { dismiss() }
            }
        }
        .frame(width: FormDialog.width)
    }
}

/// A state's sound: the system's sounds and None, played as it's picked so you hear what you chose.
private struct SoundPicker: View {
    @Bindable var settings: Settings
    let state: BoardRow.State
    var body: some View {
        let sounds = Settings.sounds.map { sound in
            (title: sound == Settings.defaultSound(state) ? "\(sound) (default)" : sound, value: sound)
        }
        SettingChoice(
            id: "sound-" + state.rawValue, choices: [sounds, [(title: "None", value: "")]],
            selection: Binding(
                get: { settings.sound(for: state) },
                set: { sound in
                    settings.stateSounds[state.rawValue] = sound
                    if !sound.isEmpty { Chime.play(sound) }
                }))
    }
}

/// Settings › Inbox and control bar: how answers and asks behave, what the bar shows and where it sits, and its agents.
private struct InboxPage: View {
    @Bindable var settings: Settings
    let store: Store
    let inbox: InboxController
    let workspace: Workspace?
    /// The agent being renamed, in the dialog every rename in Zero uses.
    @State private var renaming: Agent?
    private struct Agent: Identifiable { let id: String }
    @AppStorage("barFoot") private var barFoot = false
    // The sidebar's order and the bar's pins, as the bar reads them (PillView).
    @AppStorage("taskSort") private var taskSort = BoardRow.Sort.state
    @AppStorage("taskOrder") private var taskOrder = ""
    @AppStorage("barPinned") private var barPinned = ""
    /// "Never", as minutes: ten years.
    static let never = 10 * 365 * 1440

    var body: some View {
        Sections {
            answers
            // The bar's own switch first; the rest greyed out while it's off. The inbox leads the bar and the agents
            // follow: two parts, so nothing to reorder.
            SettingsSection(title: "Control bar") {
                Rows {
                    SettingRow(.showBar) {
                        Switch(isOn: $settings.showBar)
                    }
                    SettingRow(.barInbox) {
                        Switch(
                            isOn: Binding(
                                get: { !settings.barHidden.contains(.inbox) },
                                set: { on in if on { settings.barHidden.remove(.inbox) } else { settings.barHidden.insert(.inbox) } }))
                    }
                    .barOnly(settings.showBar)
                    SettingRow(.barAgents) {
                        SettingChoice(
                            id: "barAgents",
                            choices: [
                                [("All tasks", BarAgents.all), ("Only those that need you", .needsYou), ("Pinned tasks only", .pinned)],
                                [("None", .none)],
                            ],
                            selection: $settings.barAgents)
                    }
                    .barOnly(settings.showBar)
                    SettingRow(.barAgentsFrom) {
                        SettingChoice(
                            id: "barAgentsFrom",
                            choices: [[("All workspaces", BarAgentsFrom.all), ("The window's workspace", .window)]],
                            selection: $settings.barAgentsFrom)
                    }
                    .barOnly(settings.showBar)
                    SettingRow(.barSettingsButton) {
                        Switch(isOn: $barFoot)
                    }
                    .barOnly(settings.showBar)
                }
            }
            SettingsSection(title: "Placement") {
                Rows {
                    SettingRow(.followScreen) {
                        Switch(isOn: $settings.followActiveScreen)
                    }
                    SettingRow(.barInWindow) {
                        SettingChoice(
                            id: "barDock", choices: [[("When it fills the screen", .auto), ("Always", .always), ("Never", .never)]],
                            selection: $settings.barDock)
                    }
                }
                .barOnly(settings.showBar)
            }
            // The rows dim with the bar off (in `list`); "None yet" is a state, not a setting, and dimmed it vanished.
            SettingsSection(title: "Agents in the bar") { list }
        }
    }

    private var answers: some View {
        // The inbox's own settings, its hotkey first; the bar's follow.
        SettingsSection(title: "Inbox") {
            Rows {
                SettingRow(.inboxHotkey) {
                    HotKeyRecorder(settings: settings, minWidth: nil)
                }
                SettingRow(.undoAnswer) {
                    // A time set before these choices stays among them.
                    let seconds = Set([0, 1, 2, 3, 5, settings.takeBackSeconds]).sorted()
                    SettingChoice(
                        id: "takeBack", choices: [seconds.map { (title: $0 == 0 ? "Off" : String(format: "%g s", $0), value: $0) }],
                        selection: $settings.takeBackSeconds)
                }
                SettingRow(.askExpiry) {
                    let minutes = Set([15, 60, 240, 1440, Self.never, settings.defaultTTLMinutes]).sorted()
                    SettingChoice(
                        id: "askExpiry", choices: [minutes.map { (title: Self.duration($0), value: $0) }],
                        selection: $settings.defaultTTLMinutes)
                }
            }
        }
    }

    /// 15 min, 1 h, 1 day, Never.
    static func duration(_ minutes: Int) -> String {
        if minutes >= never { return "Never" }
        if minutes % 1440 == 0 { return minutes == 1440 ? "1 day" : "\(minutes / 1440) days" }
        if minutes % 60 == 0 { return "\(minutes / 60) h" }
        return "\(minutes) min"
    }

    /// What the bar draws (`BarList`, as its dots): the sidebar's tasks in its order, then agents outside Zero, each in
    /// the state its dot shows. Dragged, a task moves in the sidebar's order, as on the bar; an agent in the agents'.
    /// A removed agent comes back when it next asks something.
    @ViewBuilder private var list: some View {
        let shown = shownGroups
        if shown.isEmpty {
            Rows {
                Text("None yet").font(.system(size: 13)).foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading).frame(height: 44)
            }
        } else {
            // One card, a group of rows per workspace as the bar groups its dots; another workspace's under its name.
            // A row is dragged within its group: its workspace, not the drag, decides where it shows.
            VStack(spacing: 0) {
                ForEach(Array(shown.enumerated()), id: \.element.id) { index, group in
                    if index > 0 { Hairline() }
                    if shown.count > 1 && !group.window { heading(group.id).barOnly(settings.showBar) }
                    DraggableRows(ids: group.entries.map(\.name), carded: false, move: { moveIn(group.id, $0) }) { name in
                        if let entry = group.entries.first(where: { $0.name == name }) { row(entry).barOnly(settings.showBar) }
                    }
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 14))
            .bleedingCard()
            .zeroDialog(item: $renaming) { agent in
                NameSheet(
                    title: "Rename", name: store.names[agent.id] ?? store.displayName(of: agent.id), action: "Rename",
                    done: { store.rename(agent.id, to: $0) },
                    // A custom name only: clearing it gives the agent its own label back.
                    reset: store.names[agent.id] == nil ? nil : { store.rename(agent.id, to: "") })
            }
        }
    }

    /// A workspace's group in the list: its id, whether it's the window's, its rows.
    private struct ShownGroup { let id: String; let window: Bool; let entries: [BarEntry] }

    /// The bar's dots as it draws them: grouped by workspace in the rail's order, only the window's own when the bar
    /// shows only those (PillView's `groups`). The window's group first, unheaded; the others under their names.
    private var shownGroups: [ShownGroup] {
        let all = BarList.entries(
            rows: workspace?.board ?? [], sort: taskSort, order: taskOrder,
            agents: inbox.barAgents(settings: settings, workspace: workspace), mode: settings.barAgents,
            pinned: BarPins.set(barPinned))
        let dots = all.map { entry in
            BarGroups.Dot(name: entry.name, workspace: entry.row?.workspace, running: entry.state == .working, waiting: entry.waiting)
        }
        let groups = BarGroups.make(
            dots, workspaces: workspace?.workspaces.map(\.id) ?? [], window: workspace?.current ?? "zero",
            from: settings.barAgentsFrom)
        let byName = Dictionary(all.map { ($0.name, $0) }, uniquingKeysWith: { first, _ in first })
        let made = groups.map { ShownGroup(id: $0.workspace, window: $0.window, entries: $0.dots.compactMap { byName[$0] }) }
        return made.filter { $0.window && !$0.entries.isEmpty } + made.filter { !$0.window && !$0.entries.isEmpty }
    }

    /// Another workspace's subheading: its mark and name, as the bar's folded group shows its mark.
    /// The bar's own grey mark for a folded group (`BarMark`), and at its foot, 4 above its first row: the name goes
    /// with its rows, not with the line above it.
    private func heading(_ id: String) -> some View {
        let found = workspace?.workspaces.first { $0.id == id }
        return HStack(spacing: 6) {
            if let found { BarMark(workspace: found, active: false) }
            Text(found?.name ?? "Zero").lineLimit(1).cutTip(found?.name ?? "Zero").font(.system(size: 12, weight: .medium))
                .foregroundStyle(.secondary)
            Spacer(minLength: 0)
        }
        .padding(.leading, 18).frame(height: 28, alignment: .bottom).padding(.bottom, 4)
    }

    /// A group's new order (`move`): its own tasks alone, so the sidebar's sort turns manual only when one of them
    /// moved (the groups' order isn't the sidebar's); every agent, so none drops out of their order.
    private func moveIn(_ id: String, _ names: [String]) {
        let others = shownGroups.filter { $0.id != id }.flatMap { $0.entries.map(\.name) }
        move(names + others.filter { !$0.hasPrefix("zerod-") })
    }

    /// A row with the bar's dot menu: a task's pin; an agent's rename, pin and remove.
    private func row(_ entry: BarEntry) -> BarAgentRow {
        let name = entry.name
        let pinned = BarPins.set(barPinned).contains(name)
        let pin = (title: pinned ? "Unpin from bar" : "Pin to bar", run: { barPinned = BarPins.toggle(name, in: barPinned) })
        let task = entry.row
        return BarAgentRow(
            id: name, name: task?.task ?? store.displayName(of: name), state: entry.state, stops: store.canStop(name),
            pinned: pinned, pin: pin,
            rename: task == nil ? { renaming = Agent(id: name) } : nil,
            remove: task == nil ? { store.closeAgent(name) } : nil)
    }

    /// The dragged list's new order: the tasks' into the sidebar's (manual from now on, as the bar's drag), the agents'.
    private func move(_ names: [String]) {
        let tasks = names.filter { $0.hasPrefix("zerod-") }.map { String($0.dropFirst("zerod-".count)) }
        let agents = names.filter { !$0.hasPrefix("zerod-") }
        // Only a task that moved makes the sidebar's sort manual.
        let shown = BoardRow.sorted(workspace?.board ?? [], by: taskSort, order: taskOrder).map(\.session).filter(tasks.contains)
        if tasks != shown {
            taskOrder = BoardRow.arranged(tasks, in: taskOrder)
            taskSort = .manual
        }
        settings.agentOrder = agents
    }
}

/// An agent in the bar's list: its state's dot and name, then its ⋯ (as the bar's dot menu), as a workspace's row.
private struct BarAgentRow: View {
    let id: String
    let name: String
    let state: BoardRow.State
    /// Removing it stops it too.
    let stops: Bool
    /// Pinned to the bar: a pin after its name, so it shows without opening the menu.
    let pinned: Bool
    let pin: (title: String, run: () -> Void)
    /// An agent outside Zero's: a task is renamed and archived from its own page.
    let rename: (() -> Void)?
    let remove: (() -> Void)?
    @State private var removing = false

    var body: some View {
        HStack(spacing: 10) {
            HStack(spacing: 6) {
                // The name gives way first: a long one truncates before the pin.
                Text(name).lineLimit(1).truncationMode(.tail).cutTip(name).font(.system(size: 13, weight: .medium))
                if pinned {
                    NucleoIcon("pin-tack", size: 12).foregroundStyle(.secondary).accessibilityLabel("Pinned").layoutPriority(1)
                }
            }
            Spacer(minLength: 8)
            // After the name, before the ⋯, as the tasks sidebar draws a task's state.
            TaskStateIcon(state: state).font(.system(size: 12)).fixedSize()
            if removing, let remove {
                RowConfirm(
                    action: stops ? "Remove and stop" : "Remove", tip: "It comes back when it next asks something",
                    cancel: { removing = false }
                ) {
                    removing = false
                    remove()
                }
            } else {
                RowMoreMenu(id: "bar-agent-\(id)") { menu }
            }
        }
        .padding(.leading, 18).padding(.trailing, 10)
        .contentShape(Rectangle())
    }

    private var menu: [[(id: String, title: String, icon: String, run: () -> Void)]] {
        var rows: [[(id: String, title: String, icon: String, run: () -> Void)]] = []
        if let rename { rows.append([("rename", "Rename…", "pen", rename)]) }
        rows.append([("pin", pin.title, "pin-tack", pin.run)])
        if remove != nil { rows.append([("remove", "Remove…", "trash", { removing = true })]) }
        return rows
    }
}

/// Rows on a card that are dragged into order (the workspaces, the bar's agents): the others make way a row at a
/// time, and the row lands where it's let go. Rows of one height, each with its own 18 pt inset.
struct DraggableRows<ID: Hashable, Row: View>: View {
    let ids: [ID]
    var height: CGFloat = 44
    /// Its own card; off for rows in a card of several lists (Agents in the bar's workspaces).
    var carded = true
    let move: ([ID]) -> Void
    @ViewBuilder let row: (ID) -> Row
    @State private var drag: (id: ID, y: CGFloat)?

    var body: some View {
        VStack(spacing: 0) {
            ForEach(Array(ids.enumerated()), id: \.element) { index, id in
                let moving = drag?.id == id
                row(id)
                    .frame(height: height)
                    // The whole row takes the pointer, its padding too: hover and drag don't miss its edges.
                    .contentShape(Rectangle())
                    // Its line above it, drawn on it (no height of its own), so a row moves with its line.
                    .overlay(alignment: .top) { if index > 0 && !moving { Hairline() } }
                    .background(moving ? Theme.card : .clear)
                    .offset(y: moving ? drag?.y ?? 0 : shift(index))
                    .animation(moving ? nil : Motion.animation(.easeOut(duration: 0.2)), value: dropIndex)
                    .zIndex(moving ? 1 : 0)
                    .gesture(
                        DragGesture(minimumDistance: 4)
                            .onChanged { change in
                                // Within the card: from the top row's place to the last's.
                                let low = -CGFloat(index) * height, high = CGFloat(ids.count - 1 - index) * height
                                drag = (id, min(max(change.translation.height, low), high))
                            }
                            .onEnded { _ in land() })
            }
        }
        .modifier(Carded(on: carded))
    }

    private struct Carded: ViewModifier {
        let on: Bool
        @ViewBuilder func body(content: Content) -> some View {
            if on { content.clipShape(RoundedRectangle(cornerRadius: 14)).bleedingCard() } else { content }
        }
    }

    /// Where the dragged row would land now: past each row whose middle it has crossed.
    private var dropIndex: Int? {
        guard let drag, let from = ids.firstIndex(of: drag.id) else { return nil }
        return min(max(from + Int((drag.y / height).rounded()), 0), ids.count - 1)
    }

    /// While dragging, the rows between the start and the drop step aside by one.
    private func shift(_ index: Int) -> CGFloat {
        guard let drag, let from = ids.firstIndex(of: drag.id), let to = dropIndex, index != from else { return 0 }
        if from < to, index > from, index <= to { return -height }
        if to < from, index >= to, index < from { return height }
        return 0
    }

    private func land() {
        guard let drag else { return }
        withAnimation(Motion.animation(.easeOut(duration: 0.2))) {
            if let from = ids.firstIndex(of: drag.id), let to = dropIndex, to != from {
                var order = ids
                order.remove(at: from)
                order.insert(drag.id, at: to)
                move(order)
            }
            self.drag = nil
        }
    }
}

extension View {
    /// A setting only the control bar uses: greyed out while the bar is off, why on hover.
    fileprivate func barOnly(_ shown: Bool) -> some View {
        disabled(!shown).opacity(shown ? 1 : 0.5).tip(shown ? "" : "The control bar is off")
    }
}

private struct PausedSendPicker: View {
    @AppStorage(PausedSend.key) private var pausedSend = PausedSend.ask
    var body: some View {
        SettingChoice(id: "pausedSend", choices: [PausedSend.allCases.map { (title: $0.title, value: $0) }], selection: $pausedSend)
    }
}

/// How agents run and reach Zero: what everyone meets first, then stuck commands, then what few change, folded.
private struct AgentsPage: View {
    @Bindable var settings: Settings
    @AppStorage(AgentsAdvanced.key) private var advanced = false

    var body: some View {
        Sections {
            SettingsSection(title: "Setup") { PluginRow() }
            SettingsSection(title: "Tasks") {
                Rows {
                    SettingRow(.archiveDone) {
                        ArchiveCompletedPicker()
                    }
                    SettingRow(.terminalApp) {
                        TerminalAppPicker()
                    }
                    SettingRow(.suggestFiles) {
                        Switch(isOn: $settings.suggestFiles)
                    }
                    SettingRow(.pausedSend) {
                        PausedSendPicker()
                    }
                    SettingRow(.plainAnswers) {
                        PlainAnswersSwitch()
                    }
                }
            }
            SettingsSection(title: "Stuck commands") { StuckCommandsRows() }
            GitPage()
            SettingsSection(
                title: "Advanced",
                accessory: AnyView(
                    GhostButton(
                        title: advanced ? "Hide" : "Show", icon: "chevron-right", open: advanced, turns: true,
                        sizedFor: advanced ? "Show" : "Hide"
                    ) { advanced.toggle() })
            ) {
                if advanced {
                    Rows {
                        SettingRow(.subagents) {
                            SubagentsSwitch()
                        }
                        SettingRow(.compactWindow) {
                            CompactWindowPicker()
                        }
                        BuildCacheRow()
                        SettingRow(.placesCommand, more: ("How it works", URL(string: "https://withzero.dev/docs/settings#agents")!)) {
                            PlacesCommandField()
                        }
                    }
                }
            }
        }
    }
}

/// What Zero does about a command that runs well past its usual time (learned per project, or what its agent said with
/// `zero expect`) with no output and no CPU: tells the user, stops it (its agent told why, so it carries on), or doesn't
/// look; how it tells, in a dialog. zerod's setting, so it holds while the app is closed.
private struct StuckCommandsRows: View {
    @State private var settings = StuckCommands()
    @State private var link = try? ZerodLink.open()
    @State private var editing = false

    var body: some View {
        Rows {
            SettingRow(.stuckCommands) {
                SettingChoice(
                    id: "stuckWhen",
                    choices: [
                        [(title: "Tell me", value: StuckCommands.When.tell), (title: "Stop it", value: .stop)],
                        [(title: "Never check", value: .never)],
                    ],
                    selection: Binding(
                        get: { settings.when },
                        set: {
                            settings.when = $0; save()
                        }))
            }
            if settings.when != .never {
                SettingRow(.stuckThresholds, detail: thresholds) { DialogButton(title: "Change…", size: .compact) { editing = true } }
            }
        }
        .task {
            guard let kept = try? await link?.stuckCommands() else { return }
            settings = kept
        }
        .zeroDialog(isPresented: $editing) {
            StuckThresholdsSheet(settings: settings) { changed in
                settings = changed
                save()
            }
        }
    }

    private var thresholds: String {
        let never = settings.never.isEmpty ? "" : " Never stops: \(settings.never.joined(separator: ", "))."
        return
            "\(Int(settings.hungMinutes)) min silent, or \(Int(settings.times))× its usual time.\(never)"
    }

    private func save() {
        let settings = settings
        saveSetting { [link] in try await link?.setStuckCommands(settings) }
    }
}

/// When a command counts as stuck, and the ones Zero never stops.
private struct StuckThresholdsSheet: View {
    @State var settings: StuckCommands
    let save: (StuckCommands) -> Void
    @State private var never = ""
    @Environment(\.closeDialog) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            DialogTitle(text: "Stuck commands")
            row("Hung after", "No output and no CPU for this long.") {
                SettingChoice(
                    id: "stuckHung", choices: [[1.0, 3, 5, 10, 15].map { (title: "\(Int($0)) min", value: $0) }],
                    selection: $settings.hungMinutes)
            }
            row("Past its usual time", "How many times its usual time, and never sooner than the least.") {
                HStack(spacing: 4) {
                    SettingChoice(
                        id: "stuckTimes", choices: [[2.0, 3, 5, 10].map { (title: "\(Int($0))×", value: $0) }], selection: $settings.times)
                    SettingChoice(
                        id: "stuckFloor", choices: [[1.0, 3, 5, 10, 30].map { (title: "at least \(Int($0)) min", value: $0) }],
                        selection: $settings.floorMinutes)
                }
            }
            DialogPart(title: "Never stop commands containing") {
                PromptField(prompt: "migrate, deploy", text: $never, dialog: true).firstField()
            }
            HStack {
                Spacer()
                DialogButton(title: "Cancel") { dismiss() }
                DialogButton(title: "Save", kind: .primary) {
                    settings.never = never.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
                    save(settings)
                    dismiss()
                }
            }
        }
        .frame(width: FormDialog.width)
        .onAppear { never = settings.never.joined(separator: ", ") }
    }

    private func row(_ title: String, _ detail: String, @ViewBuilder control: () -> some View) -> some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.system(size: 13, weight: .medium))
                Text(detail).font(.system(size: 12)).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 12)
            control()
        }
    }
}

/// When a done task is put away: once you've read it (as a done worker leaves once its lead has its report), after a
/// while, or never. zerod's setting, so it holds while the app is closed.
private struct ArchiveCompletedPicker: View {
    @State private var seconds = 24 * 3600
    @State private var link = try? ZerodLink.open()
    static let choices: [(String, Int)] = [
        ("Once you've read it", -1), ("After an hour", 3600), ("After a day", 24 * 3600), ("After a week", 7 * 24 * 3600), ("Never", 0),
    ]

    var body: some View {
        SettingChoice(
            id: "archiveCompleted", choices: [Self.choices.map { (title: $0.0, value: $0.1) }],
            selection: Binding(
                get: { seconds },
                set: { chosen in
                    let before = seconds
                    seconds = chosen
                    saveSetting({ [link] in try await link?.setArchiveCompleted(chosen) }, undo: { seconds = before })
                })
        )
        .task { if let kept = try? await link?.archiveCompleted() { seconds = Self.choices.contains { $0.1 == kept } ? kept : 24 * 3600 } }
    }
}

/// Whether agents may use their CLI's own subagents. zerod's setting, read as each agent starts.
private struct SubagentsSwitch: View {
    @State private var on = false
    @State private var link = try? ZerodLink.open()

    var body: some View {
        Switch(
            isOn: Binding(
                get: { on },
                set: { chosen in
                    on = chosen
                    saveSetting({ [link] in try await link?.setSubagents(chosen) }, undo: { on = !chosen })
                })
        )
        .task { if let kept = try? await link?.subagents() { on = kept } }
    }
}

/// Whether agents write their answers in plain technical English. zerod's setting, read as each agent starts.
private struct PlainAnswersSwitch: View {
    @State private var on = true
    @State private var link = try? ZerodLink.open()

    var body: some View {
        Switch(
            isOn: Binding(
                get: { on },
                set: { chosen in
                    on = chosen
                    saveSetting({ [link] in try await link?.setPlainAnswers(chosen) }, undo: { on = !chosen })
                })
        )
        .task { if let kept = try? await link?.plainAnswers() { on = kept } }
    }
}

/// Whether agents' builds share a compile cache, with what this Mac has for it: Zero passes the tools, never installs
/// them. zerod's setting, read as each agent starts.
private struct BuildCacheRow: View {
    @State private var on = false
    @State private var tools: [(tool: String, use: String, found: Bool)] = []
    @State private var link = try? ZerodLink.open()

    var body: some View {
        SettingRow(.buildCache) {
            HStack(spacing: 8) {
                // What this Mac lacks for it: Zero passes the tools, never installs them.
                ForEach(tools.filter { !$0.found }, id: \.tool) { missing in
                    StatePill(text: "Needs \(missing.tool)", color: Theme.trouble)
                        .tip("\(missing.use) needs it: brew install \(missing.tool)")
                }
                Switch(
                    isOn: Binding(
                        get: { on },
                        set: { chosen in
                            on = chosen
                            saveSetting({ [link] in try await link?.setBuildCache(chosen) }, undo: { on = !chosen })
                        }))
            }
        }
        .task {
            guard let kept = try? await link?.buildCache() else { return }
            on = kept.on
            tools = kept.tools
        }
    }
}

/// The context size agents compact at: off (the CLIs' own), a common size, or one of the user's, in tokens ("350k"
/// or "350000"). zerod's setting, read as each agent starts.
private struct CompactWindowPicker: View {
    /// 0 off, -1 a size of the user's.
    @State private var choice = 0
    @State private var text = ""
    @State private var link = try? ZerodLink.open()
    @FocusState private var focused: Bool
    static let sizes = [200_000, 400_000, 600_000, 800_000]

    var body: some View {
        HStack(spacing: 6) {
            if choice == -1 {
                PromptField(prompt: "350k", text: $text, label: "Context size", dialog: true).frame(width: 80)
                    .focused($focused)
                    .onSubmit(save)
                    .onChange(of: focused) { if !focused { save() } }
            }
            SettingChoice(
                id: "compactWindow",
                choices: [
                    [(title: "CLI's default", value: 0)], Self.sizes.map { (title: "\($0 / 1000)k", value: $0) },
                    [(title: "Other", value: -1)],
                ],
                selection: Binding(
                    get: { choice },
                    set: { chosen in
                        let before = choice
                        choice = chosen
                        if chosen == -1 {
                            focused = true
                        } else {
                            saveSetting({ [link] in try await link?.setCompactWindow(chosen) }, undo: { choice = before })
                        }
                    })
            )
        }
        .task {
            guard let kept = try? await link?.compactWindow() else { return }
            choice = Self.sizes.contains(kept) ? kept : -1
            if choice == -1 { text = "\(kept / 1000)k" }
        }
    }

    private func save() {
        let typed = text.trimmingCharacters(in: .whitespaces).lowercased()
        guard let number = Int(typed.hasSuffix("k") ? String(typed.dropLast()) : typed), number > 0 else { return }
        let tokens = typed.hasSuffix("k") ? number * 1000 : number
        saveSetting { [link] in try await link?.setCompactWindow(tokens) }
    }
}

/// The places command, saved when Return is pressed or the field is left.
private struct PlacesCommandField: View {
    @State private var command = ""
    @State private var saved = ""
    @State private var link = try? ZerodLink.open()
    @FocusState private var focused: Bool

    var body: some View {
        PromptField(prompt: "Command", text: $command, label: "Task places command", dialog: true).frame(width: 260)
            .focused($focused)
            .onSubmit(save)
            .onChange(of: focused) { if !focused { save() } }
            .task { if let current = try? await link?.placesCommand() { command = current; saved = current } }
    }

    private func save() {
        let command = command
        guard command != saved else { return }
        saveSetting { [link] in
            try await link?.setPlacesCommand(command)
            saved = command
        }
    }
}

/// Settings › Browsers: the browsers agents use, each task in tabs of its own. Zero for Chrome is set up by hand (the
/// native host's manifest, then the extension loaded unpacked); Firefox Developer Edition needs nothing, as Zero opens
/// it under remote control and installs its extension itself. The sites no task may use are every browser's.
private struct BrowserRows: View {
    let workspace: Workspace
    @State private var connected: [String]?
    @State private var folder: String?
    @State private var blocked: [String] = []
    @State private var dialogs = false
    @State private var adding = ""
    /// Safari tried: nil not yet, "" fine, else why not.
    @State private var safari: String?
    @State private var trying = false
    @State private var opening = false
    @State private var firefoxError: String?
    @AppStorage(LinksOpenIn.key) private var openLinksIn = LinksOpenIn.development
    @State private var panelHosts = UserDefaults.standard.stringArray(forKey: LinksOpenIn.hostsKey) ?? []
    @State private var addingHost = ""

    private var chromes: [String]? { connected?.filter { $0 != "Firefox" } }
    private var firefox: Bool { connected?.contains("Firefox") == true }

    var body: some View {
        Sections {
            SettingsSection(title: "Side panel") {
                Rows {
                    SettingRow(.openLinksIn) {
                        SettingChoice(
                            id: "openLinksIn",
                            choices: [
                                [
                                    ("Local in the side panel", LinksOpenIn.development), ("Side panel", .panel),
                                    ("Default browser", .browser),
                                ]
                            ],
                            selection: $openLinksIn,
                            detail: {
                                switch $0 {
                                case .development: "Development addresses in the side panel, the rest in the default browser."
                                case .panel: "Every link in the task's side panel."
                                case .browser: "Every link in the default browser."
                                }
                            }
                        )
                        .tip("Option-click opens a link in the other place.")
                    }
                    if openLinksIn == .development {
                        SettingRow(.panelHosts) { EmptyView() }
                        ForEach(panelHosts, id: \.self) { host in
                            BlockedSiteRow(site: host, removeTip: "Open it in the default browser", inRows: true) {
                                savePanelHosts(panelHosts.filter { $0 != host })
                            }
                        }
                        AddRowField(label: "Add a host", prompt: "Add a host, such as staging.acme.com", text: $addingHost) {
                            let host = addingHost.trimmingCharacters(in: .whitespaces).lowercased()
                            addingHost = ""
                            if !host.isEmpty, !panelHosts.contains(host) { savePanelHosts(panelHosts + [host]) }
                        }
                        .frame(height: 44)
                    }
                }
            }
            // One card, a row a browser: each row names its own browser.
            SettingsSection(title: "Agents' browsers") {
                VStack(alignment: .leading, spacing: 8) {
                    Rows {
                        SettingRow(
                            .chrome,
                            detail: chromes.map {
                                $0.isEmpty
                                    ? "Not connected"
                                    : "Connected. Each task works in tabs of its own."
                            }
                        ) {
                            DialogButton(title: chromes?.isEmpty == false ? "Set up again" : "Set up", size: .compact, action: setUp)
                        }
                        SettingRow(
                            .firefox, detail: firefoxError ?? (firefox ? "Under Zero's remote control, with your sign-ins." : nil)
                        ) {
                            if firefox {
                                Text("Connected").font(.system(size: 12)).foregroundStyle(.secondary)
                            } else if opening {
                                Spinner().frame(width: 12, height: 12)
                            } else {
                                DialogButton(title: "Open", size: .compact) { openFirefox() }
                            }
                        }
                        SettingRow(
                            .safari, detail: safari.map { $0.isEmpty ? "Working. Comparisons get a signed-out Safari window." : $0 }
                        ) {
                            if trying {
                                Spinner().frame(width: 12, height: 12)
                            } else {
                                DialogButton(title: "Open", size: .compact) { trySafari() }
                            }
                        }
                    }
                    if let folder {
                        Text(
                            "In Chrome's Extensions page (open now): turn on Developer mode, choose Load unpacked, and pick the folder Finder shows (\((folder as NSString).abbreviatingWithTildeInPath)). Zero for Chrome connects by itself."
                        )
                        .font(.system(size: 12)).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                        .textSelection(.enabled)
                    }
                }
            }
            SettingsSection(title: "Dialogs") {
                Rows {
                    SettingRow(.pageDialogs) {
                        // Its state as a pill beside the switch, not words in its title.
                        HStack(spacing: 8) {
                            StatePill(text: "Experimental", color: Theme.quiet)
                            Switch(
                                isOn: Binding(
                                    get: { dialogs },
                                    set: { on in
                                        dialogs = on
                                        Task { await workspace.replaceDialogs(on) }
                                    }))
                        }
                    }
                }
            }
            SettingsSection(title: "Blocked sites") { sites }
        }
        .task {
            blocked = await workspace.blockedSites()
            dialogs = await workspace.replacesDialogs()
            while !Task.isCancelled {
                connected = await workspace.browsers()
                try? await Task.sleep(for: .seconds(3))
            }
        }
    }

    private func openFirefox() {
        opening = true
        firefoxError = nil
        Task {
            firefoxError = await workspace.openFirefox()
            connected = await workspace.browsers()
            opening = false
        }
    }

    /// The sites no task may use, in every browser: one a row, removed from its row, added from the last.
    private var sites: some View {
        VStack(alignment: .leading, spacing: 8) {
            VStack(spacing: 0) {
                ForEach(blocked, id: \.self) { site in
                    BlockedSiteRow(site: site) { saveSites(blocked.filter { $0 != site }) }
                    Hairline()
                }
                AddRowField(label: "Add a site", prompt: "Add a site, such as bank.com", text: $adding) {
                    let site = adding.trimmingCharacters(in: .whitespaces).lowercased()
                    guard !site.isEmpty, !blocked.contains(site) else { adding = ""; return }
                    saveSites(blocked + [site])
                    adding = ""
                }
                .padding(.horizontal, 18).frame(height: 44)
            }
            .bleedingCard()
        }
    }

    private func savePanelHosts(_ hosts: [String]) {
        panelHosts = hosts
        UserDefaults.standard.set(hosts, forKey: LinksOpenIn.hostsKey)
    }

    private func saveSites(_ sites: [String]) {
        blocked = sites
        Task { await workspace.saveBlockedSites(sites) }
    }

    private func trySafari() {
        trying = true
        Task {
            safari = await workspace.checkSafari() ?? ""
            trying = false
        }
    }

    private func setUp() {
        Task {
            guard let path = await workspace.browserSetup() else { return }
            folder = path
            NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
            if let chrome = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.google.Chrome"),
                let page = URL(string: "chrome://extensions")
            {
                NSWorkspace.shared.open([page], withApplicationAt: chrome, configuration: NSWorkspace.OpenConfiguration()) { _, _ in }
            }
        }
    }
}

/// A blocked site's (or a side panel host's) row: its name and its one action, a trash that asks again in the row.
private struct BlockedSiteRow: View {
    let site: String
    var removeTip = "Unblock it"
    /// In a card's Rows, which already inset it.
    var inRows = false
    let remove: () -> Void
    @State private var removing = false
    var body: some View {
        HStack {
            Text(site).lineLimit(1).truncationMode(.middle).cutTip(site).font(.system(size: 13, weight: .medium))
            Spacer()
            if removing {
                RowConfirm(action: "Remove", tip: removeTip, cancel: { removing = false }) {
                    removing = false
                    remove()
                }
            } else {
                // A ⋯ as every list in Settings has, even with one item.
                RowMoreMenu(id: "site-\(inRows ? "host" : "blocked")-\(site)") { [[("remove", "Remove…", "trash", { removing = true })]] }
            }
        }
        .padding(.leading, inRows ? 0 : 18).padding(.trailing, inRows ? -8 : 10).frame(height: 44)
        .contentShape(Rectangle())
    }
}

/// A list's last row that adds to it: a plus and a field (`PromptField`); the plus focuses it.
private struct AddRowField: View {
    let label: String
    let prompt: String
    @Binding var text: String
    let submit: () -> Void
    @FocusState private var focused: Bool

    var body: some View {
        HStack(spacing: 10) {
            Button {
                focused = true
            } label: {
                NucleoIcon("plus", size: 13).foregroundStyle(.secondary).frame(width: 16, height: 28).contentShape(Rectangle())
            }
            .buttonStyle(.plain).accessibilityHidden(true)
            PromptField(prompt: prompt, text: $text, label: label).focused($focused).onSubmit(submit)
        }
    }
}

/// A form's error at the left end of its button row, on the buttons' baseline: one line, cut at its end (the whole on
/// hover). It adds no height and moves no field; with none, it holds nothing. The row: `HStack(alignment:
/// .firstTextBaseline, spacing: 8) { FormError(text:); Spacer(minLength: 12); buttons }`.
/// A switch in a dialog or form, under its `DialogPart` title: its line and the switch in a 32 pt row-grey tray.
/// `unavailable`: why it can't be changed now; it shows off, dimmed, the reason on hover (the tray stays).
struct SwitchTray: View {
    let text: String
    @Binding var isOn: Bool
    var unavailable: String? = nil
    /// In from the tray's row to its text: under a workspace's icon grid, `CheckRow.gridInset(_:)`.
    var inset: CGFloat = 9

    var body: some View {
        HStack(spacing: 8) {
            Text(text).font(.system(size: 13)).lineLimit(1).cutTip(text)
            Spacer(minLength: 8)
            Switch(isOn: $isOn)
        }
        .disabled(unavailable != nil).opacity(unavailable == nil ? 1 : 0.5).tip(unavailable ?? "")
        .padding(.horizontal, inset).frame(height: 32)
        .padding(4).background(Theme.row, in: RoundedRectangle(cornerRadius: 10))
    }
}

/// A form dialog's one width (a confirm's is 340). The one wide form is the MCP server's, at 520: its environment and
/// header rows hold a name, where it's kept and its value side by side.
enum FormDialog { static let width: CGFloat = 440 }

struct FormError: View {
    let text: String?

    var body: some View {
        Text(text ?? "").lineLimit(1).truncationMode(.tail).cutTip(text ?? "")
            .font(.system(size: 12)).foregroundStyle(Theme.errorText)
    }
}

/// Every text field's prompt, in `.tertiary` under the field while it's empty: a field's own prompt draws near the
/// primary colour (probed: grey 81 on white, styled tertiary or not), so an empty field read as filled in. Plain, or
/// in the dialog style (`dialog`), whose text starts 10 in. Its accessibility label is `label`, else the prompt.
struct PromptField: View {
    let prompt: String
    @Binding var text: String
    var label: String? = nil
    var secure = false
    var dialog = false
    var font = Font.system(size: 13)
    /// Vertical: the field grows with its lines, or holds them (`reservesSpace`). Its prompt shows only while empty, on
    /// the first line: at the top, the dialog field's 7 pt in.
    var axis = Axis.horizontal

    var body: some View {
        styled
            .accessibilityLabel(label ?? prompt)
            .overlay(alignment: axis == .vertical ? .topLeading : .leading) {
                if text.isEmpty {
                    Text(prompt).font(font).foregroundStyle(.tertiary).lineLimit(1)
                        .padding(.leading, dialog ? 10 : 0).padding(.top, axis == .vertical && dialog ? 7 : 0)
                        .allowsHitTesting(false).accessibilityHidden(true)
                }
            }
    }

    @ViewBuilder private var styled: some View {
        if dialog {
            field.textFieldStyle(.dialog)
        } else {
            field.textFieldStyle(.plain).font(font)
        }
    }

    @ViewBuilder private var field: some View {
        if secure {
            SecureField("", text: $text)
        } else if axis == .vertical {
            TextField("", text: $text, axis: .vertical)
        } else {
            TextField("", text: $text)
        }
    }
}

private struct PluginRow: View {
    /// nil while it is being changed.
    @State private var plugin: Bool? = ClaudePlugin.isInstalled
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Rows {
                SettingRow(.plugin) {
                    if let plugin {
                        Switch(
                            isOn: Binding(
                                get: { plugin },
                                set: { on in
                                    self.plugin = nil
                                    error = nil
                                    Task {
                                        if on {
                                            error = await ClaudePlugin.install() ?? AgentMCP.install()
                                        } else {
                                            await ClaudePlugin.uninstall()
                                            AgentMCP.uninstall()
                                        }
                                        self.plugin = ClaudePlugin.isInstalled
                                    }
                                }))
                    } else {
                        Spinner().frame(width: 12, height: 12)
                    }
                }
            }
            if let error { Text(error).font(.system(size: 12)).foregroundStyle(.secondary).lineLimit(3).textSelection(.enabled) }
        }
    }
}

/// The folders Zero's own agents start in. Each runs in a terminal of its own, so it keeps running whether or not
/// Zero is open.
/// Projects: where agents start. Each folder a row with a name of the user's choosing (its own until then); what's done to one, in its menu.
/// A project in Settings › Workspaces, as a workspace's row is: its ⋯ has Rename…, Show in Finder and Remove…, which
/// asks in the row first. A joined Mac's projects are its own: their ⋯ stays off.
private struct ProjectRow: View {
    let folder: String
    let tip: String
    let enabled: Bool
    let rename: () -> Void
    let remove: () -> Void
    @State private var removing = false

    var body: some View {
        HStack(spacing: 10) {
            NucleoIcon("folder", size: 15).foregroundStyle(.secondary).frame(width: 18)
            Text(Projects.name(of: folder)).font(.system(size: 13, weight: .medium)).lineLimit(1).tip(tip)
            Spacer(minLength: 8)
            if removing {
                RowConfirm(action: "Remove", tip: "Its folder stays where it is; new tasks can't start in it", cancel: { removing = false })
                {
                    removing = false
                    remove()
                }
            } else {
                RowMoreMenu(id: "folder-\(folder)") {
                    [
                        [
                            ("rename", "Rename…", "pen", rename),
                            (
                                "finder", "Show in Finder", "folder",
                                { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: folder)]) }
                            ),
                        ],
                        [("remove", "Remove…", "trash", { removing = true })],
                    ]
                }
                .disabled(!enabled)
            }
        }
        .padding(.leading, 18).padding(.trailing, 10).frame(height: 44)
    }
}

private struct FoldersPage: View {
    let inbox: InboxController
    @State private var folders = Projects.folders
    @State private var renaming: Folder?
    /// Bumped when a name changes: the rows read names from UserDefaults.
    @State private var named = 0

    private struct Folder: Identifiable { let path: String; var id: String { path } }
    /// A joined Mac's agents: its projects, shown as it has them; changed only there (saved here, they'd be this Mac's).
    private var host: JoinedMac? { Joined.current }
    private var addTip: String {
        guard let host else { return "" }
        return "\(host.name)'s projects: add them there"
    }
    private func rowTip(_ folder: String) -> String {
        guard let host else { return (folder as NSString).abbreviatingWithTildeInPath }
        return "On \(host.name): \(folder)"
    }

    var body: some View {
        Sections {
            SettingsSection(
                title: "Projects",
                accessory: AnyView(
                    GhostButton(title: "Add folder…", icon: "plus", action: addFolders).disabled(host != nil).tip(addTip))
            ) {
                card(empty: folders.isEmpty) {
                    ForEach(Array(folders.enumerated()), id: \.element) { index, folder in
                        if index > 0 { Hairline() } // edge to edge, as the row's hover fill is
                        ProjectRow(
                            folder: folder, tip: rowTip(folder), enabled: host == nil, rename: { renaming = Folder(path: folder) },
                            remove: { save(folders.filter { $0 != folder }) })
                    }
                }
                .id(named)
            }
        }
        .zeroDialog(item: $renaming) { folder in
            NameSheet(title: "Rename \(Projects.name(of: folder.path))", name: Projects.name(of: folder.path), action: "Rename") { name in
                Projects.setName(name, for: folder.path)
                named += 1
                inbox.loadSpawnChoices(force: true)
            }
        }
    }

    private func card<Content: View>(empty: Bool, @ViewBuilder rows: () -> Content) -> some View {
        VStack(spacing: 0) {
            if empty {
                Text("None yet").font(.system(size: 13)).foregroundStyle(.secondary).frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 18).frame(height: 44)
            }
            rows()
        }
        .bleedingCard()
    }

    private func addFolders() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true; panel.canChooseFiles = false; panel.canCreateDirectories = true
        panel.allowsMultipleSelection = true
        if panel.runModal() == .OK { save(folders + panel.urls.map(\.path).filter { !folders.contains($0) }) }
    }

    private func save(_ list: [String]) {
        folders = list
        UserDefaults.standard.set(list, forKey: Projects.key)
        inbox.loadSpawnChoices(force: true)
    }
}

/// A change to one of zerod's settings. On a joined Mac, one it refuses (that Mac lets this one work, not set it up)
/// is said in the window's toast, as Zero's other failures are, and `undo` puts back what the page shows. On this Mac,
/// as before.
@MainActor func saveSetting(_ save: @escaping @MainActor () async throws -> Void, undo: @escaping @MainActor () -> Void = {}) {
    Task { @MainActor in
        do { try await save() } catch {
            guard let host = Joined.current else { return }
            undo()
            (NSApp.delegate as? AppDelegate)?.workspace?.lastError = "\(host.name) didn't take the change: \(error.localizedDescription)"
        }
    }
}

/// Click, press a combination, done. Stores the key code and Carbon modifiers the hotkey needs.
struct HotKeyRecorder: View {
    @Bindable var settings: Settings
    /// Settings gives the button a 120 pt floor; onboarding lets it hug its label so it sits flush right.
    var minWidth: CGFloat? = 120
    @State private var recording = false
    @State private var monitor: Any?

    var body: some View {
        Button(recording ? "Press keys…" : settings.hotKeyLabel) {
            recording ? stop() : start()
        }
        .frame(minWidth: minWidth)
    }

    private func start() {
        recording = true
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            if event.keyCode == 53 { stop(); return nil }
            let flags = event.modifierFlags.intersection([.command, .option, .control, .shift])
            guard !flags.isEmpty else { return nil }
            var carbon = 0
            if flags.contains(.command) { carbon |= cmdKey }
            if flags.contains(.option) { carbon |= optionKey }
            if flags.contains(.control) { carbon |= controlKey }
            if flags.contains(.shift) { carbon |= shiftKey }
            settings.hotKeyLabel = label(flags: flags, event: event)
            settings.hotKeyModifiers = carbon
            settings.hotKeyCode = Int(event.keyCode)
            stop()
            return nil
        }
    }

    private func stop() {
        recording = false
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
    }

    private func label(flags: NSEvent.ModifierFlags, event: NSEvent) -> String {
        var parts: [String] = []
        if flags.contains(.control) { parts.append("⌃") }
        if flags.contains(.option) { parts.append("⌥") }
        if flags.contains(.shift) { parts.append("⇧") }
        if flags.contains(.command) { parts.append("⌘") }
        let names: [Int: String] = [
            kVK_Space: "Space", kVK_Return: "Return", kVK_Tab: "Tab", kVK_Delete: "Delete",
            kVK_UpArrow: "↑", kVK_DownArrow: "↓", kVK_LeftArrow: "←", kVK_RightArrow: "→",
        ]
        let key = names[Int(event.keyCode)] ?? (event.charactersIgnoringModifiers ?? "?").uppercased()
        return parts.joined() + " " + key
    }
}

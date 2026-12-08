import AppKit

/// A Mac app's menus. The page's own items (New Task, Settings, Go to, Back) go to the page as `menu` events, and are
/// on only once the page answers the bridge (Back only where the page has somewhere to go back to). Edit is AppKit's own,
/// through the responder chain, which the web view answers.
@MainActor enum Menus {
    static func make() -> NSMenu {
        let bar = NSMenu()
        bar.addItem(sub("Zero", [
            NSMenuItem(title: "About Zero", action: #selector(NSApplication.orderFrontStandardAboutPanel(_:)), keyEquivalent: ""),
            .separator(),
            page("Settings", "settings", ","),
            .separator(),
            services(),
            .separator(),
            NSMenuItem(title: "Hide Zero", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h"),
            key(NSMenuItem(title: "Hide Others", action: #selector(NSApplication.hideOtherApplications(_:)), keyEquivalent: "h"), [.command, .option]),
            NSMenuItem(title: "Show All", action: #selector(NSApplication.unhideAllApplications(_:)), keyEquivalent: ""),
            .separator(),
            NSMenuItem(title: "Quit Zero", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q"),
        ]))
        bar.addItem(sub("File", [
            page("New Task", "new", "n"),
            .separator(),
            NSMenuItem(title: "Close Window", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w"),
        ]))
        bar.addItem(sub("Edit", [
            NSMenuItem(title: "Undo", action: Selector(("undo:")), keyEquivalent: "z"),
            key(NSMenuItem(title: "Redo", action: Selector(("redo:")), keyEquivalent: "z"), [.command, .shift]),
            .separator(),
            NSMenuItem(title: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x"),
            NSMenuItem(title: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c"),
            NSMenuItem(title: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v"),
            key(NSMenuItem(title: "Paste and Match Style", action: #selector(NSTextView.pasteAsPlainText(_:)), keyEquivalent: "v"), [.command, .option, .shift]),
            NSMenuItem(title: "Delete", action: #selector(NSText.delete(_:)), keyEquivalent: ""),
            NSMenuItem(title: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a"),
            .separator(),
            // The web view's own find bar, through AppKit's text finder actions (each item's tag says which).
            sub("Find", [
                find("Find", .showFindInterface, "f"),
                find("Find Next", .nextMatch, "g"),
                key(find("Find Previous", .previousMatch, "g"), [.command, .shift]),
                find("Use Selection for Find", .setSearchString, "e"),
            ]),
        ]))
        bar.addItem(sub("View", [
            page("Go To", "find", "k"),
            page("Back", "back", "["),
            page("Forward", "forward", "]"),
            .separator(),
            // ⌘1 to ⌘8 the sidebar's tasks top to bottom, ⌘9 the last, as a browser's tabs; ⌥1 to ⌥9 the rail's
            // workspaces (the key itself is Mouse's, so a field never types it; the items show it and take clicks).
            sub("Tasks", (0..<8).map { indexed("Task \($0 + 1)", "task", $0, "\($0 + 1)", .command) }
                + [indexed("Last Task", "task", -1, "9", .command)]),
            sub("Workspaces", (0..<9).map { indexed("Workspace \($0 + 1)", "workspace", $0, "\($0 + 1)", .option) }),
            .separator(),
            target(NSMenuItem(title: "Reload Page", action: #selector(Shell.reload(_:)), keyEquivalent: "r")),
            .separator(),
            key(NSMenuItem(title: "Enter Full Screen", action: #selector(NSWindow.toggleFullScreen(_:)), keyEquivalent: "f"), [.command, .control]),
        ]))
        let window = sub("Window", [
            NSMenuItem(title: "Minimize", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m"),
            NSMenuItem(title: "Zoom", action: #selector(NSWindow.performZoom(_:)), keyEquivalent: ""),
            .separator(),
            NSMenuItem(title: "Bring All to Front", action: #selector(NSApplication.arrangeInFront(_:)), keyEquivalent: ""),
        ])
        bar.addItem(window)
        NSApp.windowsMenu = window.submenu
        return bar
    }

    private static func sub(_ title: String, _ items: [NSMenuItem]) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        let menu = NSMenu(title: title)
        items.forEach(menu.addItem)
        item.submenu = menu
        return item
    }

    private static func find(_ title: String, _ action: NSTextFinder.Action, _ key: String) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: #selector(NSResponder.performTextFinderAction(_:)), keyEquivalent: key)
        item.tag = action.rawValue
        return item
    }

    private static func hidden(_ item: NSMenuItem) -> NSMenuItem {
        item.isHidden = true
        item.allowsKeyEquivalentWhenHidden = true
        return item
    }

    private static func key(_ item: NSMenuItem, _ mask: NSEvent.ModifierFlags) -> NSMenuItem {
        item.keyEquivalentModifierMask = mask
        return item
    }

    private static func target(_ item: NSMenuItem) -> NSMenuItem {
        item.target = Shell.shared
        return item
    }

    /// An item the page carries out: its `menu` event names it.
    private static func page(_ title: String, _ name: String, _ key: String) -> NSMenuItem {
        let item = target(NSMenuItem(title: title, action: #selector(Shell.menu(_:)), keyEquivalent: key))
        item.representedObject = name
        return item
    }

    /// An item for the page's `index`th task or workspace (-1: the last).
    private static func indexed(_ title: String, _ name: String, _ index: Int, _ key: String, _ mask: NSEvent.ModifierFlags) -> NSMenuItem {
        let item = self.key(target(NSMenuItem(title: title, action: #selector(Shell.indexed(_:)), keyEquivalent: key)), mask)
        item.representedObject = name
        item.tag = index
        return item
    }

    private static func services() -> NSMenuItem {
        let item = NSMenuItem(title: "Services", action: nil, keyEquivalent: "")
        item.submenu = NSMenu(title: "Services")
        NSApp.servicesMenu = item.submenu
        return item
    }
}

import AppKit
import ShellRules
import UserNotifications

/// One window, the page in it. Closing it hides it (the page keeps running: its notifications and the Dock's count);
/// the Dock opens it again.
@MainActor final class App: NSObject, NSApplicationDelegate, NSWindowDelegate {
    let window = NSWindow(
        contentRect: NSRect(x: 0, y: 0, width: 1280, height: 820),
        styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView], backing: .buffered,
        defer: false)

    func applicationDidFinishLaunching(_ note: Notification) {
        NSApp.mainMenu = Menus.make()
        Mouse.watch()
        window.title = "Zero"
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        // An empty compact toolbar: a 38 px band, as ZeroApp's (WorkspaceWindow), where the page draws its title bar
        // beside the traffic lights (Shell.band).
        window.toolbar = NSToolbar()
        window.toolbarStyle = .unifiedCompact
        window.isReleasedWhenClosed = false
        window.tabbingMode = .disallowed
        // Never narrower than the page's wide layout (48rem): a Mac window doesn't turn into the phone's list.
        window.minSize = NSSize(width: 800, height: 560)
        window.delegate = self
        window.center()
        window.setFrameAutosaveName("Zero")
        UNUserNotificationCenter.current().delegate = Notes.delegate
        window.makeKeyAndOrderFront(nil)
        NSApp.activate()
        // The sidebar's material behind the whole window, as Mail's and Notes': the page draws its own background
        // except where it lets this show through (its sidebar, under [data-mac]).
        let backdrop = NSVisualEffectView()
        backdrop.material = .sidebar
        backdrop.blendingMode = .behindWindow
        backdrop.state = .followsWindowActiveState
        window.contentView = backdrop
        Task {
            let page = await Shell.shared.start()
            page.frame = backdrop.bounds
            page.autoresizingMask = [.width, .height]
            backdrop.addSubview(page)
        }
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        show()
        return false
    }

    // The Dock's menu: New Task, then the tasks that need the user (as the page lists them), each opening its task.
    func applicationDockMenu(_ sender: NSApplication) -> NSMenu? {
        let menu = NSMenu()
        menu.addItem(withTitle: "New Task", action: #selector(newTask(_:)), keyEquivalent: "").target = self
        let needs = Shell.shared.needs
        if !needs.isEmpty { menu.addItem(.separator()) }
        for task in needs {
            let item = menu.addItem(withTitle: task.title, action: #selector(openTask(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = task.id
        }
        return menu
    }

    @objc private func newTask(_ item: NSMenuItem) {
        show()
        Shell.shared.tell(["type": "menu", "item": "new"])
    }

    @objc private func openTask(_ item: NSMenuItem) {
        guard let id = item.representedObject as? String else { return }
        show()
        Shell.shared.tell(["type": "open", "session": id])
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { false }

    func show() {
        window.makeKeyAndOrderFront(nil)
        NSApp.activate()
    }

    // zero:// links from other apps (a pad's link in a terminal, a pair link).
    func application(_ application: NSApplication, open urls: [URL]) {
        show()
        urls.forEach(Shell.shared.open)
    }

    // Inactive, a Mac window's selection and accents go grey: the page dims as the material behind it does.
    func windowDidBecomeKey(_ note: Notification) { Shell.shared.tell(["type": "key", "on": true]) }
    func windowDidResignKey(_ note: Notification) { Shell.shared.tell(["type": "key", "on": false]) }

    func windowDidEnterFullScreen(_ note: Notification) {
        Shell.shared.tell(["type": "fullscreen", "on": true])
        Shell.shared.chrome()
    }

    func windowDidExitFullScreen(_ note: Notification) {
        Shell.shared.tell(["type": "fullscreen", "on": false])
        Shell.shared.chrome()
    }
}

MainActor.assumeIsolated {
    let delegate = App()
    NSApplication.shared.delegate = delegate
    NSApplication.shared.setActivationPolicy(.regular)
    NSApplication.shared.run()
}

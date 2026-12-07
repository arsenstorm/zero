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
        window.title = "Zero"
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        // An empty unified toolbar: the traffic lights sit lower and further in, as in Mail and Notes, over the page's
        // sidebar (the page leaves them room).
        window.toolbar = NSToolbar()
        window.toolbarStyle = .unified
        window.isReleasedWhenClosed = false
        window.tabbingMode = .disallowed
        window.minSize = NSSize(width: 480, height: 400)
        window.delegate = self
        window.center()
        window.setFrameAutosaveName("Zero")
        UNUserNotificationCenter.current().delegate = Notes.delegate
        window.makeKeyAndOrderFront(nil)
        NSApp.activate()
        Task { window.contentView = await Shell.shared.start() }
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        show()
        return false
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

    func windowDidEnterFullScreen(_ note: Notification) { Shell.shared.tell(["type": "fullscreen", "on": true]) }
    func windowDidExitFullScreen(_ note: Notification) { Shell.shared.tell(["type": "fullscreen", "on": false]) }
}

MainActor.assumeIsolated {
    let delegate = App()
    NSApplication.shared.delegate = delegate
    NSApplication.shared.setActivationPolicy(.regular)
    NSApplication.shared.run()
}

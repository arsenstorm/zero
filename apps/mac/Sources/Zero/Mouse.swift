import AppKit
import ShellRules

/// What the mouse does that the page can't see: its side buttons (3 back, 4 forward, on release) and swipes step as a
/// browser's do, as View › Back and Forward; and the last left press, which a `drag` from the page moves the window from.
/// An app-wide monitor, as WebKit's own inner view takes the window's mouse events, not the web view. Side buttons
/// are swallowed, press and release, so WebKit and the page never see them: one press, one step. And ⌥1 to ⌥9.
@MainActor enum Mouse {
    private(set) static var pressed: NSEvent?

    static func watch() {
        NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .otherMouseDown, .otherMouseUp, .keyDown, .swipe]) { event in
            log(event)
            guard let window = Shell.shared.window, event.window === window else { return event }
            switch event.type {
            case .leftMouseDown: pressed = event
            case .otherMouseDown where side(event) != nil: return nil
            case .otherMouseUp:
                guard let name = side(event) else { return event }
                Shell.shared.step(name)
                return nil
            // A mouse whose software turns its side buttons into swipes (and a trackpad set to swipe between pages
            // with three fingers): +x back, -x forward, as WebKit's own swipe takes them; one step each, a 0 nothing.
            case .swipe:
                if event.deltaX != 0 { Shell.shared.step(event.deltaX > 0 ? "back" : "forward") }
                return nil
            // ⌥1 to ⌥9: the rail's workspaces, before WebKit, so a field never types ¡™£ for them (workspaceKey).
            case .keyDown:
                let held = event.modifierFlags.intersection([.command, .control, .option, .shift])
                guard let index = workspaceKey(keyCode: event.keyCode, optionAlone: held == .option, typed: event.characters)
                else { return event }
                Shell.shared.go("workspace", index)
                return nil
            default: break
            }
            return event
        }
    }

    private static func side(_ event: NSEvent) -> String? {
        switch event.buttonNumber {
        case 3: "back"
        case 4: "forward"
        default: nil
        }
    }

    /// `defaults write dev.withzero.mac logButtons -bool true`: what a mouse sends, one line each, to
    /// ~/Library/Logs/Zero for Mac/buttons.log: its buttons, swipes, and keys pressed with ⌘ (a mouse's software may
    /// send ⌘[ or a swipe for its back button). Never a key typed without ⌘.
    private static func log(_ event: NSEvent) {
        guard UserDefaults.standard.bool(forKey: "logButtons") else { return }
        let line: String
        switch event.type {
        case .otherMouseDown, .otherMouseUp: line = "\(event.type == .otherMouseDown ? "down" : "up") button \(event.buttonNumber)"
        case .swipe: line = "swipe x \(event.deltaX) y \(event.deltaY)"
        case .keyDown where event.modifierFlags.contains(.command):
            line = "key ⌘\(event.charactersIgnoringModifiers ?? "") code \(event.keyCode) flags \(event.modifierFlags.rawValue)"
        default: return
        }
        let folder = FileManager.default.homeDirectoryForCurrentUser.appending(path: "Library/Logs/Zero for Mac")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appending(path: "buttons.log")
        let text = Data("\(Date.now.ISO8601Format()) \(line)\n".utf8)
        if let handle = try? FileHandle(forWritingTo: file) {
            handle.seekToEndOfFile()
            handle.write(text)
            try? handle.close()
        } else {
            try? text.write(to: file)
        }
    }
}

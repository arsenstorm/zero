#if ZERO_DEV
    import AppKit
    import PDFKit
    import SwiftUI
    import ZeroBrowserHost
    import ZeroCore

    /// Zero Dev's end-to-end checks (`--e2e <folder>`, dev builds only): Zero Dev drives its own workspace window, on a
    /// task its own zerod takes in (offline and paused: no agent runs), with events posted to itself (never the user's
    /// mouse or keyboard) and without becoming the active app. Pages are read back through the DevTools protocol. Links leave for nowhere (LinearLinks.left), the open panel is answered
    /// here (PageQuestions.devFiles), downloads land in ~/.zero-dev/downloads. Results: <folder>/results.md and
    /// results.json, the log as it goes in log.txt; then Zero Dev quits.
    @MainActor
    final class DevE2E {
        let app: AppDelegate
        let out: URL
        var task = ""
        var results: [(name: String, ok: Bool, how: String, evidence: String)] = []

        init(_ app: AppDelegate, out: URL) {
            self.app = app
            self.out = out
        }

        static func run(_ app: AppDelegate) {
            let args = CommandLine.arguments
            let folder = args.firstIndex(of: "--e2e").flatMap { args.indices.contains($0 + 1) ? args[$0 + 1] : nil }
            let e2e = DevE2E(app, out: URL(fileURLWithPath: folder ?? Paths.dir.appendingPathComponent("e2e").path))
            Task { @MainActor in await e2e.run() }
        }

        // MARK: Results

        /// `how`: "event" when posted events drove it through Zero's own handling, "call" when a function was called.
        func check(_ name: String, _ ok: Bool, _ evidence: String, how: String = "event") {
            results.append((name, ok, how, evidence))
            let line = "\(ok ? "PASS" : "FAIL") \(name): \(evidence)\n"
            let log = out.appendingPathComponent("log.txt")
            if let h = try? FileHandle(forWritingTo: log) {
                h.seekToEndOfFile(); h.write(Data(line.utf8)); try? h.close()
            } else {
                try? line.write(to: log, atomically: true, encoding: .utf8)
            }
        }

        func finish() {
            let passed = results.filter(\.ok).count
            var md =
                "# Zero Dev end to end\n\n**\(passed) of \(results.count) checks pass.**\n\n| Check | Result | Driven by | Evidence |\n|---|---|---|---|\n"
            for r in results {
                md +=
                    "| \(r.name) | \(r.ok ? "pass" : "**fail**") | \(r.how) | \(r.evidence.replacingOccurrences(of: "|", with: "\\|").replacingOccurrences(of: "\n", with: " ")) |\n"
            }
            try? md.write(to: out.appendingPathComponent("results.md"), atomically: true, encoding: .utf8)
            let json: [String: Any] = ["passed": passed, "failed": results.count - passed, "total": results.count]
            if let d = try? JSONSerialization.data(withJSONObject: json) { try? d.write(to: out.appendingPathComponent("results.json")) }
            NSApp.terminate(nil)
        }

        // MARK: Helpers

        func pause(_ s: Double) async { try? await Task.sleep(for: .milliseconds(Int(s * 1000))) }

        var window: NSWindow? { app.workspaceWindow }
        var tabs: PanelTabs { Panels.shared.tabs(task) }
        var shownPage: WebPage? { tabs.shown.flatMap { WebPages.existing($0.id) } }

        /// The page's value for a script, through the DevTools protocol.
        func js(_ code: String, on page: WebPage? = nil) async -> Any? {
            guard let page = page ?? shownPage else { return nil }
            let json: String = await withCheckedContinuation { c in
                var done = false
                page.chromium.evaluate(code) { _, json in if !done { done = true; c.resume(returning: json) } }
                DispatchQueue.main.asyncAfter(deadline: .now() + 3) { if !done { done = true; c.resume(returning: "{}") } }
            }
            guard let d = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any],
                let r = d["result"] as? [String: Any]
            else { return nil }
            return r["value"]
        }

        func until(_ seconds: Double = 5, _ test: () async -> Bool) async -> Bool {
            for _ in 0..<Int(seconds * 10) {
                if await test() { return true }
                await pause(0.1)
            }
            return await test()
        }

        func waitFor(_ what: String, on page: WebPage? = nil, _ seconds: Double = 10) async -> Bool {
            await until(seconds) { (await js(what, on: page) as? Bool) == true }
        }

        /// A key, posted to Zero Dev's own queue: AppKit takes it to the key window and the menu as a typed one.
        func key(_ code: UInt16, _ chars: String, _ flags: NSEvent.ModifierFlags = []) async {
            let chars = flags.contains(.shift) ? chars.uppercased() : chars
            for type in [NSEvent.EventType.keyDown, .keyUp] {
                guard
                    let e = NSEvent.keyEvent(
                        with: type, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime,
                        windowNumber: window?.windowNumber ?? 0, context: nil, characters: chars, charactersIgnoringModifiers: chars,
                        isARepeat: false, keyCode: code)
                else { continue }
                NSApp.postEvent(e, atStart: false)
            }
            await pause(0.25)
        }

        /// A point in a view from its top left (as pages and text views count), in its window.
        func inWindow(_ view: NSView, _ p: CGPoint) -> NSPoint {
            view.convert(NSPoint(x: p.x, y: view.isFlipped ? p.y : view.bounds.height - p.y), to: nil)
        }

        /// A click (left or right) given to this view, down then up, as a key window gives it the hand's: the window is
        /// on no display, where AppKit passes no click on.
        func click(_ view: NSView, _ p: CGPoint, right: Bool = false, _ flags: NSEvent.ModifierFlags = []) async {
            guard let number = view.window?.windowNumber else { return }
            let types: [NSEvent.EventType] = right ? [.rightMouseDown, .rightMouseUp] : [.leftMouseDown, .leftMouseUp]
            let events = types.compactMap {
                NSEvent.mouseEvent(
                    with: $0, location: inWindow(view, p), modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime,
                    windowNumber: number, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
            }
            guard events.count == 2 else { return }
            if right {
                view.rightMouseDown(with: events[0])
                view.rightMouseUp(with: events[1])
            } else {
                view.mouseDown(with: events[0])
                view.mouseUp(with: events[1])
            }
            await pause(0.3)
        }

        /// Any of Zero Dev's windows seen on a display while the checks ran (sampled every half second).
        var seenOnScreen = Set<String>()
        func watchScreens() {
            Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self] _ in
                MainActor.assumeIsolated {
                    for w in NSApp.windows where w.isVisible && NSScreen.screens.contains(where: { $0.frame.intersects(w.frame) }) {
                        self?.seenOnScreen.insert("\(type(of: w)) \(w.title) \(w.frame) after \"\(self?.results.last?.0 ?? "the start")\"")
                    }
                    // Zero Dev Browser's too (its dialogs), from the window server, in its coordinates.
                    var count: UInt32 = 0
                    var displays = [CGDirectDisplayID](repeating: 0, count: 16)
                    CGGetActiveDisplayList(16, &displays, &count)
                    let screens = displays.prefix(Int(count)).map { CGDisplayBounds($0) }
                    let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
                    for info in all where (info[kCGWindowOwnerPID as String] as? Int32) == ChromiumEngine.engine.pid {
                        guard let b = (info[kCGWindowBounds as String] as? NSDictionary).flatMap({ CGRect(dictionaryRepresentation: $0) }),
                            screens.contains(where: { $0.intersects(b) })
                        else { continue }
                        let layer = info[kCGWindowLayer as String] as? Int ?? 0
                        self?.seenOnScreen.insert(
                            "Zero Dev Browser window \(b) layer \(layer) after \"\(self?.results.last?.0 ?? "the start")\"")
                    }
                }
            }
        }

        /// A click given to this view itself (its mouseDown, the mouseUp queued for its tracking), past the window's
        /// hit test: SwiftUI's hosting view answers that with itself over the views it embeds.
        func press(_ view: NSView, _ p: CGPoint, _ flags: NSEvent.ModifierFlags = []) async {
            guard let number = view.window?.windowNumber else { return }
            let events = [NSEvent.EventType.leftMouseDown, .leftMouseUp].compactMap {
                NSEvent.mouseEvent(
                    with: $0, location: inWindow(view, p), modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime,
                    windowNumber: number, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
            }
            guard events.count == 2 else { return }
            NSApp.postEvent(events[1], atStart: false)
            view.mouseDown(with: events[0])
            await pause(0.3)
        }

        /// The mouse's back (3) or forward (4) button over a view, posted to Zero Dev alone: a windowed event with the
        /// button number set through its CGEvent (NSEvent can't make one with a number of its own).
        func mouseButton(_ button: Int64, _ view: NSView, _ p: CGPoint) async -> Bool {
            guard let window = view.window,
                let made = NSEvent.mouseEvent(
                    with: .otherMouseDown, location: inWindow(view, p), modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                    windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1),
                let cg = made.cgEvent
            else { return false }
            cg.setIntegerValueField(.mouseEventButtonNumber, value: button)
            guard let e = NSEvent(cgEvent: cg), e.buttonNumber == Int(button) else { return false }
            NSApp.postEvent(e, atStart: false)
            await pause(0.3)
            return true
        }

        /// One browser tool, called through Zero Dev's zerod as an agent of this task calls it: its text and images.
        func agent(_ tool: String, _ args: [String: Any] = [:]) async -> (ok: Bool, text: String, images: Int) {
            guard let link = try? ZerodLink() else { return (false, "no zerod", 0) }
            defer { link.close() }
            do {
                let r = try await link.call("browserCall", ["session": task, "tool": tool, "args": args]) as? [String: Any]
                let content = r?["content"] as? [[String: Any]] ?? []
                return (
                    true, content.compactMap { $0["text"] as? String }.joined(separator: "\n"),
                    content.filter { $0["type"] as? String == "image" }.count
                )
            } catch { return (false, "\(error)", 0) }
        }

        /// Every tab closed, its page with it.
        func resetTabs() {
            for tab in tabs.tabs { SidePanel.close(tab.id, in: task) }
            Panels.shared.change(task) { $0 = PanelTabs() }
        }

        func views<T: NSView>(_ type: T.Type, in view: NSView?) -> [T] {
            guard let view else { return [] }
            return ((view as? T).map { [$0] } ?? []) + view.subviews.flatMap { views(type, in: $0) }
        }

        // MARK: Run

        func run() async {
            try? FileManager.default.createDirectory(at: out, withIntermediateDirectories: true)
            try? FileManager.default.removeItem(at: out.appendingPathComponent("log.txt"))
            // Never against the user's Zero: this bundle and a zerod under ~/.zero-dev, or nothing at all.
            let socket = ZerodLink.socket
            guard Bundle.main.bundleIdentifier == "com.arsen.zero.dev", socket.hasPrefix(Paths.dir.path), DevBuild.on else {
                check(
                    "Zero Dev runs on its own zerod", false, "bundle \(Bundle.main.bundleIdentifier ?? "?"), socket \(socket)", how: "call")
                return finish()
            }
            watchScreens()
            for _ in 0..<100 where app.workspace == nil || window == nil { await pause(0.1) }
            guard let workspace = app.workspace, let window else {
                check("Zero Dev opens its workspace window", false, "workspace \(app.workspace != nil), window \(window != nil)")
                return finish()
            }
            if CommandLine.arguments.contains("--gallery") {
                DevWindow.driven = true
                DevWindow.sighted = { [weak self] how in self?.check("Zero Dev's window stayed off every display", false, how, how: "event")
                }
                (window as? DevWindow)?.putBack("before the gallery")
                await pause(1.5)
                await gallery(workspace, window)
                let shown = NSApp.windows.filter { w in w.isVisible && NSScreen.screens.contains { $0.frame.intersects(w.frame) } }
                check(
                    "No Zero Dev window was on any display", shown.isEmpty && seenOnScreen.isEmpty,
                    "now: \(shown.map { "\(type(of: $0)) \($0.frame)" }); during: \(seenOnScreen)", how: "call")
                return finish()
            }
            guard let id = await adoptTask(), await until(10, { workspace.conversation(id) != nil }) else {
                check("Its zerod takes in a task for the checks", false, "no task")
                return finish()
            }
            task = id
            await workspace.pause([id])
            UserDefaults.standard.removeObject(forKey: LinksOpenIn.key)
            UserDefaults.standard.removeObject(forKey: LinksOpenIn.hostsKey)
            app.navigation.place = .task(id)
            app.navigation.pane = false
            DevWindow.driven = true
            // Found on a display: failed here at once, named by the check it came after (and put back by DevWindow).
            var sighted = false
            DevWindow.sighted = { [weak self] how in
                guard let self, !sighted else { return }
                sighted = true
                let after = results.last?.0 ?? "the start"
                check("Zero Dev's window stayed off every display", false, "\(how), after \"\(after)\"", how: "event")
            }
            (window as? DevWindow)?.putBack("before the checks")
            await pause(1.5)
            if CommandLine.arguments.contains("--drawn") {
                await messagesDrawn(workspace, window)
                await workspace.archive(task)
                return finish()
            }
            if CommandLine.arguments.contains("--memory") {
                await memory(workspace, window)
                await workspace.archive(task)
                return finish()
            }
            check(
                "The workspace window is key to Zero Dev, which never becomes the active app", window.isKeyWindow && !NSApp.isActive,
                "key \(window.isKeyWindow) (DevWindow), active \(NSApp.isActive)", how: "seam")
            check("Zero Browser is bundled in Zero Dev", ChromiumEngine.available, ChromiumEngine.app.path, how: "call")

            await optionKeys()
            await links(window)
            await chromiumBasics()
            await questions()
            await keys(window)
            await linkGroups(workspace, window)
            bareReferences(workspace)
            await effortSlider()
            await askPaste(window)
            await composerOverscroll(window)
            await agentDrives()
            await desktopDrives(window)
            await newTaskSuggestions(workspace, window)
            await history(window)
            await conversationEnd(workspace, window)
            await messagesDrawn(workspace, window)
            await runningStep(workspace, window)
            await deliveryLines(workspace, window)
            await codeFirst()
            await memory(workspace, window)
            await devices()
            check("Zero Dev never became the active app", !NSApp.isActive, "active \(NSApp.isActive)", how: "call")
            // Nothing of Zero Dev's on any display: its windows, panels and menus.
            let shown = NSApp.windows.filter { w in w.isVisible && NSScreen.screens.contains { $0.frame.intersects(w.frame) } }
            // Stationary too: Mission Control and App Exposé show any other window of the Space on the user's screen.
            let stays = window.collectionBehavior.contains(.stationary)
            check(
                "No Zero Dev window was on any display, and its window stays out of Mission Control",
                shown.isEmpty && seenOnScreen.isEmpty && stays,
                "now: \(shown.map { "\(type(of: $0)) \($0.frame)" }); during: \(seenOnScreen); stationary \(stays)", how: "call")
            resetTabs()
            await workspace.archive(task)
            finish()
        }

        /// A task in Zero Dev's zerod, taken in from a Claude Code session written here: offline, never resumed.
        /// `answers` more answers, each a few long paragraphs, make a conversation many pages tall.
        func adoptTask(label: String = "Zero Dev e2e", answers: Int = 0) async -> String? {
            guard let home = ProcessInfo.processInfo.environment["ZERO_DEV_HOME"] else { return nil }
            let cwd = Paths.dir.appendingPathComponent("e2e-task")
            try? FileManager.default.createDirectory(at: cwd, withIntermediateDirectories: true)
            let real = cwd.resolvingSymlinksInPath().path
            let folder = URL(fileURLWithPath: home).appendingPathComponent(
                ".claude/projects/" + String(real.map { $0.isASCII && ($0.isLetter || $0.isNumber) ? $0 : "-" }))
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let thread = UUID().uuidString.lowercased()
            let records: [[String: Any]] = [
                ["type": "user", "uuid": "u1", "message": ["role": "user", "content": "Zero Dev's end-to-end checks"]],
                [
                    "type": "assistant", "uuid": "a1",
                    "message": [
                        "role": "assistant",
                        "content": [
                            [
                                "type": "text",
                                "text":
                                    "Links: [GitHub PR](https://github.com/zero-e2e/repo/pull/1), [Local app](http://localhost:4321/e2e), [Docs page](https://docs.example.org/guide).",
                            ]
                        ],
                    ],
                ],
            ]
            let paragraph = String(repeating: "A line of an answer long enough to wrap across the conversation's column. ", count: 8)
            // A question each: a turn's answers before its last fold into its steps.
            let more: [[String: Any]] = (0..<answers).flatMap { i -> [[String: Any]] in
                [
                    ["type": "user", "uuid": "ask\(i)", "message": ["role": "user", "content": "Question \(i)"]],
                    [
                        "type": "assistant", "uuid": "more\(i)",
                        "message": [
                            "role": "assistant", "content": [["type": "text", "text": "\(i): " + paragraph + "\n\n" + paragraph]],
                        ],
                    ],
                ]
            }
            let text = (records + more).compactMap { try? JSONSerialization.data(withJSONObject: $0) }.map {
                String(decoding: $0, as: UTF8.self)
            }
            .joined(separator: "\n")
            try? text.write(to: folder.appendingPathComponent("\(thread).jsonl"), atomically: true, encoding: .utf8)
            guard let link = try? ZerodLink() else { return nil }
            defer { link.close() }
            let r =
                try? await link.call("adopt", ["thread": thread, "cwd": real, "label": label, "ticket": "ZD-1"]) as? [String: Any]
            return r?["session"] as? String
        }

        // MARK: Devices

        /// Settings › Devices' one list, by its model (build-dev/mesh/devices-prd.md): zerod's own list and refusals
        /// (Zero Dev's has no relay, so it makes no link), then Macs and phones seeded (no second Mac here) for the
        /// merge, the order, a Mac waiting for its code check, and the Add dialog.
        func devices() async {
            let network = Network.shared
            app.navigation.openSettings(SettingsView.Page.devices.rawValue)
            _ = await until(10) { network.members.contains(where: \.me) }
            let sections = Set(Setting.allCases.filter { $0.page == .devices }.map(\.section))
            check(
                "Devices has one section of devices and the relay, no old titles (R1)", sections == ["In this network", "Relay"],
                sections.sorted().joined(separator: ", "), how: "call")
            let mine = network.rows.filter(\.me)
            check(
                "The list holds this Mac once, first (R2, R3)",
                mine.count == 1 && network.rows.first?.me == true && mine.first?.detail == "This Mac",
                network.rows.map { "\($0.name): \($0.detail)" }.joined(separator: "; "), how: "call")
            network.open()
            _ = await until(5) { network.problem != nil }
            check(
                "Add device on a Mac with no relay says so, and offers no link",
                network.invite == nil && network.problem == "This Mac doesn't know where it's reached yet: its tunnel needs a relay",
                network.problem ?? "nothing said", how: "call")
            network.take("zero://pair?relay=wss://relay.example.invalid&mac=m&key=a2V5&code=000000")
            _ = await until(5) {
                network.busy == nil && network.problem != "This Mac doesn't know where it's reached yet: its tunnel needs a relay"
            }
            check(
                "An old Mac code goes to the old pairing, and its refusal is said",
                network.busy == nil && network.problem != nil && network.shown == nil,
                network.problem ?? "nothing said", how: "call")
            check(
                "The field takes a network link or an old Mac code, nothing else",
                Network.takes("zero://pair?relay=r&mac=m&key=a2V5&code=1&kind=machine")
                    && Network.takes("zero://pair?relay=r&mac=m&key=a2V5&code=1") && !Network.takes("482913"),
                "", how: "call")
            network.adding = false
            check("Closing Add device drops what it said", network.problem == nil && network.invite == nil, "", how: "call")
            if let me = mine.first {
                network.remove(me)
                _ = await until(5) { network.unremoved[me.id] != nil }
                check(
                    "This Mac can't remove itself, said on its row",
                    network.unremoved[me.id]?.hasPrefix("This Mac can't remove itself") == true,
                    network.unremoved[me.id] ?? "nothing said", how: "call")
            }
            let me = DeviceRows.Member(machine: "e2e-me", name: "Mac Studio", me: true, linked: false, mac: "e2e-me")
            network.devSeed = .init(
                members: [
                    me, .init(machine: "e2e-mini", name: "Mac mini", me: false, linked: true, mac: "e2e-mini"),
                    .init(machine: "e2e-iphone", name: "iPhone", me: false, linked: false, mac: nil, kind: .phone, device: "e2e-phone"),
                ],
                devices: [
                    .init(key: "e2e-phone", name: "iPhone", kind: .phone, mac: nil, online: true),
                    .init(key: "e2e-mini-old", name: "Mac mini", kind: .mac, mac: "e2e-mini", online: false),
                ],
                joined: [JoinedMac(relay: "wss://relay.example.invalid", mac: "e2e-mini", key: Data(), name: "Mac mini")],
                pairings: [.init(id: "e2e", name: nil, machine: "e2e-new0", network: true, check: "482913")],
                invite: .init(link: "zero://pair?relay=r&mac=m&key=a2V5&code=1&kind=machine", until: .now + 300),
                code: Tunnel.Invite(
                    relay: "wss://relay.example.invalid", mac: "e2e", key: Data(repeating: 7, count: 32), code: "000000",
                    meshKey: Data(repeating: 8, count: 32), meshCode: "111111"))
            _ = await until(5) { network.members.count == 3 }
            let rows = network.rows
            let mini = rows.first { $0.name == "Mac mini" }
            check(
                "A Mac in the network, paired and joined the old way is one row (R2)",
                rows.filter { $0.name == "Mac mini" }.count == 1 && mini?.member != nil && mini?.device != nil && mini?.joined != nil,
                rows.map(\.id).joined(separator: ", "), how: "call")
            let iphone = rows.filter { $0.name == "iPhone" }
            check(
                "A phone in the network and paired the old way is one row, Connected by either (phase 8)",
                iphone.count == 1 && iphone.first?.member == "e2e-iphone" && iphone.first?.device == "e2e-phone"
                    && iphone.first?.detail == "Connected",
                iphone.map { "\($0.id): \($0.detail)" }.joined(separator: "; "), how: "call")
            check(
                "This Mac, then Macs, then phones (R3)", rows.map(\.kind) == [.mac, .mac, .mac, .phone] && rows.first?.me == true,
                rows.map { "\($0.name): \($0.detail)" }.joined(separator: "; "), how: "call")
            let waiting = rows.first { $0.waiting != nil }
            check(
                "A Mac waiting for its code check is a row in its Mac place (R5)", waiting?.detail == DeviceRows.waitingDetail,
                waiting?.name ?? "no row", how: "call")
            network.open(at: waiting?.waiting)
            check(
                "Its Check… opens Add device at the code check", network.adding && network.shown?.check == "482913", "seeded", how: "call")
            network.adding = false
            network.devSeed?.pairings = []
            _ = await until(5) { network.waiting.isEmpty }
            network.open()
            check(
                "Add device holds the QR code, this Mac's link and the field (R6)",
                network.adding && Phones.shared.invite != nil && network.invite != nil && network.shown == nil,
                "code: \(Phones.shared.invite != nil), link: \(network.invite != nil)", how: "call")
            let qr = Phones.shared.invite?.link ?? ""
            let read = Tunnel.Invite(link: qr)
            check(
                "The QR code carries the network's key and phone code, the old four first (phase 8)",
                read?.meshKey == Data(repeating: 8, count: 32) && read?.meshCode == "111111" && qr.contains("&code=000000&mk=")
                    && QRCode.image(qr) != nil,
                qr, how: "call")
            network.adding = false
            network.devSeed = nil
        }

        // MARK: Links

        /// A message's links, clicked as the user clicks them: where each goes by Settings' "Open links in".
        func links(_ window: NSWindow) async {
            let text = await until(5) { self.linkText(window) != nil } ? linkText(window) : nil
            guard let text else { return check("A message's links are on screen", false, "no text view with the links") }
            let defaults = UserDefaults.standard
            func click(_ words: String, option: Bool = false) async -> (left: URL?, tab: String?) {
                let before = (left: LinearLinks.left.count, tabs: tabs.tabs.map(\.id))
                guard let point = self.point(of: words, in: text) else { return (nil, nil) }
                await self.press(text, point, option ? .option : [])
                await pause(0.4)
                let left = LinearLinks.left.count > before.left ? LinearLinks.left.last : nil
                let tab = tabs.tabs.first { !before.tabs.contains($0.id) }?.url
                return (left, tab)
            }
            func reset() { resetTabs() }

            var r = await click("GitHub PR")
            check(
                "By default, a GitHub link goes to the default browser", r.left?.host == "github.com" && r.tab == nil,
                "left Zero for \(r.left?.absoluteString ?? "nothing"), panel tab \(r.tab ?? "none")", how: "text view event")
            r = await click("Local app")
            check(
                "By default, a localhost link opens in the side panel",
                r.left == nil && r.tab == "http://localhost:4321/e2e" && app.navigation.pane,
                "panel tab \(r.tab ?? "none"), pane open \(app.navigation.pane), left \(r.left?.absoluteString ?? "nothing")",
                how: "text view event")
            reset()
            r = await click("GitHub PR", option: true)
            check(
                "Option-click opens a GitHub link in the panel instead", r.left == nil && r.tab?.hasPrefix("https://github.com/") == true,
                "panel tab \(r.tab ?? "none"), left \(r.left?.absoluteString ?? "nothing")", how: "text view event")
            r = await click("Local app", option: true)
            check(
                "Option-click sends a localhost link to the browser instead", r.left?.host == "localhost" && r.tab == nil,
                "left Zero for \(r.left?.absoluteString ?? "nothing"), panel tab \(r.tab ?? "none")", how: "text view event")
            reset()
            r = await click("Docs page")
            let before = r
            defaults.set(["example.org"], forKey: LinksOpenIn.hostsKey)
            r = await click("Docs page")
            check(
                "A host on the list opens in the panel, its subdomains too",
                before.left != nil && r.tab == "https://docs.example.org/guide",
                "without it: left \(before.left?.absoluteString ?? "nothing"); with example.org: panel tab \(r.tab ?? "none")",
                how: "text view event")
            defaults.removeObject(forKey: LinksOpenIn.hostsKey)
            reset()
            defaults.set(LinksOpenIn.panel.rawValue, forKey: LinksOpenIn.key)
            r = await click("GitHub PR")
            let panel = r
            reset()
            defaults.set(LinksOpenIn.browser.rawValue, forKey: LinksOpenIn.key)
            r = await click("Local app")
            check(
                "\"Side panel\" and \"Default browser\" send every web link there",
                panel.tab != nil && panel.left == nil && r.left != nil && r.tab == nil,
                "Side panel: GitHub to \(panel.tab ?? "nowhere"); Default browser: localhost left for \(r.left?.absoluteString ?? "nothing")",
                how: "text view event")
            defaults.removeObject(forKey: LinksOpenIn.key)
            reset()
            app.navigation.pane = false
        }

        func linkText(_ window: NSWindow) -> RichTextView? {
            views(RichTextView.self, in: window.contentView).first { $0.string.contains("GitHub PR") && $0.window != nil }
        }

        /// The middle of these words in a text view, from its top left.
        func point(of words: String, in text: NSTextView) -> CGPoint? {
            let range = (text.string as NSString).range(of: words)
            guard range.location != NSNotFound, let layout = text.layoutManager, let container = text.textContainer else { return nil }
            let glyphs = layout.glyphRange(forCharacterRange: range, actualCharacterRange: nil)
            let rect = layout.boundingRect(forGlyphRange: glyphs, in: container)
            let origin = text.textContainerOrigin
            return CGPoint(x: rect.midX + origin.x, y: rect.midY + origin.y)
        }

        // MARK: Chromium's tabs

        func chromiumBasics() async {
            app.navigation.pane = true
            Panels.shared.change(task) { $0.open("https://example.com/") }
            await pause(0.8)
            let first = shownPage
            check("Opening a tab makes a Chromium page", first != nil, "page \(first != nil)")
            let loaded = await waitFor("document.readyState==='complete' && location.host==='example.com'", on: first)
            _ = await until(4) { first?.title.isEmpty == false }
            check(
                "It loads, and its title reaches the tab",
                loaded && first?.title == "Example Domain" && tabs.shown?.title == "Example Domain",
                "page \(first?.title ?? "?"), tab \(tabs.shown?.title ?? "?")")
            check(
                "The browser runs out of Zero's process", ChromiumEngine.engine.running && ChromiumEngine.engine.pid != getpid(),
                "browser pid \(ChromiumEngine.engine.pid), Zero Dev \(getpid())", how: "call")

            first?.load("https://example.org/")
            _ = await waitFor("document.readyState==='complete' && location.host==='example.org'", on: first)
            _ = await until(4) { first?.canGoBack == true }
            first?.back()
            let back = await waitFor("location.host==='example.com'", on: first)
            first?.forward()
            let forward = await waitFor("location.host==='example.org'", on: first)
            check("Back and forward", back && forward, "back \(back), forward \(forward)", how: "call")

            guard let page = first else { return }
            let view = page.chromium.view
            _ = await js("document.body.innerHTML='<input id=i style=\"font-size:20px\" value=\"hello world\">';1", on: page)
            await pause(0.3)
            let r =
                await js(
                    "(()=>{const b=document.getElementById('i').getBoundingClientRect();return [b.x+b.width-4,b.y+b.height/2]})()", on: page
                ) as? [Double] ?? [20, 20]
            await click(view, CGPoint(x: r[0], y: r[1]))
            _ = await js("(()=>{const e=document.getElementById('i');e.focus();e.setSelectionRange(11,11);return 1})()", on: page)
            await key(18, "!", .shift)
            let typed = await js("document.getElementById('i').value", on: page) as? String ?? ""
            check("Typing reaches the page", typed == "hello world!", "value \(typed)")
            await key(51, "\u{7f}", .command)
            let cleared = await js("document.getElementById('i').value", on: page) as? String ?? "?"
            check("⌘⌫ deletes to the line's start", cleared.isEmpty, "value \"\(cleared)\"")
            let inField = page.editing
            _ = await js("document.activeElement.blur(); 1", on: page)
            _ = await until(1) { !page.editing }
            check(
                "Zero knows when a field in the page has the keyboard", inField && !page.editing,
                "in it \(inField), after blur \(page.editing)")

            Panels.shared.change(task) { $0.open("https://example.com/?second") }
            await pause(0.6)
            let second = shownPage
            _ = await waitFor("document.readyState==='complete'", on: second)
            await pause(0.4)
            let hidden = await js("document.visibilityState", on: first) as? String ?? "?"
            let shown = await js("document.visibilityState", on: second) as? String ?? "?"
            check(
                "Only the tab shown is visible", hidden == "hidden" && shown == "visible", "first \(hidden), second \(shown)", how: "call")

            // The browser app killed: the panel says so, Zero stays; Reload brings both tabs back.
            kill(ChromiumEngine.engine.pid, SIGKILL)
            _ = await until(3) { second?.crashed != nil }
            check(
                "A crash shows \"The browser crashed\"", second?.crashed != nil && first?.crashed != nil,
                "shown: \(second?.crashed ?? "none"); other: \(first?.crashed ?? "none")", how: "call")
            second?.reload()
            let back1 = await waitFor("document.readyState==='complete'", on: second, 15)
            let back2 = await waitFor("document.readyState==='complete'", on: first, 10)
            check("Reload brings both tabs back", back1 && back2 && second?.crashed == nil, "shown \(back1), other \(back2)", how: "call")
            // A page that can't load (a typo's host): its address stays, to be fixed.
            resetTabs()
            Panels.shared.change(task) { $0.open("https://example.com/?fails") }
            await pause(0.8)
            let failing = shownPage
            _ = await waitFor("document.readyState==='complete'", on: failing, 15)
            failing?.load("https://nowhere.zero-e2e.invalid/page")
            _ = await until(5) { self.tabs.shown?.url == "https://nowhere.zero-e2e.invalid/page" && failing?.loading == false }
            check(
                "A page that fails to load keeps its address", tabs.shown?.url == "https://nowhere.zero-e2e.invalid/page",
                "page \(failing?.url ?? "?"), tab \(tabs.shown?.url ?? "?"), loading \(failing?.loading == true)", how: "call")
            resetTabs()
        }

        // MARK: Page questions

        /// What a page asks: dialogs as Zero's card (Return, Esc), a file to upload, a download, and the right-click
        /// menu as Zero's.
        func questions() async {
            app.navigation.pane = true
            resetTabs()
            Panels.shared.change(task) { $0.open("https://example.com/?questions") }
            await pause(1)
            guard let page = shownPage, await waitFor("document.readyState==='complete'", on: page, 15) else {
                return check("A page for its questions", false, "none loaded")
            }

            func ask(_ script: String) async -> PageQuestion? {
                _ = await js("window.r = 'waiting'; setTimeout(() => { window.r = \(script) }, 50); 1", on: page)
                _ = await until(3) { !page.questions.isEmpty }
                return page.questions.first
            }
            func result() async -> Any? {
                _ = await until(2) { (await js("window.r !== 'waiting'", on: page) as? Bool) == true }
                return await js("window.r === null ? 'null' : window.r", on: page)
            }

            var q = await ask("confirm('Go on?')")
            let card = q.map { "\($0.title) [\($0.options.joined(separator: ", "))]" } ?? "no card"
            await key(36, "\r")
            var answer = await result()
            check(
                "confirm() shows Zero's card; Return answers OK",
                q?.options == ["OK", "Cancel"] && answer as? Bool == true && page.questions.isEmpty,
                "\(card); page got \(answer ?? "nothing")")
            q = await ask("confirm('Again?')")
            await key(53, "\u{1b}")
            answer = await result()
            check(
                "Esc answers Cancel", q != nil && answer as? Bool == false && page.questions.isEmpty,
                "page got \(answer ?? "nothing")")
            q = await ask("prompt('Name?', 'zero')")
            await pause(0.3)
            await key(36, "\r")
            answer = await result()
            check(
                "prompt() takes its text; Return sends it", q?.text == "zero" && answer as? String == "zero",
                "field \(q?.text ?? "none"); page got \(answer ?? "nothing")")
            q = await ask("prompt('Name?', 'zero')")
            await pause(0.3)
            await key(53, "\u{1b}")
            answer = await result()
            check("Esc cancels a prompt", q != nil && answer as? String == "null", "page got \(answer ?? "nothing")")

            // A file to upload: the input clicked, the harness answering for the open panel.
            let file = out.appendingPathComponent("e2e-upload.txt")
            try? "zero".write(to: file, atomically: true, encoding: .utf8)
            PageQuestions.devFiles = [file]
            _ = await js("document.body.innerHTML='<input type=file id=f style=\"width:300px;height:40px\">';1", on: page)
            await pause(0.3)
            let at =
                await js("(()=>{const b=document.getElementById('f').getBoundingClientRect();return [b.x+20,b.y+b.height/2]})()", on: page)
                as? [Double] ?? [20, 20]
            await click(page.view, CGPoint(x: at[0], y: at[1]))
            let uploaded = await until(3) { (await js("document.getElementById('f').files.length === 1", on: page) as? Bool) == true }
            let named = await js("document.getElementById('f').files[0]?.name ?? 'none'", on: page) as? String ?? "?"
            check(
                "an upload gets the file picked", uploaded && named == "e2e-upload.txt",
                "files: \(named); \(PageQuestions.devTrace)", how: "event")
            PageQuestions.devFiles = nil

            // A download, into Zero Dev's own Downloads.
            let target = Paths.dir.appendingPathComponent("downloads/e2e-download.txt")
            try? FileManager.default.removeItem(at: target)
            _ = await js(
                "(()=>{document.body.innerHTML='';const a=document.createElement('a');a.id='d';a.textContent='Download it';a.style.fontSize='24px';a.href=URL.createObjectURL(new Blob(['zero'],{type:'application/octet-stream'}));a.download='e2e-download.txt';document.body.appendChild(a);return 1})()",
                on: page)
            await pause(0.3)
            let spot =
                await js(
                    "(()=>{const b=document.getElementById('d').getBoundingClientRect();return [b.x+b.width/2,b.y+b.height/2]})()", on: page
                ) as? [Double] ?? [20, 20]
            await click(page.view, CGPoint(x: spot[0], y: spot[1]))
            let saved = await until(8) { (try? String(contentsOf: target, encoding: .utf8)) == "zero" }
            check(
                "a download lands in Downloads (Zero Dev's own)", saved, "\(target.path); \(PageQuestions.devTrace)",
                how: "event")
            PageQuestions.devTrace = []

            let view = page.chromium.view
            // The right-click menu, by its model: a right-click asks Zero, the items Zero would show come here (no menu
            // opens: it would show over the user's apps), the one named is picked and its command reaches Chromium.
            func menu(at p: CGPoint, picking name: String?) async -> [String]? {
                var seen: [String]?
                PageQuestions.devMenuPick = { items in
                    seen = items
                    return name
                }
                await click(view, p, right: true)
                _ = await until(3) { seen != nil }
                PageQuestions.devMenuPick = { _ in nil }
                return seen
            }
            _ = await js("document.body.innerHTML='<input id=s style=\"font-size:24px;width:300px\" value=\"pick me\">';1", on: page)
            await pause(0.3)
            let field =
                await js("(()=>{const b=document.getElementById('s').getBoundingClientRect();return [b.x+20,b.y+b.height/2]})()", on: page)
                as? [Double] ?? [20, 20]
            let inField = CGPoint(x: field[0], y: field[1])
            await click(view, inField)
            _ = await js("(()=>{const e=document.getElementById('s');e.focus();e.setSelectionRange(0,0);return 1})()", on: page)
            let closed = await menu(at: inField, picking: nil)
            // A right-click selects the word under it, as in Chrome; no command ran: the value and the rest stay as they were.
            let untouched =
                await js("(()=>{const e=document.getElementById('s');return e.value==='pick me'&&e.selectionEnd<7})()", on: page) as? Bool
                == true
            check(
                "Chromium: a right-click gives Zero its menu's items; closed without a pick, nothing happens",
                closed?.isEmpty == false && untouched, "items \(closed ?? []); page untouched \(untouched)", how: "event, menu by model")
            let items = await menu(at: inField, picking: "Select All")
            let selected = await until(3) {
                (await js("(()=>{const e=document.getElementById('s');return e.selectionStart===0&&e.selectionEnd===7})()", on: page)
                    as? Bool) == true
            }
            check(
                "Chromium: a pick in Zero's menu reaches Chromium (Select All); no View Page Source",
                selected && items?.contains("View Page Source") == false, "items \(items ?? []); selected \(selected)",
                how: "event, menu by model")

            // Printing: never Chrome's own print panel (a window of the browser app's, on the user's screen). The page's
            // window.print(), the File menu's Print… (⌘P) and the page menu's Print… each print the page to a PDF, with
            // its print styles, for the Mac's print panel as a sheet on Zero's window (here handed to the checks).
            _ = await js(
                "document.body.innerHTML='<style>@media print{.screen{display:none}}</style><h1>Zero print check</h1><p class=screen>On screen only</p>';1",
                on: page)
            func printed(_ count: Int) async -> (ok: Bool, why: String) {
                guard await until(10, { PageQuestions.devPrinted.count >= count }), let url = PageQuestions.devPrinted.last,
                    let pdf = PDFDocument(url: url)
                else { return (false, "no PDF (\(PageQuestions.devPrinted.count))") }
                let text = pdf.string ?? ""
                let head = (try? FileHandle(forReadingFrom: url).readData(ofLength: 4)).map { String(decoding: $0, as: UTF8.self) }
                let ok = head == "%PDF" && pdf.pageCount >= 1 && text.contains("Zero print check") && !text.contains("On screen only")
                return (
                    ok,
                    "\(pdf.pageCount) page(s), print styles \(!text.contains("On screen only")), text \(text.prefix(40).debugDescription)"
                )
            }
            PageQuestions.devPrinted = []
            _ = await js("window.print(); 1", on: page)
            let byPage = await printed(1)
            let item = NSApp.mainMenu?.items.first(where: { $0.submenu?.title == "File" })?.submenu?.item(withTitle: "Print…")
            if let item, let action = item.action { NSApp.sendAction(action, to: item.target, from: item) }
            let byMenu = await printed(2)
            let background = CGPoint(x: 200, y: 160)
            let names = await menu(at: background, picking: nil) ?? []
            let printItem = names.first { $0.hasPrefix("Print") }
            if let printItem { _ = await menu(at: background, picking: printItem) }
            let byPageMenu = await printed(3)
            let printFront = NSWorkspace.shared.frontmostApplication?.processIdentifier == ChromiumEngine.engine.pid
            check(
                "Printing: window.print(), File › Print… (⌘P) and the page menu's Print… each make the page's PDF for Zero's print sheet",
                byPage.ok && byMenu.ok && item?.keyEquivalent == "p" && byPageMenu.ok && !printFront,
                "window.print(): \(byPage.why); ⌘P item \(item?.keyEquivalent ?? "none"): \(byMenu.why); page menu \(printItem ?? "no Print item in \(names)"): \(byPageMenu.why); browser in front \(printFront)",
                how: "call, menu by model")

            // VoiceOver: the page's tree as VoiceOver reads it, asked of the elements by model (the calls AppKit makes for
            // VoiceOver). The rotor's searches in document order, iframes' documents included; states; a live
            // region's new text and a changed state posted as it changes.
            var posted: [(name: String, info: [AnyHashable: Any]?, element: Any)] = []
            page.chromium.axPosted = { element, name, info in posted.append((name, info, element)) }
            _ = await js(
                "document.body.innerHTML='<main><h1>Head one</h1><h2>Head two</h2><a href=\"#x\">A link</a><button id=btn aria-expanded=false disabled>Btn</button><input id=cb type=checkbox><input required placeholder=Name><div aria-live=polite id=live></div><nav><a href=\"#y\">Nav link</a></nav><iframe srcdoc=\"<h3>In frame</h3><a href=#z>Frame link</a>\"></iframe></main>';document.getElementById('cb').indeterminate=true;1",
                on: page)
            func area() -> NSObject? { page.chromium.view.accessibilityChildren()?.first as? NSObject }
            func search(_ key: String, from start: Any? = nil, back: Bool = false, limit: Int = -1) -> [ZBAXNode] {
                var p: [String: Any] = [
                    "AXSearchKey": key, "AXResultsLimit": limit, "AXDirection": back ? "AXDirectionPrevious" : "AXDirectionNext",
                ]
                if let start { p["AXStartElement"] = start }
                return area()?.accessibilityAttributeValue(.init(rawValue: "AXUIElementsForSearchPredicate"), forParameter: p)
                    as? [ZBAXNode] ?? []
            }
            func labels(_ nodes: [ZBAXNode]) -> [String] { nodes.map { $0.accessibilityLabel() ?? "" } }
            let built = await until(10) { search("AXHeadingSearchKey").count == 3 && search("AXLinkSearchKey").count == 3 }
            let headings = search("AXHeadingSearchKey")
            let levels = headings.compactMap { $0.accessibilityValue() as? Int }
            let links = search("AXLinkSearchKey")
            let next = links.first.map { labels(search("AXLinkSearchKey", from: $0, limit: 1)) } ?? []
            let previous = links.last.map { labels(search("AXLinkSearchKey", from: $0, back: true, limit: 1)) } ?? []
            let landmarks = search("AXLandmarkSearchKey").map { $0.accessibilitySubrole()?.rawValue ?? "" }
            let count =
                area()?.accessibilityAttributeValue(
                    .init(rawValue: "AXUIElementCountForSearchPredicate"), forParameter: ["AXSearchKey": "AXControlSearchKey"]) as? Int
            let button = search("AXButtonSearchKey").first
            let box = search("AXCheckBoxSearchKey").first
            let textField = search("AXTextFieldSearchKey").first
            let frame = search("AXFrameSearchKey").first
            let iframe = frame?.accessibilityParent() as? ZBAXNode
            let inFrame = headings.last.flatMap { h in iframe.map { $0.pageRect().contains(h.pageRect()) } } ?? false
            check(
                "VoiceOver: the rotor finds headings, links, landmarks and controls in order, an iframe's too, placed in the iframe",
                built && labels(headings) == ["Head one", "Head two", "In frame"] && levels == [1, 2, 3]
                    && labels(links) == ["A link", "Nav link", "Frame link"] && next == ["Nav link"] && previous == ["Nav link"]
                    && landmarks == ["AXLandmarkMain", "AXLandmarkNavigation"] && count == 3 && inFrame,
                "headings \(labels(headings)) levels \(levels); links \(labels(links)), next \(next), previous \(previous); landmarks \(landmarks); controls \(count ?? -1); iframe's heading in the iframe \(inFrame)",
                how: "call")
            let enabled = button?.isAccessibilityEnabled()
            let expanded = button?.accessibilityAttributeValue(.expanded) as? Bool
            let mixed = box?.accessibilityValue() as? Int
            let required = textField?.accessibilityAttributeValue(.init(rawValue: "AXRequired")) as? Bool
            check(
                "VoiceOver: states: a disabled, collapsed button; a mixed check box; a required field",
                enabled == false && expanded == false && mixed == 2 && required == true,
                "button enabled \(String(describing: enabled)) expanded \(String(describing: expanded)); check box \(String(describing: mixed)); field required \(String(describing: required))",
                how: "call")
            posted = []
            _ = await js(
                "document.getElementById('live').textContent='Saved';document.getElementById('btn').setAttribute('aria-expanded','true');1",
                on: page)
            let said = await until(5) {
                posted.contains {
                    $0.name == NSAccessibility.Notification.announcementRequested.rawValue
                        && ($0.info?[NSAccessibility.NotificationUserInfoKey.announcement] as? String) == "Saved"
                }
                    && posted.contains { $0.name == "AXExpandedChanged" && ($0.element as? ZBAXNode) === search("AXButtonSearchKey").first }
            }
            let reExpanded = search("AXButtonSearchKey").first?.accessibilityAttributeValue(.expanded) as? Bool
            check(
                "VoiceOver: a live region's new text is announced; a button's expanded state change is posted",
                said && reExpanded == true,
                "posted \(posted.map(\.name)); expanded now \(String(describing: reExpanded))",
                how: "event")
            page.chromium.axPosted = nil

            // Fullscreen: a page's element (a video's) asks for it on a click; it fills the page, and the panel gives
            // the page its address bar's room too. Esc in the page leaves, back as it was.
            _ = await js(
                "document.body.innerHTML='<div id=v style=\"width:120px;height:60px;background:#c00\"></div><button id=b onclick=\"document.getElementById(\\'v\\').requestFullscreen()\" style=\"position:absolute;left:20px;top:100px;width:120px;height:40px\">Full</button>';1",
                on: page)
            await pause(0.3)
            let tall = view.bounds.height
            await click(view, CGPoint(x: 80, y: 120))
            let entered = await until(5) { page.fullscreen && view.bounds.height > tall }
            let fills = await waitFor(
                "(()=>{const e=document.fullscreenElement;if(!e||e.id!=='v')return false;const r=e.getBoundingClientRect();return r.width===innerWidth&&r.height===innerHeight})()",
                on: page, 3)
            let grown = view.bounds.height - tall
            await key(53, "\u{1b}")
            let left = await until(5) { !page.fullscreen && view.bounds.height == tall }
            let out = await waitFor("document.fullscreenElement===null", on: page, 3)
            check(
                "Fullscreen: a page's element fills the page, the address bar makes room; Esc leaves",
                entered && fills && left && out,
                "entered \(entered), page \(Int(grown)) pt taller; element fills the page \(fills); Esc left \(left), none fullscreen \(out)",
                how: "event")

            // Passkeys. No real WebAuthn call here: Chrome's own dialog would show on the user's screen. The page's hook
            // is read back, and its report sent as it would send it: Chrome's dialog then comes from the page itself
            // (no card of Zero's), and with no window of the browser's shown, nothing takes the front.
            let hooked = await js("navigator.credentials.get.toString().includes('zero:passkey-asked')", on: page) as? Bool == true
            _ = await js("console.debug('zero:passkey-asked'); 1", on: page)
            await pause(1)
            let browserFront = NSWorkspace.shared.frontmostApplication?.processIdentifier == ChromiumEngine.engine.pid
            check(
                "A page asking for a passkey: its hook reports it, no card shows, and nothing takes the front",
                hooked && page.questions.isEmpty && !browserFront && !NSApp.isActive,
                "hooked \(hooked); cards \(page.questions.count); browser in front \(browserFront); Zero Dev active \(NSApp.isActive)",
                how: "call")
            await dialogWithItsTab(page)
        }

        /// Chrome's dialog (a passkey's) with its tab, by Zero Dev Browser's stand-in for it: a plain window kept off
        /// every display, read back from the window server.
        func dialogWithItsTab(_ page: WebPage) async {
            let host = page.chromium
            guard let window = page.view.window else { return check("Its dialog: the page's window", false, "none") }
            let height = NSScreen.screens.first?.frame.height ?? 0
            /// Zero Dev Browser's windows from the window server: number, frame (Cocoa's) and how opaque.
            func browserWindows() -> [(number: Int, frame: CGRect, alpha: Double)] {
                let all = CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as? [[String: Any]] ?? []
                return all.compactMap { info in
                    guard (info[kCGWindowOwnerPID as String] as? Int32) == ChromiumEngine.engine.pid,
                        let number = info[kCGWindowNumber as String] as? Int,
                        let b = (info[kCGWindowBounds as String] as? NSDictionary).flatMap({ CGRect(dictionaryRepresentation: $0) })
                    else { return nil }
                    return (
                        number, CGRect(x: b.minX, y: height - b.maxY, width: b.width, height: b.height),
                        info[kCGWindowAlpha as String] as? Double ?? 0
                    )
                }
            }
            /// Whether window `number` is directly above window `below`.
            func justAbove(_ number: Int?, _ below: Int?) -> Bool {
                guard let number, let below else { return false }
                let above = CGWindowListCopyWindowInfo([.optionOnScreenAboveWindow], CGWindowID(below)) as? [[String: Any]] ?? []
                return (above.last?[kCGWindowNumber as String] as? Int) == number
            }
            /// The windows directly above Zero's, nearest first, by number (Zero Dev Browser's with their size), for evidence.
            func order() -> String {
                let above =
                    CGWindowListCopyWindowInfo([.optionOnScreenAboveWindow], CGWindowID(window.windowNumber)) as? [[String: Any]] ?? []
                let mine = Dictionary(browserWindows().map { ($0.number, $0) }, uniquingKeysWith: { a, _ in a })
                return "zero \(window.windowNumber) < "
                    + above.reversed().prefix(4).map { info in
                        let n = info[kCGWindowNumber as String] as? Int ?? 0
                        return mine[n].map { "\(n) \(Int($0.frame.width))x\(Int($0.frame.height)) α\($0.alpha)" } ?? "\(n)"
                    }.joined(separator: " < ")
            }
            /// The panel's column on the screen, which the shield covers.
            func column() -> CGRect { window.convertToScreen(host.modalArea?() ?? .zero) }
            /// The shield over the panel's column, just above Zero's window.
            /// Found by its frame (the column's), then by its number: the column goes with the tab's view.
            var shieldNumber: Int?
            func shield() -> (number: Int, frame: CGRect, alpha: Double)? {
                let c = column()
                let all = browserWindows()
                let found =
                    all.first { c.width > 0 && abs($0.frame.width - c.width) <= 1 && abs($0.frame.height - c.height) <= 1 }
                    ?? all.first { $0.number == shieldNumber }
                if let found { shieldNumber = found.number }
                return found
            }
            func shielded() -> Bool {
                guard let s = shield() else { return false }
                let c = column()
                return abs(s.frame.minX - c.minX) <= 1 && abs(s.frame.minY - c.minY) <= 1 && justAbove(s.number, window.windowNumber)
            }
            /// The stand-in: its frame, how opaque, and whether it's just above the shield (above Zero's window).
            func standIn() -> (frame: CGRect, alpha: Double, justAbove: Bool)? {
                guard let d = browserWindows().first(where: { abs($0.frame.width - 300) <= 1 && abs($0.frame.height - 200) <= 1 })
                else { return nil }
                return (d.frame, d.alpha, shielded() && justAbove(d.number, shield()?.number))
            }
            func tabRect() -> CGRect { window.convertToScreen(page.view.convert(page.view.bounds, to: nil)) }
            func centred() -> Bool {
                guard let s = standIn() else { return false }
                return abs(s.frame.midX - tabRect().midX) <= 1 && abs(s.frame.midY - tabRect().midY) <= 1
            }

            host.devDialog(true)
            let placed = await until(5) { page.dialog && centred() && standIn()?.alpha == 1 && standIn()?.justAbove == true }
            let s = standIn()
            check(
                "Chrome's dialog sits centred on its tab, over a shield on the panel's column, both just above Zero's window, "
                    + "and neither activates the browser app when clicked",
                placed && s?.justAbove == true && shield()?.alpha == 1 && host.placed?["visible"] as? Bool == true
                    && host.devKeepsZeroActive,
                "shown \(page.dialog); dialog \(s.map { "\($0.frame)" } ?? "none"), tab \(tabRect()); shield \(shield().map { "\($0.frame)" } ?? "none"), column \(column()); in order \(s?.justAbove ?? false); non-activating \(host.devKeepsZeroActive); \(order())",
                how: "call")

            let before = window.frame
            window.setFrame(
                NSRect(origin: before.origin, size: NSSize(width: before.width + 80, height: before.height + 40)), display: true)
            await pause(0.5)
            let followed = await until(5) { centred() && shielded() }
            check(
                "It and its shield follow their window when that resizes", followed && tabRect() != .zero,
                "dialog \(standIn().map { "\($0.frame)" } ?? "none"), tab \(tabRect())", how: "call")
            window.setFrame(before, display: true)

            // A click in Zero's window raises it (here ordered front, as the window server does for a click): the dialog
            // is above it again once the click is handled. The click lands in the conversation, outside the panel.
            _ = await until(3) { centred() }
            window.orderFront(nil)
            await pause(0.3)
            let covered = standIn()?.justAbove == false
            let spot = page.view.convert(NSPoint(x: -200, y: page.view.bounds.midY), to: nil)
            for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
                if let click = NSEvent.mouseEvent(
                    with: type, location: spot, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                    windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
                {
                    NSApp.postEvent(click, atStart: false)
                }
            }
            let above = await until(3) { standIn()?.justAbove == true }
            check(
                "A click in Zero's window leaves the shield and the dialog directly above it", above,
                "under it after the raise \(covered); above after the click \(above); \(order())", how: "event")

            page.shown(false)
            let gone = await until(5) { standIn()?.alpha == 0 && shield()?.alpha == 0 }
            page.shown(true)
            let back = await until(5) { standIn()?.alpha == 1 && shield()?.alpha == 1 && centred() }
            check(
                "It goes see-through while its tab is hidden, and comes back with it", gone && back, "hidden \(gone), back \(back)",
                how: "call")

            // While Zero is the active app (said so here: Zero Dev never is), a click in its window keeps that window
            // where it is, under the shield and the dialog, rather than bringing it forward over them. A click on the
            // shield gives the dialog the keyboard and leaves it above the shield.
            host.devActive = true
            let kept = host.devKeptUnder
            // Raised as a click raises it, the click's place held back from the browser app: only Zero's own handling of
            // the click can put its window back under the shield.
            window.orderFront(nil)
            await pause(0.3)
            host.devHoldPlace = true
            let spot2 = page.view.convert(NSPoint(x: -200, y: page.view.bounds.midY), to: nil)
            for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
                if let click = NSEvent.mouseEvent(
                    with: type, location: spot2, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                    windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
                {
                    NSApp.postEvent(click, atStart: false)
                }
            }
            let keptUnder = await until(3) { host.devKeptUnder == kept + 1 }
            let underAtOnce = await until(1) { justAbove(shield()?.number, window.windowNumber) }
            host.devHoldPlace = false
            host.devActive = false
            let inOrder = await until(3) { standIn()?.justAbove == true }
            host.devClickShield()
            await pause(0.5)
            let dialogOver = await until(3) { standIn()?.justAbove == true }
            check(
                "While Zero is active, a click in its window keeps it under the dialog; a click on the shield keeps the dialog above",
                keptUnder && underAtOnce && inOrder && dialogOver,
                "kept under \(keptUnder), under the shield by Zero alone \(underAtOnce); in order after \(inOrder); dialog above the shield after its click \(dialogOver); \(order())",
                how: "event")

            // Only while its tab is the one in view: another task shown, the panel closed, another tab picked, it hides
            // (the shield with it), and comes back on the way back.
            func away(_ what: String, _ go: () -> Void, _ back: () -> Void) async {
                go()
                let hidden = await until(5) { standIn()?.alpha == 0 && shield()?.alpha == 0 }
                back()
                let shown = await until(5) { standIn()?.alpha == 1 && shield()?.alpha == 1 && centred() }
                check(
                    "It hides with \(what), and comes back with its tab", hidden && shown, "hidden \(hidden), back \(shown); \(order())",
                    how: "call")
            }
            await away("another task shown", { app.navigation.place = .task("e2e-another-task") }, { app.navigation.place = .task(task) })
            await away("the panel closed", { app.navigation.pane = false }, { app.navigation.pane = true })
            let tab = tabs.selected
            await away(
                "another tab picked", { Panels.shared.change(task) { $0.selected = nil } },
                { Panels.shared.change(task) { $0.selected = tab } })

            host.devDialog(false)
            let closed = await until(5) {
                let onScreen = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
                return !page.dialog && host.placed == nil && !onScreen.contains { ($0[kCGWindowNumber as String] as? Int) == shieldNumber }
            }
            let browserFront = NSWorkspace.shared.frontmostApplication?.processIdentifier == ChromiumEngine.engine.pid
            check(
                "Closed: the shield went, and nothing took the front", closed && !browserFront && !NSApp.isActive,
                "shown \(page.dialog), placing \(host.placed != nil), browser in front \(browserFront)", how: "call")

            // A dialog its page's hook didn't report (as GitHub's later requests didn't): the browser app sees the window
            // itself and gives it to the tab last clicked. Chrome moves its dialog to where it thinks the tab is: back on
            // the tab at once, with no place from Zero needed.
            await click(page.view, CGPoint(x: 12, y: 12))
            await pause(0.3)
            host.devUnhookedDialog()
            let found = await until(5) { page.dialog && centred() && standIn()?.alpha == 1 && standIn()?.justAbove == true }
            host.devMoveDialog()
            await pause(0.3)
            let backOnTab = centred()
            host.devDialog(false)
            let gone2 = await until(5) { !page.dialog && host.placed == nil }
            check(
                "A dialog its page didn't report goes with the tab last clicked; moved by Chrome, it's back on the tab at once",
                found && backOnTab && gone2, "placed \(found); back after a move \(backOnTab); closed \(gone2); \(order())", how: "call")

            await rounds(
                page, tabRect: tabRect, standIn: standIn, shield: shield,
                dialogNumber: {
                    browserWindows().first { abs($0.frame.width - 300) <= 1 && abs($0.frame.height - 200) <= 1 }?.number
                })
        }

        /// The window list sampled off the main thread, back to back (each answer takes the window server 2-4 ms), for `ms`: samples in
        /// which the dialog was under Zero's window, see-through or gone, and in which it was off the tab.
        nonisolated func sample(ms: Double, zero: Int, dialog: Int, tab: CGRect, height: CGFloat) async -> (n: Int, covered: Int, off: Int)
        {
            await withCheckedContinuation { done in
                Thread.detachNewThread {
                    var n = 0, covered = 0, off = 0
                    let end = Date().addingTimeInterval(ms / 1000)
                    while Date() < end {
                        let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
                        let numbers = list.map { $0[kCGWindowNumber as String] as? Int ?? 0 }
                        n += 1
                        if let z = numbers.firstIndex(of: zero), let d = numbers.firstIndex(of: dialog),
                            let b = (list[d][kCGWindowBounds as String] as? NSDictionary).flatMap({ CGRect(dictionaryRepresentation: $0) })
                        {
                            if z < d || (list[d][kCGWindowAlpha as String] as? Double ?? 0) < 1 { covered += 1 }
                            let frame = CGRect(x: b.minX, y: height - b.maxY, width: b.width, height: b.height)
                            if abs(frame.midX - tab.midX) > 1 || abs(frame.midY - tab.midY) > 1 { off += 1 }
                        } else {
                            covered += 1
                        }
                    }
                    done.resume(returning: (n, covered, off))
                }
            }
        }

        /// Rounds of a dialog as GitHub's come (reported by the page, then not, as its Retry), each placed and then
        /// clicked around in Zero: the conversation, the composer, the sidebar, the panel's tabs. Off-screen, a posted
        /// click doesn't bring Zero's window forward as the window server does for the user's: what's measured is
        /// Zero's and the browser app's own handling of each click.
        func rounds(
            _ page: WebPage, tabRect: () -> CGRect, standIn: () -> (frame: CGRect, alpha: Double, justAbove: Bool)?,
            shield: () -> (number: Int, frame: CGRect, alpha: Double)?, dialogNumber: () -> Int?
        ) async {
            let host = page.chromium
            guard let window = page.view.window else { return }
            let height = NSScreen.screens.first?.frame.height ?? 0
            let pageRect = page.view.convert(page.view.bounds, to: nil)
            // On the tab shown, by its icon (clear of its ×): the strip is in the title bar's row, where a click beside a
            // tab would start a window drag.
            let tab = PanelTabStrip.devSelected
            let spots: [(String, NSPoint)] = [
                ("conversation", NSPoint(x: pageRect.minX - 200, y: pageRect.midY)),
                ("composer", NSPoint(x: pageRect.minX - 200, y: 40)),
                ("sidebar", NSPoint(x: 40, y: pageRect.midY - 120)),
                ("panel tabs", NSPoint(x: tab.minX + 14, y: (window.contentView?.bounds.height ?? 0) - tab.midY)),
            ]
            var lines: [String] = []
            var allGood = true
            for round in 1...5 {
                let hooked = round % 2 == 1
                if hooked {
                    host.devDialog(true)
                } else {
                    await click(page.view, CGPoint(x: 12, y: 12))
                    await pause(0.2)
                    host.devUnhookedDialog()
                }
                let placed = await until(5) {
                    guard let s = standIn() else { return false }
                    return page.dialog && s.alpha == 1 && s.justAbove && abs(s.frame.midX - tabRect().midX) <= 1
                        && abs(s.frame.midY - tabRect().midY) <= 1
                }
                host.devAskDialogState()
                _ = await until(2) { host.devDialogState != nil }
                let state = host.devDialogState
                let d = state?["dialog"] as? [String: Any], sh = state?["shield"] as? [String: Any]
                let transient =
                    d?["transient"] as? Bool == true && sh?["transient"] as? Bool == true && d?["managed"] as? Bool == false
                    && sh?["managed"] as? Bool == false && d?["level"] as? Int == 0 && sh?["level"] as? Int == 0
                let keeps = d?["keepsZeroActive"] as? Bool == true && sh?["keepsZeroActive"] as? Bool == true
                // Zero Dev's own are stationary instead, out of Mission Control (transient is what Zero's get).
                let stays = d?["stationaryInDev"] as? Bool == true && sh?["stationaryInDev"] as? Bool == true
                var line =
                    "round \(round) (\(hooked ? "reported" : "unreported")): placed \(placed), transient \(transient), non-activating \(keeps), stationary in Zero Dev \(stays)"
                var good = placed && transient && keeps && stays
                for (name, spot) in spots {
                    if name == "panel tabs" && tab.isEmpty {
                        line += "; panel tabs: no tab's place known"
                        good = false
                        continue
                    }
                    let place = app.navigation.place, selected = Panels.shared.tabs(task).selected
                    guard let dialog = dialogNumber() else {
                        line += "; \(name): no dialog"
                        good = false
                        continue
                    }
                    async let samples = sample(ms: 200, zero: window.windowNumber, dialog: dialog, tab: tabRect(), height: height)
                    for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
                        if let e = NSEvent.mouseEvent(
                            with: type, location: spot, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                            windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
                        {
                            NSApp.postEvent(e, atStart: false)
                        }
                    }
                    let r = await samples
                    // A click that took Zero elsewhere (another task, another tab) hides the dialog by design: put back.
                    let moved = app.navigation.place != place || Panels.shared.tabs(task).selected != selected
                    if moved {
                        app.navigation.place = place
                        Panels.shared.change(task) { $0.selected = selected }
                        _ = await until(3) { standIn()?.alpha == 1 }
                    }
                    line += "; \(name): \(r.n) samples, \(r.covered) covered, \(r.off) off\(moved ? " (went elsewhere)" : "")"
                    if !moved && (r.covered > 0 || r.off > 0 || r.n < 40) { good = false }
                }
                host.devDialog(false)
                let closed = await until(5) { !page.dialog && host.placed == nil }
                line += "; closed \(closed)"
                good = good && closed
                allGood = allGood && good
                lines.append(line)
            }
            check(
                "Five rounds of a dialog: placed on its tab, transient, non-activating; no sample covered or off the tab after clicks around Zero",
                allGood, lines.joined(separator: " | ") + " | panel tabs clicked at \(spots[3].1), on the tab shown \(tab)",
                how: "event, window list")
        }

        // MARK: Keys and mouse buttons

        func keys(_ window: NSWindow) async {
            app.navigation.pane = true
            resetTabs()
            Panels.shared.change(task) { $0.open("https://example.com/?one") }
            Panels.shared.change(task) { $0.open("https://example.com/?two") }
            await pause(1)
            guard let page = shownPage else { return check("A page for the keys", false, "none") }
            let view = page.chromium.view
            _ = await waitFor("document.readyState==='complete'", on: page, 15)
            // The keyboard to the panel: a click in its page.
            await click(view, CGPoint(x: 40, y: 40))
            let holding = WebPages.holding(window.firstResponder as? NSView) === page
            check("A click in the page gives it the keyboard", holding, "first responder \(type(of: window.firstResponder as Any))")

            let count = tabs.tabs.count
            await key(13, "w", .command)
            let closedOne = tabs.tabs.count == count - 1
            check(
                "⌘W closes the panel's tab, not the window", closedOne && window.isVisible,
                "\(count) → \(tabs.tabs.count) tabs; window open \(window.isVisible)")
            await key(6, "z", .command)
            check("⌘Z reopens it, outside a text field", closedOne && tabs.tabs.count == count, "\(count - 1) → \(tabs.tabs.count) tabs")
            await key(13, "w", .command)
            let closedTwo = tabs.tabs.count == count - 1
            let kept = tabs.closed.count
            await key(17, "t", [.command, .shift])
            var how = "posted"
            if tabs.tabs.count != count,
                let e = NSEvent.keyEvent(
                    with: .keyDown, location: .zero, modifierFlags: [.command, .shift], timestamp: 0, windowNumber: window.windowNumber,
                    context: nil,
                    characters: "T", charactersIgnoringModifiers: "T", isARepeat: false, keyCode: 17)
            {
                how =
                    "posted: no; the menu matches it: \(NSApp.mainMenu?.performKeyEquivalent(with: e) == true); the window: \(window.performKeyEquivalent(with: e))"
            }
            check(
                "⌘⇧T reopens it too", closedTwo && tabs.tabs.count == count,
                "closed \(closedTwo) (\(kept) kept), now \(tabs.tabs.count) tabs; \(how)")
            await key(18, "1", .command)
            let details = tabs.selected == nil
            await key(19, "2", .command)
            check(
                "⌘1 shows Details, ⌘2 the first tab", details && tabs.selected == tabs.tabs.first?.id,
                "details \(details), then \(tabs.shown?.url ?? "Details")")
            let before = tabs.tabs.count
            await key(17, "t", .command)
            check(
                "⌘T opens a new tab", tabs.tabs.count == before + 1 && tabs.shown?.isNew == true,
                "\(before) → \(tabs.tabs.count), new \(tabs.shown?.isNew == true)")
            if let blank = tabs.shown { SidePanel.close(blank.id, in: task) }

            // The mouse's back and forward buttons over the page.
            resetTabs()
            Panels.shared.change(task) { $0.open("https://example.com/") }
            await pause(0.8)
            guard let mouse = shownPage else { return }
            let surface = mouse.chromium.view
            _ = await waitFor("document.readyState==='complete'", on: mouse, 15)
            mouse.load("https://example.org/")
            _ = await waitFor("location.host==='example.org' && document.readyState==='complete'", on: mouse, 15)
            _ = await until(4) { mouse.canGoBack }
            let posted = await mouseButton(3, surface, CGPoint(x: 40, y: 40))
            let back = await waitFor("location.host==='example.com'", on: mouse, 5)
            let posted2 = await mouseButton(4, surface, CGPoint(x: 40, y: 40))
            let forward = await waitFor("location.host==='example.org'", on: mouse, 5)
            check(
                "Mouse buttons 4 and 5 go back and forward in the page", posted && posted2 && back && forward,
                "events posted \(posted && posted2), back \(back), forward \(forward)")
            resetTabs()
        }

        // MARK: Back and forward

        /// A trackpad's scroll gesture over a point of the window, fingers moving `fingers` points sideways (right
        /// positive), posted to Zero Dev alone: a windowed event made a scroll through its CGEvent, with the phases a
        /// trackpad's has (a CGEvent made as a scroll has no window).
        func swipe(_ view: NSView, _ p: CGPoint, fingers: Double) async -> Bool {
            guard let window = view.window else { return false }
            let phases: [(CGScrollPhase, Double)] = [(.began, 0)] + Array(repeating: (.changed, fingers / 4), count: 4) + [(.ended, 0)]
            var events: [NSEvent] = []
            for (phase, step) in phases {
                guard
                    let made = NSEvent.mouseEvent(
                        with: .mouseMoved, location: inWindow(view, p), modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                        windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 0, pressure: 0),
                    let cg = made.cgEvent
                else { return false }
                cg.type = .scrollWheel
                cg.setIntegerValueField(.scrollWheelEventIsContinuous, value: 1)
                cg.setIntegerValueField(.scrollWheelEventScrollPhase, value: Int64(phase.rawValue))
                // Content follows the fingers only with natural scrolling: the delta's sign by the event's own flag.
                let inverted = NSEvent(cgEvent: cg)?.isDirectionInvertedFromDevice == true
                let dx = inverted ? step : -step
                cg.setIntegerValueField(.scrollWheelEventPointDeltaAxis2, value: Int64(dx))
                cg.setDoubleValueField(.scrollWheelEventFixedPtDeltaAxis2, value: dx)
                guard let e = NSEvent(cgEvent: cg), e.window === window, e.type == .scrollWheel else { return false }
                events.append(e)
            }
            for e in events { NSApp.postEvent(e, atStart: false) }
            await pause(0.4)
            return true
        }

        /// A click given to the window, which finds the view under it (the toolbar's, outside the content view).
        func windowClick(_ view: NSView, _ p: CGPoint) async {
            guard let window = view.window else { return }
            for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
                guard
                    let e = NSEvent.mouseEvent(
                        with: type, location: inWindow(view, p), modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                        windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
                else { continue }
                window.sendEvent(e)
            }
            await pause(0.3)
        }

        /// The window's one history, as the user goes through it: the toolbar's arrows clicked, ⌘[ and ⌘] typed, the
        /// mouse's side buttons and a two-finger swipe posted, each read back as the place. A swipe over something that
        /// scrolls sideways stays its own.
        func history(_ window: NSWindow) async {
            let navigation = app.navigation
            navigation.pane = false
            navigation.place = .task(task)
            navigation.place = .board
            navigation.place = .later
            await pause(0.5)
            guard let arrows = window.toolbar?.items.first(where: { $0.itemIdentifier.rawValue == "history" })?.view,
                let content = window.contentView
            else { return check("The toolbar has Back and Forward", false, "no history item, or no content") }
            let could = navigation.canGoBack
            await windowClick(arrows, CGPoint(x: 14, y: 14))
            let back = navigation.place
            await windowClick(arrows, CGPoint(x: 44, y: 14))
            let forward = navigation.place
            check(
                "The toolbar's Back and Forward go back and forward", back == .board && forward == .later,
                "back to \(back.key), forward to \(forward.key); could go back \(could), arrows hidden \(arrows.isHidden)")

            await key(33, "[", .command)
            let keyBack = navigation.place
            await key(30, "]", .command)
            let keyForward = navigation.place
            check(
                "⌘[ and ⌘] go back and forward", keyBack == .board && keyForward == .later,
                "back to \(keyBack.key), forward to \(keyForward.key)")

            let middle = CGPoint(x: content.bounds.midX, y: content.bounds.midY)
            _ = await mouseButton(3, content, middle)
            let buttonBack = navigation.place
            _ = await mouseButton(4, content, middle)
            let buttonForward = navigation.place
            check(
                "The mouse's side buttons go back and forward", buttonBack == .board && buttonForward == .later,
                "back to \(buttonBack.key), forward to \(buttonForward.key)")

            let swipes = NSEvent.isSwipeTrackingFromScrollEventsEnabled
            let posted = await swipe(content, middle, fingers: 120)
            let swipeBack = navigation.place
            _ = await swipe(content, middle, fingers: -120)
            let swipeForward = navigation.place
            check(
                "A two-finger swipe goes back (fingers right) and forward (left)",
                posted && (swipes ? swipeBack == .board && swipeForward == .later : swipeBack == .later),
                "posted \(posted), the user swipes with two fingers \(swipes); back to \(swipeBack.key), forward to \(swipeForward.key)")

            // Something that scrolls sideways under the pointer (a command's output, a diff), made as Zero makes them:
            // the swipe scrolls it instead.
            let wide = NSHostingView(
                rootView: ScrollView([.vertical, .horizontal]) { Text(String(repeating: "wide output ", count: 80)).fixedSize() })
            wide.frame = NSRect(x: middle.x - 150, y: middle.y - 100, width: 300, height: 200)
            content.addSubview(wide)
            await pause(0.3)
            _ = await swipe(content, middle, fingers: 120)
            let stayed = navigation.place
            let found = views(NSScrollView.self, in: wide).map {
                "\(type(of: $0)) \(Int($0.documentView?.frame.width ?? 0)) wide in \(Int($0.contentView.bounds.width))"
            }
            wide.removeFromSuperview()
            check(
                "A swipe over something that scrolls sideways doesn't go back", posted && stayed == .later,
                "stayed on \(stayed.key); under it: \(found)")

            // Over a conversation, which scrolls up and down: the swipe still goes back.
            navigation.place = .board
            navigation.place = .task(task)
            await pause(1)
            let under = views(NSScrollView.self, in: content).filter { $0.bounds.contains($0.convert(middle, from: content)) }.map {
                "\(type(of: $0)) \(Int($0.documentView?.frame.width ?? 0)) wide in \(Int($0.contentView.bounds.width))"
            }
            _ = await swipe(content, middle, fingers: 120)
            let fromTask = navigation.place
            _ = await swipe(content, middle, fingers: -120)
            let toTask = navigation.place
            check(
                "A swipe over a conversation goes back and forward",
                posted && (swipes ? fromTask == .board && toTask == .task(task) : fromTask == .task(task)),
                "back to \(fromTask.key), forward to \(toTask.key); under the pointer: \(under)")
            navigation.place = .task(task)
        }

        // MARK: Details pane

        /// The details pane's links by issue, from follows as zerod lists them (none polled), and a click on one.
        func linkGroups(_ workspace: Workspace, _ window: NSWindow) async {
            func follow(_ topic: String, _ summary: String, name: String?, state: String?, closed: Bool = false) -> [String: Any] {
                var f: [String: Any] = [
                    "session": task, "topic": topic, "at": 0, "summary": summary, "lastPoll": 0, "mine": false, "about": [String](),
                    "new": false,
                    "detail": "",
                ]
                if let name { f["name"] = name }
                if let state { f["state"] = state; f["closed"] = closed }
                return f
            }
            let list: [[String: Any]] = [
                follow(
                    "linear/ZD-1", "ZD-1 Make links go where they should https://linear.app/zero-e2e/issue/ZD-1",
                    name: "Make links go where they should", state: "In Progress"),
                follow(
                    "github/zero-e2e/app/pull/7", "ZD-1: Route links https://github.com/zero-e2e/app/pull/7", name: "ZD-1: Route links",
                    state: "open"),
                follow(
                    "github/zero-e2e/site/pull/9", "ZD-1: Route links https://github.com/zero-e2e/site/pull/9", name: "ZD-1: Route links",
                    state: "open"),
                follow(
                    "github/zero-e2e/app/pull/3", "Unrelated fix https://github.com/zero-e2e/app/pull/3", name: "Unrelated fix",
                    state: "open"),
            ]
            guard let data = try? JSONSerialization.data(withJSONObject: list),
                let follows = try? JSONDecoder().decode([ZerodLink.Followed].self, from: data)
            else { return check("Details: follows decode", false, "fixture didn't decode", how: "call") }
            let groups = LinkGroups.of(follows, issues: [("ZD-1", nil)])
            check(
                "Details: the issue groups its PRs, the same change in two repos as one",
                groups.issues.first?.changes.count == 1 && groups.issues.first?.changes.first?.follows.count == 2
                    && groups.other.count == 1,
                "issues \(groups.issues.map(\.ticket)), changes \(groups.issues.first?.changes.map { "\($0.name)×\($0.follows.count)" } ?? []), other \(groups.other.count)",
                how: "call")

            // The pane itself, drawn as the panel draws it, for a person to look at (SwiftUI shows no accessibility tree
            // to a process without an accessibility client, so its words can't be read back here).
            workspace.devFollowed(follows)
            guard let conversation = workspace.conversation(task) else { return }
            var opened: [String] = []
            let pane = TaskDetails(workspace: workspace, inbox: app.inbox, navigation: app.navigation, row: nil, conversation: conversation)
            {
                opened.append($0)
            }
            .frame(width: 380, height: 520).background(Theme.card)
            // In a hosting view, as the window has it (ImageRenderer draws no ScrollView's content), never on a display.
            let host = NSHostingView(rootView: pane)
            host.frame = NSRect(x: 0, y: 0, width: 380, height: 520)
            let holder = NSWindow(contentRect: host.frame, styleMask: .borderless, backing: .buffered, defer: false)
            holder.contentView = host
            holder.setFrameOrigin(DevWindow.away)
            host.layoutSubtreeIfNeeded()
            await pause(0.5)
            let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds)
            if let rep { host.cacheDisplay(in: host.bounds, to: rep) }
            let png = rep?.representation(using: .png, properties: [:])
            // Blank (every pixel one colour) means nothing was drawn.
            let first = rep?.colorAt(x: 0, y: 0)
            let drawn =
                rep.map { r in
                    stride(from: 0, to: r.pixelsHigh, by: 4).contains { y in
                        stride(from: 0, to: r.pixelsWide, by: 4).contains { x in r.colorAt(x: x, y: y) != first }
                    }
                } ?? false
            holder.isReleasedWhenClosed = false
            holder.close()
            let file = out.appendingPathComponent("details-links.png")
            try? png?.write(to: file)
            check(
                "Details: the pane draws its links by issue (look at the image)", drawn,
                "\(file.path); follows \(workspace.followed.filter { $0.session == conversation.id }.count) of \(workspace.followed.count)",
                how: "render")
            workspace.devFollowed(nil)
        }

        /// A lead in a folder that is no repository writes a table of pull requests and heads: the ones it follows link
        /// to their repository, each head to its row's; the one it doesn't follow, and its head, stay text.
        func bareReferences(_ workspace: Workspace) {
            let json = ["13963", "13964"].map {
                #"{"session":"\#(task)","topic":"github/zero-e2e/app/\#($0)","at":0,"summary":"","lastPoll":0,"mine":false,"about":[],"new":false,"detail":""}"#
            }
            guard let follows = try? JSONDecoder().decode([ZerodLink.Followed].self, from: Data("[\(json.joined(separator: ","))]".utf8))
            else { return check("Links: bare references' follows decode", false, "fixture didn't decode", how: "call") }
            workspace.devFollowed(follows)
            defer { workspace.devFollowed(nil) }
            let folder = FileManager.default.temporaryDirectory.appendingPathComponent("zero-e2e-worktrees-\(UUID().uuidString)")
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            defer { try? FileManager.default.removeItem(at: folder) }
            let text = """
                | PR | Head | Waiting for |
                |---|---|---|
                | #13963 | 87c01f9a1e | You. |
                | #13969 | 8fe807c9eb | Merge it after #13964. |
                """
            let rich = MarkdownText.render(
                text, size: 14.5, compact: false, links: MarkdownText.links(cwd: folder.path, yours: false, task: task))
            var found: [String] = []
            rich.enumerateAttribute(.link, in: NSRange(location: 0, length: rich.length)) { value, range, _ in
                guard let url = (value as? URL) ?? (value as? String).flatMap(URL.init(string:)) else { return }
                found.append(
                    "\((rich.string as NSString).substring(with: range).trimmingCharacters(in: .whitespacesAndNewlines)) → \(url.absoluteString)"
                )
            }
            let want = [
                "#13963 → https://github.com/zero-e2e/app/pull/13963", "87c01f9a1e → https://github.com/zero-e2e/app/commit/87c01f9a1e",
                "#13964 → https://github.com/zero-e2e/app/pull/13964",
            ]
            check("Links: a table's followed PRs and their heads link to their repository", found == want, "\(found)", how: "render")
        }

        // MARK: Agents

        /// A desktop_ call of this task's, through zerod to Zero Dev (attached as its desktop): what zerod answers.
        func desktop(_ tool: String, _ args: [String: Any] = [:]) async -> (ok: Bool, text: String) {
            guard let link = try? ZerodLink() else { return (false, "no zerod") }
            defer { link.close() }
            do {
                let r = try await link.call("desktopCall", ["session": task, "tool": tool, "args": args]) as? [String: Any]
                return (true, (r?["content"] as? [[String: Any]] ?? []).compactMap { $0["text"] as? String }.joined(separator: "\n"))
            } catch { return (false, "\(error)") }
        }

        /// The ref of the first line of a desktop_read with all these words.
        func ref(in lines: String, _ words: String...) -> String? {
            guard
                let line = lines.split(separator: "\n").first(where: { line in
                    words.allSatisfy { line.localizedCaseInsensitiveContains($0) }
                }),
                let found = line.range(of: #"\[e\d+\]"#, options: .regularExpression)
            else { return nil }
            return String(line[found].dropFirst().dropLast())
        }

        /// An agent uses Zero Dev's own window through the desktop tools: allowed on the card, it reads the window and
        /// moves around it through accessibility (no permission needed for an app's own tree, so nothing asks the
        /// system); the composer, an ask's card and Settings refuse it. Nothing here posts events or captures the screen.
        func desktopDrives(_ window: NSWindow) async {
            app.navigation.place = .task(task)
            let listed = await desktop("desktop_apps")
            check(
                "Zero Dev is zerod's desktop: desktop_apps answers",
                listed.ok && listed.text.contains("Accessibility:") && listed.text.contains("Screen: unlocked"),
                String(listed.text.prefix(120)), how: "call")
            let started = Date()
            var took = 0
            let reading = Task {
                let read = await self.desktop("desktop_read", ["app": "com.arsen.zero.dev"])
                took = Int(Date().timeIntervalSince(started) * 1000)
                return read
            }
            var card: Ask?
            _ = await until(5) {
                card = self.app.store.open.first { $0.title.contains("use Zero Dev") }
                return card != nil
            }
            if let card, let allow = card.options.firstIndex(of: "Allow for this task") { app.store.choose(card.id, option: allow) }
            let read = await reading.value
            check(
                "The user allows Zero Dev for the task on a card, and desktop_read gives its window's tree",
                card != nil && read.ok && read.text.contains("[e"),
                "card \(card?.title ?? "none"); card to tree \(took) ms, \(read.text.split(separator: "\n").count) lines; \(read.text.prefix(160))",
                how: "call")
            // The composer is the user's voice: agents reach a task with zero send, never by typing as the user.
            let composer = ref(in: read.text, "text area") ?? ref(in: read.text, "text field")
            let typed = await desktop(
                "desktop_type", ["app": "com.arsen.zero.dev", "ref": composer ?? "e0", "text": "typed by the desktop"])
            let landed = views(NSTextView.self, in: window.contentView).contains { $0.string.contains("typed by the desktop") }
            check(
                "An agent can't type into the user's composer", composer != nil && typed.text.contains("act on Zero") && !landed,
                "ref \(composer ?? "none"): \(typed.text.prefix(100)), landed \(landed)", how: "call")
            // Navigation stays the agent's: the sidebar's Scratchpads, pressed through accessibility, opens them.
            let pads = ref(in: read.text, "Scratchpads")
            let went = await desktop("desktop_click", ["app": "com.arsen.zero.dev", "ref": pads ?? "e0"])
            let moved = await until(3) { self.app.navigation.place == .pads }
            check(
                "An agent can still move around Zero: a sidebar link pressed opens its page", pads != nil && went.ok && moved,
                "ref \(pads ?? "none"): \(went.text.prefix(100)), at \(self.app.navigation.place)", how: "call")
            app.navigation.place = .task(task)
            await pause(0.3)
            let asked = try? await ZerodLink().call(
                "agentAsk",
                ["session": task, "args": ["tool": "ask", "question": "Ship the desktop check?", "options": ["Ship it", "Hold"]]])
            _ = await until(5) { self.app.store.open.contains { $0.title == "Ship the desktop check?" } }
            await pause(0.5)
            let again = await desktop("desktop_read", ["app": "com.arsen.zero.dev"])
            let ship = ref(in: again.text, "Ship it")
            let pressed = await desktop("desktop_click", ["app": "com.arsen.zero.dev", "ref": ship ?? "e0"])
            let open = app.store.open.contains { $0.title == "Ship the desktop check?" && $0.state == .waiting }
            check(
                "An agent can't press an ask's own buttons in Zero",
                ship != nil && !pressed.ok && pressed.text.contains("act on Zero") && open,
                "ref \(ship ?? "none"), \(pressed.text.prefix(120)), still open \(open)", how: "call")
            // By where it is, as much as by its ref: x and y on the card refuse too, before any event is made.
            let at = center(in: again.text, "Ship it")
            let clicked = await desktop("desktop_click", ["app": "com.arsen.zero.dev", "x": at?.x ?? 0, "y": at?.y ?? 0])
            check(
                "Nor click it by x and y", at != nil && clicked.text.contains("act on Zero"),
                "at \(String(describing: at)): \(clicked.text.prefix(100))",
                how: "call")
            // Nor drag onto it: both ends are checked before anything moves.
            let dragged = await desktop(
                "desktop_drag", ["app": "com.arsen.zero.dev", "from": ["x": 40, "y": 200], "to": ["x": at?.x ?? 0, "y": at?.y ?? 0]])
            check("Nor drag onto it", at != nil && dragged.text.contains("act on Zero"), String(dragged.text.prefix(100)), how: "call")
            if let id = (asked as? [String: Any])?["id"] as? String { app.store.choose(id, option: 1) }

            // A picture of Zero Dev's own window, drawn by itself (no permission), one pixel per point.
            let shot =
                try? await ZerodLink().call(
                    "desktopCall", ["session": task, "tool": "desktop_screenshot", "args": ["app": "com.arsen.zero.dev"]]) as? [String: Any]
            let parts = shot?["content"] as? [[String: Any]] ?? []
            let image = (parts.first { $0["type"] as? String == "image" }?["data"] as? String).flatMap { Data(base64Encoded: $0) }
                .flatMap(NSBitmapImageRep.init(data:))
            let colours =
                image.map { rep in
                    Set(
                        stride(from: 0, to: rep.pixelsWide, by: 37).flatMap { x in
                            stride(from: 0, to: rep.pixelsHigh, by: 41).compactMap {
                                rep.colorAt(x: x, y: $0)?.usingColorSpace(.deviceRGB)?.redComponent
                            }
                        }
                    ).count
                } ?? 0
            let frame = window.frame.size
            check(
                "desktop_screenshot gives Zero Dev's window as Zero draws it, a pixel a point",
                image?.pixelsWide == Int(frame.width) && image?.pixelsHigh == Int(frame.height) && colours > 3,
                "\(image.map { "\($0.pixelsWide)x\($0.pixelsHigh)" } ?? "no image") for a \(Int(frame.width))x\(Int(frame.height)) window, \(colours) shades; \(parts.compactMap { $0["text"] as? String }.joined().prefix(100))",
                how: "call")
            // A film needs Screen Recording, which Zero Dev never has: it says so, and asks the system nothing.
            let film = await desktop("desktop_record", ["app": "com.arsen.zero.dev", "action": "start"])
            check(
                "desktop_record without Screen Recording says to ask the user", film.text.contains("Screen Recording permission"),
                String(film.text.prefix(120)), how: "call")

            // Settings are the user's: read, yes; pressed, no.
            app.navigation.place = .settings
            var settings = (ok: false, text: "")
            var button: String?
            _ = await until(5) {
                settings = await self.desktop("desktop_read", ["app": "com.arsen.zero.dev"])
                button = self.ref(in: settings.text, "button")
                return button != nil
            }
            let inSettings = await desktop("desktop_click", ["app": "com.arsen.zero.dev", "ref": button ?? "e0"])
            check(
                "An agent can't act in Zero's Settings", button != nil && inSettings.text.contains("act on Zero"),
                "ref \(button ?? "none, read: \(settings.text.prefix(300))"): \(inSettings.text.prefix(100))", how: "call")
            app.navigation.place = .task(task)
            await pause(0.3)

            // The control bar's Stop: what drives is shown, Stop takes the desktop back, and the task is told once.
            _ = await desktop("desktop_read", ["app": "com.arsen.zero.dev"])
            let shown = Desktop.shared.driving
            Desktop.shared.stop()
            await pause(0.3)
            let stopped = await desktop("desktop_read", ["app": "com.arsen.zero.dev"])
            check(
                "Stop takes the desktop back from the task", shown?.app == "Zero Dev" && stopped.text.contains("stopped"),
                "driving \(shown.map { "\($0.task) in \($0.app)" } ?? "nothing"): \(stopped.text.prefix(100))", how: "call")
        }

        /// The @ list on the New task page draws over everything there, Zero's mark and name too, and hides them: the
        /// window drawn by itself (as desktop_screenshot draws it) before "@" is typed and with the list open, the
        /// pixels of the name's letters change under the list; drawn on top, they'd stay as they were.
        func newTaskSuggestions(_ workspace: Workspace, _ window: NSWindow) async {
            let name = "New task: the @ list draws over Zero's mark and name, and hides them"
            let loops = ["e2e-one", "e2e-two", "e2e-three"]
            for loop in loops { _ = await workspace.saveLoop(loop, description: "A loop for the checks", body: "Check.") }
            defer { Task { for loop in loops { await workspace.deleteLoop(loop) } } }
            app.navigation.place = .home
            guard await until(5, { loops.allSatisfy { loop in workspace.loops.contains { $0.name == loop } } }) else {
                return check(name, false, "loops \(workspace.loops.map(\.name))", how: "render")
            }
            // Where the name is, from accessibility (the tallest "Zero": the sidebar has a small one), in the window's
            // points from its top left. Accessibility counts from the top of the main display.
            let own = AXUIElementCreateApplication(getpid())
            func all(_ e: AXUIElement, _ depth: Int = 0) -> [AXUIElement] {
                depth > 60 ? [] : [e] + DesktopHands.children(e).flatMap { all($0, depth + 1) }
            }
            var mark = CGRect.null
            _ = await until(5) {
                mark =
                    DesktopHands.windows(own).flatMap { all($0) }
                    .filter {
                        DesktopHands.string($0, kAXRoleAttribute) == "AXStaticText" && DesktopHands.string($0, kAXValueAttribute) == "Zero"
                    }
                    .map(DesktopHands.frameOf).max { $0.height < $1.height } ?? .null
                return mark.height > 20
            }
            let top = (NSScreen.screens.first?.frame.height ?? 0) - window.frame.maxY
            // The mark and the name: the mark is about 40 pt before the name's letters.
            let area = CGRect(x: mark.minX - window.frame.minX - 42, y: mark.minY - top, width: mark.width + 42, height: mark.height)
                .integral
            func drawn() -> NSBitmapImageRep? {
                guard let view = window.contentView?.superview ?? window.contentView,
                    let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds)
                else { return nil }
                view.cacheDisplay(in: view.bounds, to: rep)
                return rep
            }
            func light(_ rep: NSBitmapImageRep, _ x: Int, _ y: Int) -> CGFloat {
                // One pixel a point or two: the rep's own scale.
                let scale = CGFloat(rep.pixelsWide) / rep.size.width
                return rep.colorAt(x: Int(CGFloat(x) * scale), y: Int(CGFloat(y) * scale))?.usingColorSpace(.deviceRGB)?
                    .brightnessComponent ?? -1
            }
            let points = stride(from: Int(area.minX), to: Int(area.maxX), by: 1).flatMap { x in
                stride(from: Int(area.minY), to: Int(area.maxY), by: 1).map { (x, $0) }
            }
            // The composer: the editable text just under the name (a kept task page's is elsewhere, hidden).
            let field = views(NSTextView.self, in: window.contentView).first { field in
                let below = window.frame.height - field.convert(field.bounds, to: nil).maxY - area.maxY
                return field.isEditable && below > 0 && below < 120
            }
            guard !area.isEmpty, let field, let before = drawn() else {
                return check(name, false, "name \(mark), area \(area), field \(field != nil), picture \(drawn() != nil)", how: "render")
            }
            // The letters: pixels far from the halo around them (the page's colour, at the area's corner).
            let halo = light(before, Int(area.minX) + 1, Int(area.minY) + 1)
            let ink = points.filter { abs(light(before, $0.0, $0.1) - halo) > 0.4 }
            window.makeFirstResponder(field)
            // What a typed "@" ends in (a posted key reaches no field in a window on no display), over whatever was there.
            field.insertText("@", replacementRange: NSRange(location: 0, length: (field.string as NSString).length))
            var kept = ink.count
            var after: NSBitmapImageRep?
            _ = await until(3) {
                after = drawn()
                kept = after.map { rep in ink.filter { abs(light(rep, $0.0, $0.1) - light(before, $0.0, $0.1)) < 0.1 }.count } ?? ink.count
                return ink.count > 50 && kept * 5 < ink.count
            }
            let files = [("new-task-before.png", before), ("new-task-at.png", after)].compactMap { file, rep in
                rep.flatMap { $0.representation(using: .png, properties: [:]) }.map { png -> String in
                    let url = out.appendingPathComponent(file)
                    try? png.write(to: url)
                    return url.path
                }
            }
            check(
                name, ink.count > 50 && kept * 5 < ink.count,
                "\(DesktopHands.locked ? "screen locked: " : "")text \"\(field.string)\"; the name's \(ink.count) letter pixels at \(area), \(kept) the same with the list open; \(files.joined(separator: ", "))",
                how: "render")
            field.insertText("", replacementRange: NSRange(location: 0, length: (field.string as NSString).length))
            app.navigation.place = .task(task)
            await pause(0.3)
        }

        /// The middle of the first element with these words in a desktop_read, in the window's points.
        func center(in lines: String, _ words: String...) -> (x: Double, y: Double)? {
            guard
                let line = lines.split(separator: "\n").first(where: { line in
                    words.allSatisfy { line.localizedCaseInsensitiveContains($0) }
                }),
                let found = line.range(of: #"(-?\d+),(-?\d+) (\d+)x(\d+)"#, options: .regularExpression)
            else { return nil }
            let n = line[found].split(whereSeparator: { $0 == "," || $0 == " " || $0 == "x" }).compactMap { Double($0) }
            return n.count == 4 ? (n[0] + n[2] / 2, n[1] + n[3] / 2) : nil
        }

        /// The model selector's effort slider, read from what the selector would show (it never opens here): the level
        /// its chip names, and a level slid to, on the new task page with no model picked and on a task.
        func effortSlider() async {
            let selector = WorkspaceSelector.shared
            func shown(_ chip: String) -> (state: SelectorState, row: SelectorRow)? {
                selector.devShown = nil
                selector.devChips[chip]?()
                guard let state = selector.devShown, let row = state.sections.flatMap(\.rows).first(where: \.selected) else { return nil }
                return (state, row)
            }
            // Levels that aren't the model's default, so the default showing instead fails.
            let first = ComposerRows.catalogue(.claude).first
            let others = (first?.levels ?? []).map(\.id).filter { $0 != first?.defaultLevel }
            guard others.count >= 2 else {
                return check("Claude's first model has effort levels", false, "\(first?.id ?? "none")", how: "call")
            }
            let defaults = UserDefaults.standard
            let provider = defaults.string(forKey: "workspaceProvider"), kept = NewTaskChoice.kept(for: .claude)
            defaults.set("claude", forKey: "workspaceProvider")
            NewTaskChoice.keep(.claude, model: "", effort: others[0])
            app.navigation.place = .home
            await pause(0.8)
            let new = shown("new.agent")
            let opened = new.flatMap { $0.state.level(of: $0.row) }
            new.map { $0.state.slide(to: others[1], on: $0.row) }
            let slid = new.flatMap { $0.state.level(of: $0.row) }
            check(
                "New task, no model picked: the effort slider shows the chip's level and slides",
                opened == others[0] && slid == others[1] && NewTaskChoice.kept(for: .claude).effort == others[1],
                "\(new?.row.id ?? "no selector (chips: \(selector.devChips.keys.sorted()))"): opened at \(opened ?? "nil") (chip \(others[0])), slid to \(slid ?? "nil"), kept \(NewTaskChoice.kept(for: .claude).effort)",
                how: "call")
            NewTaskChoice.keep(.claude, model: kept.model, effort: kept.effort, advisor: kept.advisor)
            if let provider {
                defaults.set(provider, forKey: "workspaceProvider")
            } else {
                defaults.removeObject(forKey: "workspaceProvider")
            }

            app.navigation.place = .task(task)
            await pause(0.8)
            let chip = "task.\(task).agent"
            let open = shown(chip)
            let level = open.flatMap { s in s.row.levels.map(\.id).first { $0 != s.state.level(of: s.row) } }
            if let open, let level { open.state.slide(to: level, on: open.row) }
            let moved = open.flatMap { $0.state.level(of: $0.row) }
            await pause(0.3)
            let again = shown(chip).flatMap { $0.state.level(of: $0.row) }
            check(
                "A task's effort slider moves to the level slid to, and opens on it again",
                level != nil && moved == level && again == level,
                "\(open?.row.id ?? "no selector"): slid to \(level ?? "nil"), shows \(moved ?? "nil"), reopened at \(again ?? "nil")",
                how: "call")
        }

        /// The task's composer never scrolls past its text: no elasticity either way; a trackpad gesture over it, pushed
        /// past either end, leaves the clip view's bounds inside the document while it runs and once it settles; on text
        /// that fits nothing moves, the conversation behind included. Posted events move no scroll view in a window on
        /// no display, so how far it scrolled is evidence only.
        func composerOverscroll(_ window: NSWindow) async {
            let name = "The composer has no elasticity, and a scroll past its ends leaves it inside its text"
            app.navigation.place = .task(task)
            await pause(0.5)
            guard
                let scroll = views(ComposeScroll.self, in: window.contentView).first(where: {
                    !$0.isHiddenOrHasHiddenAncestor && $0.frame.width > 0 && ($0.documentView as? NSTextView)?.isEditable == true
                }),
                let field = scroll.documentView as? NSTextView
            else { return check(name, false, "no composer", how: "call") }
            let conversation = views(NSScrollView.self, in: window.contentView).filter {
                !($0 is ComposeScroll) && !$0.isHiddenOrHasHiddenAncestor
            }
            .max { $0.frame.height < $1.frame.height }
            let elastic = (scroll.verticalScrollElasticity, scroll.horizontalScrollElasticity)
            // An elastic scroll view takes a gesture in a loop of its own, waiting on events that never come here.
            guard elastic == (.none, .none) else {
                return check(
                    name, false, "elasticity vertical \(elastic.0.rawValue) horizontal \(elastic.1.rawValue), not none", how: "call")
            }
            let kept = field.string
            func set(_ text: String) async {
                window.makeFirstResponder(field)
                field.insertText(text, replacementRange: NSRange(location: 0, length: (field.string as NSString).length))
                await pause(0.4)
            }
            /// A trackpad gesture over the field's middle, `dy` points a step for eight steps (windowed events made
            /// scrolls through their CGEvents), each given to the field's scroll view itself: the window's hit test
            /// finds SwiftUI's hosting view there. How far the clip view went past the text's top or foot, read after
            /// each event and as it settles.
            func gesture(_ dy: Double) async -> (past: CGFloat, top: CGFloat) {
                let clip = scroll.contentView
                var past: CGFloat = 0
                func sample() {
                    let doc = scroll.documentView?.frame.height ?? 0
                    past = max(past, -clip.bounds.minY, clip.bounds.maxY - max(doc, clip.bounds.height))
                }
                let at = inWindow(scroll, CGPoint(x: scroll.bounds.midX, y: scroll.bounds.height / 2))
                let phases: [(CGScrollPhase, Double)] = [(.began, 0)] + Array(repeating: (.changed, dy), count: 8) + [(.ended, 0)]
                var events: [NSEvent] = []
                for (phase, step) in phases {
                    guard
                        let made = NSEvent.mouseEvent(
                            with: .mouseMoved, location: at, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                            windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 0, pressure: 0),
                        let cg = made.cgEvent
                    else { continue }
                    cg.type = .scrollWheel
                    cg.setIntegerValueField(.scrollWheelEventIsContinuous, value: 1)
                    cg.setIntegerValueField(.scrollWheelEventScrollPhase, value: Int64(phase.rawValue))
                    cg.setIntegerValueField(.scrollWheelEventPointDeltaAxis1, value: Int64(step))
                    cg.setDoubleValueField(.scrollWheelEventFixedPtDeltaAxis1, value: step)
                    if let e = NSEvent(cgEvent: cg), e.window === window { events.append(e) }
                }
                for e in events {
                    scroll.scrollWheel(with: e)
                    sample()
                }
                for _ in 0..<10 {
                    await pause(0.05)
                    sample()
                }
                return (past, clip.bounds.minY)
            }
            let behind = conversation?.contentView.bounds.origin
            await set("A short line")
            let fitsUp = await gesture(40), fitsDown = await gesture(-40)
            let behindAfter = conversation?.contentView.bounds.origin
            await set((1...40).map { "Line \($0)" }.joined(separator: "\n"))
            scroll.contentView.scroll(to: .zero)
            scroll.reflectScrolledClipView(scroll.contentView)
            // Toward one end, the other, and back: past both ends whichever way the deltas' sign scrolls.
            let long = [await gesture(400), await gesture(-400), await gesture(400)]
            let doc = scroll.documentView?.frame.height ?? 0, height = scroll.contentView.bounds.height
            await set(kept)
            let past = ([fitsUp, fitsDown] + long).map(\.past).max() ?? 0
            let moved = long.map(\.top).max() ?? 0
            check(
                // Moved stays evidence, not a condition: made events don't scroll a window on no display. The bounce
                // under a real trackpad is the user's to see.
                name, elastic == (.none, .none) && past < 0.5 && doc > height && behind == behindAfter,
                "elasticity vertical \(elastic.0.rawValue) horizontal \(elastic.1.rawValue) (none is \(NSScrollView.Elasticity.none.rawValue)); past the ends at most \(past) pt (fits \(fitsUp.past), \(fitsDown.past); long \(long.map(\.past))); long text \(doc) pt in \(height) pt, scrolled to \(long.map(\.top))\(moved > 0 ? "" : " (the gesture moved nothing: no scroll view moves for made events in a window on no display)"); conversation behind \(behind.map { "\($0)" } ?? "none") then \(behindAfter.map { "\($0)" } ?? "none")",
                how: "call"
            )
        }

        /// A long conversation at its end as an ask's card comes up on the composer (the end's room growing with it), then
        /// a trackpad gesture pushed on past the end, and its momentum. The page goes to its new end and stops: never past
        /// it, never back and forth (where its clip view is, every frame from before the ask until it has settled).
        /// AppKit scrolls no window on no display for made events, so the gesture moves nothing here: it is given anyway,
        /// and what the page does meanwhile counted.
        func conversationEnd(_ workspace: Workspace, _ window: NSWindow) async {
            let name = "A conversation at its end stays still as its ask comes and a trackpad pushes on past it"
            guard let long = await adoptTask(label: "Zero Dev e2e long", answers: 40),
                await until(10, { workspace.conversation(long) != nil })
            else { return check(name, false, "no long task", how: "event") }
            defer { Task { await workspace.archive(long) } }
            await workspace.pause([long])
            /// The conversation's scroll view: many pages tall, the tallest shown.
            func conversation() -> NSScrollView? {
                views(NSScrollView.self, in: window.contentView).filter {
                    !$0.isHiddenOrHasHiddenAncestor && !($0 is ComposeScroll)
                        && ($0.documentView?.frame.height ?? 0) > $0.contentView.bounds.height * 3
                }.max(by: { $0.frame.height < $1.frame.height })
            }
            // Every move of its clip view from the moment it opens (a frame's timer missed a jump there and back within one
            // pass): kept to its end as its rows measure themselves, it goes one way.
            // The first scroll view in the window that is many pages tall as it moves: the conversation (the sidebar easing
            // to the task's row is another, its first move too short to pass).
            var ys: [CGFloat] = [], followed: NSClipView?
            let watch = NotificationCenter.default.addObserver(forName: NSView.boundsDidChangeNotification, object: nil, queue: nil) {
                note in
                MainActor.assumeIsolated {
                    guard let clip = note.object as? NSClipView, let scroll = clip.enclosingScrollView, !(scroll is ComposeScroll),
                        scroll.window === window
                    else { return }
                    if followed == nil, (scroll.documentView?.frame.height ?? 0) > clip.bounds.height * 5 { followed = clip }
                    guard clip === followed else { return }
                    ys.append(clip.bounds.origin.y)
                }
            }
            app.navigation.place = .task(long)
            await pause(2)
            let scrolls = views(NSScrollView.self, in: window.contentView).filter { !$0.isHiddenOrHasHiddenAncestor }
            guard let scroll = conversation(), followed == nil || followed === scroll.contentView else {
                NotificationCenter.default.removeObserver(watch)
                let found = scrolls.map {
                    "\(type(of: $0)) \(Int($0.documentView?.frame.height ?? 0)) in \(Int($0.contentView.bounds.height))"
                }
                return check(name, false, "no conversation scroll view: \(found)", how: "event")
            }
            let clip = scroll.contentView
            func end() -> CGFloat { (scroll.documentView?.frame.height ?? 0) - clip.bounds.height + scroll.contentInsets.bottom }
            // At its end once its rows have measured themselves (a step of the composer's can come a moment later).
            _ = await until(3) { abs(clip.bounds.origin.y - end()) < 1 }
            let opened = (clip.bounds.origin.y, end())
            // As it opens: to its end in one way, never back to where it first was.
            let open = ys.count
            _ = try? await ZerodLink().call(
                "agentAsk", ["session": long, "args": ["tool": "ask", "question": "Carry on?", "options": ["Yes", "No"]]])
            await pause(2)
            let card = ys.count
            /// A trackpad's: the fingers' phase or, let go, its momentum's; `dy` toward the end, whatever the direction
            /// setting. Made as it's given, its timestamp then.
            func event(_ phase: CGScrollPhase?, momentum: CGMomentumScrollPhase = .none, _ dy: Double) -> NSEvent? {
                guard let cg = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: Int32(-dy), wheel2: 0, wheel3: 0)
                else { return nil }
                cg.setIntegerValueField(.scrollWheelEventIsContinuous, value: 1)
                cg.setIntegerValueField(.scrollWheelEventScrollPhase, value: Int64(phase?.rawValue ?? 0))
                cg.setIntegerValueField(.scrollWheelEventMomentumPhase, value: Int64(momentum.rawValue))
                return NSEvent(cgEvent: cg)
            }
            let gesture: [() -> NSEvent?] =
                [{ event(.began, 0) }] + Array(repeating: { event(.changed, 24) }, count: 12) + [{ event(.ended, 0) }]
                + [{ event(nil, momentum: .begin, 30) }]
                + stride(from: 28.0, to: 1, by: -2).map { dy in { event(nil, momentum: .continuous, dy) } }
                + [{ event(nil, momentum: .end, 0) }]
            let phases = gesture.compactMap { $0().map { "\($0.phase.rawValue)/\($0.momentumPhase.rawValue)" } }
            for make in gesture {
                if let e = make() { scroll.scrollWheel(with: e) }
                await pause(1.0 / 60)
            }
            // So the same gesture as the scroll view carries one out on a display: a live scroll, the clip view moved
            // a frame at a time as far as AppKit lets it, fingers then momentum.
            let hand: [CGFloat] = Array(repeating: 24, count: 12) + stride(from: 30.0, to: 1, by: -2).map { CGFloat($0) }
            NotificationCenter.default.post(name: NSScrollView.willStartLiveScrollNotification, object: scroll)
            for dy in hand {
                var bounds = clip.bounds
                bounds.origin.y += dy
                clip.scroll(to: clip.constrainBoundsRect(bounds).origin)
                scroll.reflectScrolledClipView(clip)
                NotificationCenter.default.post(name: NSScrollView.didLiveScrollNotification, object: scroll)
                await pause(1.0 / 60)
            }
            NotificationCenter.default.post(name: NSScrollView.didEndLiveScrollNotification, object: scroll)
            await pause(1)
            // The end shorter while the page keeps to it (the composer's lines gone, as a card's step makes it): AppKit
            // holds the clip view inside the shorter page before SwiftUI reads where it is.
            let composer =
                views(ComposeScroll.self, in: window.contentView).first {
                    !$0.isHiddenOrHasHiddenAncestor && ($0.documentView as? NSTextView)?.isEditable == true
                }?.documentView as? NSTextView
            let kept = composer?.string ?? ""
            func write(_ text: String) {
                guard let composer else { return }
                window.makeFirstResponder(composer)
                composer.insertText(text, replacementRange: NSRange(location: 0, length: (composer.string as NSString).length))
            }
            write("One\nTwo\nThree\nFour")
            await pause(1.5)
            let shrink = ys.count
            write("")
            await pause(3)
            NotificationCenter.default.removeObserver(watch)
            write(kept)
            // Back and forth: a move one way after a move the other (half a point either way is no move); the gesture
            // and the end shrinking each one way at most.
            func turns(_ ys: ArraySlice<CGFloat>) -> Int {
                var turns = 0, last: CGFloat = 0
                for (a, b) in zip(ys, ys.dropFirst()) where abs(b - a) > 0.5 {
                    if last != 0, (b - a).sign != last.sign { turns += 1 }
                    last = b - a
                }
                return turns
            }
            let opening = turns(ys.prefix(open))
            let shook = (gestured: turns(ys.prefix(shrink).dropFirst(max(0, open - 1))), shrunk: turns(ys.dropFirst(shrink)))
            let settled = ys.last ?? 0, now = end()
            check(
                name,
                opened.1 > 100 && abs(opened.0 - opened.1) < 1 && composer != nil && abs(settled - now) < 1 && opening == 0
                    && shook == (0, 0)
                    && ys.count > 2 && scroll.verticalScrollElasticity == .none,
                "opened at \(opened.0) of \(opened.1), settled at \(settled) of \(now); \(ys.count) moves (\(open) as it opened, \(card) before the gesture: phase/momentum \(phases.prefix(2)) … \(phases.suffix(2)); \(shrink) before the end shrank, composer \(composer != nil)): \(opening) turns as it opened, \(shook.gestured) as its ask came and the gesture pushed, \(shook.shrunk) as the end shrank; elasticity \(scroll.verticalScrollElasticity.rawValue) (none is \(NSScrollView.Elasticity.none.rawValue)); y \(ys.map { Int($0.rounded()) })"
            )
            app.navigation.place = .task(task)
        }

        /// An image pasted (⌘V) into an ask's "Something else…": a tile over the words in the box, not its path; the
        /// answer the agent reads keeps the path. The paste reads a pasteboard of the checks' own, never the user's.
        func askPaste(_ window: NSWindow) async {
            app.navigation.place = .task(task)
            let asked =
                try? await ZerodLink().call(
                    "agentAsk",
                    [
                        "session": task,
                        "args": ["tool": "ask", "question": "Paste a picture?", "options": ["All right", "Something else…"]],
                    ])
                as? [String: Any]
            guard let id = asked?["id"] as? String, await until(5, { self.app.store.ask(id) != nil }) else {
                return check("An ask to paste into", false, "\(String(describing: asked))", how: "call")
            }
            app.inbox.drafts[id] = "broken:"
            app.inbox.choose(1, on: id)
            await pause(0.6)
            let board = NSPasteboard(name: .init("com.arsen.zero.dev.e2e"))
            board.clearContents()
            board.writeObjects([
                NSImage(size: NSSize(width: 8, height: 8), flipped: false) {
                    NSColor.red.setFill(); $0.fill(); return true
                }
            ])
            Attachments.pasteboard = board
            await key(9, "v", .command)
            Attachments.pasteboard = .general
            let draft = app.inbox.drafts[id] ?? ""
            let pasted = PastedImages.split(draft, folder: Attachments.folder.path)
            let fields =
                views(NSTextView.self, in: window.contentView).map(\.string)
                + views(NSTextField.self, in: window.contentView).map(\.stringValue)
            let field = fields.first { $0.contains("broken:") }
            check(
                "An image pasted into an ask's Something else… is a tile, its path not in the field",
                pasted.words == "broken:" && pasted.images.count == 1 && field != nil && field?.contains("/attachments/") == false,
                "draft \(draft); field \(field ?? "not found")", how: "event")
            app.inbox.send(id)
            _ = await until(3) { self.app.store.ask(id)?.answer != nil }
            let answer = app.store.ask(id)?.answer ?? ""
            check(
                "The answer the agent reads keeps the pasted image's path", !pasted.images.isEmpty && answer.contains(pasted.images[0]),
                answer, how: "call")
        }

        /// An agent of this task drives Zero Browser through zerod, and its tab shows in the task's panel.
        func agentDrives() async {
            app.navigation.pane = true
            let picked = await agent("browser_select", ["browser": "zero"])
            check("An agent picks Zero Browser through zerod", picked.ok, String(picked.text.prefix(100)), how: "call")
            let listed = await agent("browser_tabs", ["createIfEmpty": true])
            let tabId =
                listed.text.split(separator: "\n").lazy.compactMap { line -> Int? in
                    guard let d = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [[String: Any]] else { return nil }
                    return d.first?["tabId"] as? Int
                }.first ?? listed.text.range(of: #"\d{6,}"#, options: .regularExpression).flatMap { Int(listed.text[$0]) }
            check("Its browser_tabs opens a tab of its own", listed.ok && tabId != nil, String(listed.text.prefix(160)), how: "call")
            guard let tabId else { return }
            let went = await agent("browser_navigate", ["url": "https://example.com/", "tabId": tabId])
            let title = await agent("browser_js", ["text": "document.title", "tabId": tabId])
            check(
                "browser_navigate and browser_js work in it", went.ok && title.text.contains("Example Domain"),
                "\(went.text.prefix(60)) / \(title.text.prefix(60))", how: "call")
            let adopted = await until(5) { self.tabs.tabs.contains { $0.openedBy == self.task } }
            check("The agent's tab shows in the task's panel", adopted, "\(tabs.tabs.map(\.url))", how: "call")
            _ = await agent(
                "browser_js", ["text": "setTimeout(() => { window.answered = confirm('Go on?') }, 200); 'set'", "tabId": tabId])
            await pause(0.8)
            let blocked = await agent("browser_js", ["text": "1 + 1", "tabId": tabId])
            let answered = await agent("browser_dialog", ["accept": true, "tabId": tabId])
            let result = await agent("browser_js", ["text": "String(window.answered)", "tabId": tabId])
            check(
                "An agent's page dialog goes to the agent, not the user's card",
                blocked.text.contains("Go on?") && answered.ok && result.text.contains("true"),
                "\(blocked.text.prefix(80)) / \(result.text.suffix(20))", how: "call")
            let closed = await agent("browser_tab_close", ["tabId": tabId])
            let gone = await until(4) { !self.tabs.tabs.contains { $0.openedBy == self.task } }
            check("browser_tab_close closes it, in the panel too", closed.ok && gone, String(closed.text.prefix(80)), how: "call")
        }
    }

    extension DevE2E {
        // MARK: An answer that starts with code

        /// An answer whose first block is a fenced code block, finished (MarkdownText) and read out (RevealText): its
        /// panel whole inside its text view, its top corners rounded (drawn, not just worked out), its copy button inside it.
        func codeFirst() async {
            let answer =
                "```\nshipped:\n\nU-9924: third-party rows out of the overall status\nU-9801: ticking an Instructions to-do\n```\n\nAll three are live."
            let user = ConversationItem(id: "u1", turn: "t1", kind: .user(text: "What shipped?"), status: .done)
            let said = ConversationItem(id: "a1", turn: "t1", kind: .agent(text: answer, finalAnswer: true), status: .done)
            let playback = Playback()
            let start = Date()
            playback.update([user], conversation: "e2e-code-first", live: true, now: start)
            playback.update([user, said], conversation: "e2e-code-first", live: true, now: start)
            playback.advance(to: start.addingTimeInterval(0.05))
            playback.advance(to: start.addingTimeInterval(0.1))
            guard let readout = playback.readout("a1") else {
                return check("An answer starting with code is read out", false, "no readout", how: "render")
            }
            let views: [(String, AnyView)] = [
                ("finished", AnyView(MarkdownText(answer, size: 14.5))),
                ("read out", AnyView(RevealText(readout: readout, text: answer, cwd: Paths.dir.path))),
            ]
            for (name, view) in views {
                let host = NSHostingView(rootView: view.padding(.horizontal, 12).frame(width: 520, height: 260, alignment: .topLeading))
                host.frame = NSRect(x: 0, y: 0, width: 520, height: 260)
                let holder = NSWindow(contentRect: host.frame, styleMask: .borderless, backing: .buffered, defer: false)
                holder.isReleasedWhenClosed = false
                holder.contentView = host
                holder.setFrameOrigin(DevWindow.away)
                await pause(0.6)
                host.layoutSubtreeIfNeeded()
                guard let text = self.views(RichTextView.self, in: host).first, let storage = text.textStorage,
                    let layout = text.layoutManager, let container = text.textContainer
                else {
                    holder.close(); check("An answer starting with code, \(name): its panel whole", false, "no text view", how: "render");
                    continue
                }
                let panel = RichLayoutManager.panel(
                    for: NSRange(location: 0, length: (storage.string as NSString).range(of: "\n", options: .backwards).location),
                    storage: storage, manager: layout, container: container, origin: text.textContainerOrigin)
                // Drawn: the view's own pixels (no background, so the panel's fill is what isn't clear). At the panel's
                // left edge, its top row clear (a rounded corner); down its middle, the first row filled where the panel's top is.
                let rep = text.bitmapImageRepForCachingDisplay(in: text.bounds)
                if let rep { text.cacheDisplay(in: text.bounds, to: rep) }
                try? rep?.representation(using: .png, properties: [:])?.write(to: out.appendingPathComponent("code-first-\(name).png"))
                let scale = CGFloat(rep?.pixelsWide ?? 1) / max(1, text.bounds.width)
                func filled(_ x: CGFloat, _ y: CGFloat) -> Bool {
                    guard let rep, y >= 0, y < text.bounds.height else { return false }
                    return (rep.colorAt(x: Int(x * scale), y: Int(y * scale))?.alphaComponent ?? 0) > 0.01
                }
                let corner = filled(panel.minX + 0.5, max(0, panel.minY) + 0.5)
                let top = stride(from: 0, to: 40, by: 1 / scale).first { filled(panel.midX, $0) } ?? -1
                // The pointer over the panel: its copy button shows, inside it.
                let inWindow = text.convert(NSPoint(x: panel.midX, y: panel.midY), to: nil)
                if let move = NSEvent.mouseEvent(
                    with: .mouseMoved, location: inWindow, modifierFlags: [], timestamp: 0, windowNumber: holder.windowNumber,
                    context: nil, eventNumber: 0, clickCount: 0, pressure: 0)
                {
                    text.mouseMoved(with: move)
                }
                let button = text.subviews.first { $0 is NSHostingView<AnyView> && !$0.isHidden }?.frame
                let ok =
                    panel.minY >= 0 && !corner && abs(top - panel.minY) < 1 && button.map { panel.contains($0) && $0.minY >= 0 } == true
                check(
                    "An answer starting with code, \(name): its panel whole in its view, its copy button inside it", ok,
                    "panel \(panel) in \(text.bounds) (origin \(text.textContainerOrigin)); drawn top \(top), top-left corner filled \(corner); copy button \(button.map { "\($0)" } ?? "none")",
                    how: "render")
                holder.close()
            }
        }

        // MARK: A running step

        /// Red pixels in a view drawn as the window has it (cacheDisplay), and the spinner's grey ones: only inside
        /// its own frame (`spinner`, in pixels from the top left), as the step's text is grey too.
        static func pixels(_ rep: NSBitmapImageRep?, spinner: CGRect? = nil) -> (red: Int, grey: Int) {
            guard let rep else { return (0, 0) }
            var red = 0, grey = 0
            let inside = spinner?.intersection(CGRect(x: 0, y: 0, width: rep.pixelsWide, height: rep.pixelsHigh))
            // The page under the arc: the frame's corner, which a round arc leaves clear.
            let page = inside.flatMap { rep.colorAt(x: Int($0.minX), y: Int($0.minY))?.usingColorSpace(.sRGB)?.brightnessComponent }
            for y in 0..<rep.pixelsHigh {
                for x in 0..<rep.pixelsWide {
                    guard let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB), c.alphaComponent > 0.5 else { continue }
                    if c.redComponent > 0.75 && c.greenComponent < 0.45 && c.blueComponent < 0.45 { red += 1 }
                    guard let inside, let page, inside.contains(CGPoint(x: x, y: y)) else { continue }
                    let (r, g, b) = (c.redComponent, c.greenComponent, c.blueComponent)
                    if max(r, g, b) - min(r, g, b) < 0.08 && abs(c.brightnessComponent - page) > 0.15 { grey += 1 }
                }
            }
            return (red, grey)
        }

        func drawn(_ view: NSView, _ name: String) -> (red: Int, grey: Int) {
            view.layoutSubtreeIfNeeded()
            let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds)
            if let rep { view.cacheDisplay(in: view.bounds, to: rep) }
            try? rep?.representation(using: .png, properties: [:])?.write(to: out.appendingPathComponent("\(name).png"))
            // The spinner's frame in the picture's pixels, its rows counted from the top.
            let spinner = views(SpinnerView.self, in: view).first.flatMap { spinner -> CGRect? in
                guard let rep, view.bounds.width > 0 else { return nil }
                var frame = view.convert(spinner.bounds, from: spinner)
                if !view.isFlipped { frame.origin.y = view.bounds.height - frame.maxY }
                let scale = CGFloat(rep.pixelsWide) / view.bounds.width
                return CGRect(x: frame.minX * scale, y: frame.minY * scale, width: frame.width * scale, height: frame.height * scale)
            }
            return Self.pixels(rep, spinner: spinner)
        }

        /// A step still running shows its spinner, folded under its turn's heading and open: never SwiftUI's red mark
        /// for a view it can't draw (the spinner is an AppKit view). The turn's block alone, drawn as the window draws
        /// it; the window with the step in it too, as images to look at (its badges are red, so not counted).
        /// An option's key, and a chosen one's state, centred on its label's first line in every layout an option row
        /// comes in: alone, with lines under it, wrapping, docked, chosen. Drawn as the cards are, measured to the pixel.
        func optionKeys() async {
            let agent = AgentIdentity(name: "e2e", host: "mac")
            func choice(_ title: String, _ options: [String], leads: [String]? = nil, why: String? = nil) -> Ask {
                var ask = Ask(kind: .choice, title: title, options: options, agent: agent)
                ask.consequences = leads; ask.why = why
                return ask
            }
            // Two pictures, wide and tall, as a before and after.
            func pictured() -> Ask {
                var ask = choice("Which header?", ["Keep the new one", "Go back"], leads: ["Ships with the release", ""])
                ask.images = [(NSColor.systemBlue, 640, 360, "Before"), (NSColor.systemOrange, 300, 400, "After")].map {
                    color, w, h, caption in
                    let image = NSImage(size: NSSize(width: w, height: h), flipped: false) { rect in
                        color.setFill(); rect.fill(); return true
                    }
                    let file = out.appendingPathComponent("picture-\(caption).png")
                    if let tiff = image.tiffRepresentation,
                        let png = NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:])
                    {
                        try? png.write(to: file)
                    }
                    return Ask.Picture("\(file.path)|\(caption)", folder: "/")
                }
                return ask
            }
            let long = "Hold the release until the migration has run on every shard of the cluster, then ship"
            var chosen = choice("Ship it?", ["Hold the release", "Ship it now"], leads: ["Nothing changes today", ""])
            (chosen.state, chosen.choice, chosen.answer) = (.answered, 0, "Hold the release")
            let cases: [(String, Ask, Bool)] = [
                (
                    "notes",
                    choice(
                        "Which way?", ["Hover is enough", "Add a word", "Something else…"],
                        leads: ["The row stays as it is", "A red word beside the icon", ""], why: "It says it already"), false
                ),
                ("plain", choice("Which way?", ["Hover is enough", "Add a word"]), false),
                ("wrapping", choice("Which way?", [long, "Ship now"]), false),
                ("wrapping notes", choice("Which way?", [long, "Ship now"], leads: ["Users wait a day", "Users get it today"]), false),
                ("docked", choice("Which way?", ["Hover is enough", "Add a word"], leads: ["The row stays as it is", ""]), true),
                ("chosen", chosen, false),
                ("pictures", pictured(), false),
            ]
            struct Host: View {
                let ask: Ask, inbox: InboxController, docked: Bool
                @FocusState var focus: String?
                var body: some View {
                    CardView(ask: ask, controller: inbox, focus: $focus).environment(\.askDocked, docked)
                        .frame(width: 420).background(Theme.card)
                }
            }
            for (name, ask, docked) in cases {
                let host = NSHostingView(rootView: Host(ask: ask, inbox: app.inbox, docked: docked))
                host.frame = NSRect(origin: .zero, size: host.fittingSize)
                let holder = NSWindow(contentRect: host.frame, styleMask: .borderless, backing: .buffered, defer: false)
                holder.contentView = host
                holder.setFrameOrigin(DevWindow.away)
                host.layoutSubtreeIfNeeded()
                await pause(0.4)
                guard let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds) else { continue }
                host.cacheDisplay(in: host.bounds, to: rep)
                holder.isReleasedWhenClosed = false
                holder.close()
                let file = out.appendingPathComponent("option-keys-\(name.replacingOccurrences(of: " ", with: "-")).png")
                try? rep.representation(using: .png, properties: [:])?.write(to: file)
                let rows = Self.keyRows(rep, chosen: ask.state == .answered)
                let off = rows.map { $0.key - $0.letter }
                let worst = off.map(abs).max() ?? .infinity
                check(
                    "Options (\(name)): each key centred on its label's first line", rows.count >= 2 && worst <= 1,
                    "\(rows.count) rows; key minus capital centre, px: \(off.map { String(format: "%.1f", $0) }); \(file.lastPathComponent)",
                    how: "render")
                if let mark = rows.first?.mark {
                    check(
                        "Options (\(name)): the chosen one's tick centred on its first line", abs(mark - rows[0].letter) <= 1,
                        "tick minus capital centre \(String(format: "%.1f", mark - rows[0].letter)) px", how: "render")
                }
            }
        }

        /// Each option row of a card drawn at `rep`: the centre of its key box, of its label's first capital, and of the
        /// state icon at its end when chosen, in pixels down from its top. Keys sit 24 pt in (card 14, row 10), labels 52.
        static func keyRows(_ rep: NSBitmapImageRep, chosen: Bool) -> [(key: Double, letter: Double, mark: Double?)] {
            let scale = Double(rep.pixelsWide) / 420
            func lum(_ x: Int, _ y: Int) -> Double {
                guard let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { return 255 }
                return Double(c.redComponent + c.greenComponent + c.blueComponent) / 3 * 255
            }
            let px = { (pt: Double) in Int(pt * scale) }
            // Key boxes: runs of rows where the key's column differs from the row's surface just left of it.
            var keys: [(Int, Int)] = []
            var start: Int?
            for y in 0..<rep.pixelsHigh {
                let inKey = abs(lum(px(27), y) - lum(px(20), y)) > 3
                if inKey, start == nil { start = y }
                if !inKey, let s = start { if y - s >= px(14) { keys.append((s, y - 1)) }; start = nil }
            }
            return keys.map { top, bottom in
                let surface = lum(px(48), (top + bottom) / 2)
                // Its label's first letter (a capital): the ink in its first few points, from just above the key down.
                var ink: [Int] = []
                for y in max(0, top - px(6))...min(rep.pixelsHigh - 1, bottom + px(6)) {
                    if (px(52)..<px(59)).contains(where: { abs(lum($0, y) - surface) > 40 }) { ink.append(y) }
                }
                // Its first run: the first line's capital, not a second line below it.
                var run: [Int] = []
                for y in ink where run.isEmpty || y - run.last! <= 1 { run.append(y) }
                let letter = run.isEmpty ? -1 : Double(run.first! + run.last!) / 2
                var mark: Double?
                if chosen {
                    let xs = (px(380)..<px(404))
                    let marked = (top - px(6)...bottom + px(6)).filter { y in xs.contains { abs(lum($0, y) - surface) > 40 } }
                    if let first = marked.first, let last = marked.last { mark = Double(first + last) / 2 }
                }
                return (Double(top + bottom) / 2, letter, mark)
            }
        }

        func runningStep(_ workspace: Workspace, _ window: NSWindow) async {
            let id = "e2e-running-step"
            let command = ConversationItem(
                id: "c1", turn: "t1", kind: .command(command: "sleep 600", cwd: Paths.dir.path, output: "", exitCode: nil, durationMs: nil),
                status: .running, at: Int(Date().timeIntervalSince1970 * 1000))
            var counts: [String] = []
            var ok = true
            for open in [false, true] {
                let host = NSHostingView(
                    rootView: WorkBlock(items: [command], start: Date().addingTimeInterval(-5), end: nil, live: true, cwd: Paths.dir.path)
                        .padding(12).frame(width: 520, height: 140, alignment: .topLeading).background(Theme.card))
                host.frame = NSRect(x: 0, y: 0, width: 520, height: 140)
                let holder = NSWindow(contentRect: host.frame, styleMask: .borderless, backing: .buffered, defer: false)
                holder.contentView = host
                holder.setFrameOrigin(DevWindow.away)
                await pause(0.5)
                if open { NotificationCenter.default.post(name: WorkBlock.unfold, object: "c1") }
                await pause(0.8)
                let seen = drawn(host, "running-step-\(open ? "open" : "folded")")
                counts.append("\(open ? "open" : "folded"): red \(seen.red), spinner grey \(seen.grey)")
                ok = ok && seen.red == 0 && seen.grey > 0
                holder.isReleasedWhenClosed = false
                holder.close()
            }
            check("A running step shows its spinner, folded and open, never a red mark", ok, counts.joined(separator: "; "), how: "render")

            // In the window, as the user has it: a task working on that step.
            var conversation = Conversation(id: id, provider: .claude, cwd: Paths.dir.path)
            conversation.status = .working
            conversation.turn = "t1"
            conversation.items = [ConversationItem(id: "u1", turn: "t1", kind: .user(text: "Run the long build"), status: .done), command]
            conversation.seq = 3
            workspace.devShow(conversation, id: id)
            let before = app.navigation.place
            app.navigation.place = .task(id)
            await pause(2)
            if let content = window.contentView {
                _ = drawn(content, "running-step-window-folded")
                NotificationCenter.default.post(name: WorkBlock.unfold, object: "c1")
                await pause(1.5)
                _ = drawn(content, "running-step-window-open")
            }
            app.navigation.place = before
            workspace.devShow(nil, id: id)
            await pause(0.5)
        }

        // MARK: What the CLI said of the user's message

        /// The line under the user's message in each state, drawn in the window as the user has it (lifecycle-*.png):
        /// SwiftUI's words can't be read back here, so the words are the model's (DeliveryLine, which the line draws
        /// as they are), and the page with the line against the same page without `delivery` shows it drew. A message
        /// whose turn failed keeps its "Not answered" line alone: that page is the same with `delivery` or without.
        /// Held by Zero is the queue strip, as before; Stop's tip, its label alone (a tip is a panel over every app).
        func deliveryLines(_ workspace: Workspace, _ window: NSWindow) async {
            let now = Int(Date().timeIntervalSince1970 * 1000)
            func user(_ id: String, _ text: String, _ delivery: Delivery?) -> ConversationItem {
                ConversationItem(
                    id: id, turn: "t1", kind: .user(text: text), status: .done, at: delivery?.written ?? now, delivery: delivery)
            }
            func step(_ id: String, _ line: String, ago: Int, running: Bool = false) -> ConversationItem {
                ConversationItem(
                    id: id, turn: "t1",
                    kind: .command(command: line, cwd: Paths.dir.path, output: "", exitCode: running ? nil : 0, durationMs: nil),
                    status: running ? .running : .done, at: now - ago)
            }
            let asked = user("u0", "Run the long build", Delivery(written: now - 200_000, received: now - 199_000))
            let cases: [(name: String, status: SessionStatus, failed: Bool, items: [ConversationItem], expect: String)] = [
                (
                    "queue-command", .working, false,
                    [
                        asked, step("c1", "make install", ago: 125_000, running: true),
                        user("u1", "Stop when it's built, the tests can wait", Delivery(written: now - 40_000)),
                    ],
                    "in Claude Code’s queue, behind “make install” (running 2m "
                ),
                (
                    "queue-model", .working, false,
                    [
                        asked,
                        ConversationItem(
                            id: "r1", turn: "t1", kind: .reasoning(text: "Weighing the options"), status: .running, at: now - 30_000),
                        user("u1", "Use the second option", Delivery(written: now - 20_000)),
                    ],
                    "in Claude Code’s queue, behind the model"
                ),
                (
                    "received", .idle, false,
                    [
                        user("u1", "Status?", Delivery(written: now - 300_000, received: now - 290_000)),
                        step("c1", "zero note \"Building the app\"", ago: 280_000), step("c2", "make", ago: 270_000),
                        ConversationItem(
                            id: "p1", turn: "t1",
                            kind: .tool(name: "mcp__plugin_zero_zero__scratchpad_write", detail: #"{"pad":"e2epad"}"#),
                            status: .done, at: now - 260_000),
                        ConversationItem(
                            id: "a1", turn: "t1", kind: .agent(text: "Built; the tests pass.", finalAnswer: true), status: .done,
                            at: now - 250_000),
                    ],
                    "since then 3 tool calls, first words"
                ),
                (
                    "lost", .idle, false,
                    [
                        asked, step("c1", "make install", ago: 190_000),
                        user("u1", "Use the staging database", Delivery(written: now - 60_000, lost: now - 50_000)),
                    ],
                    "The model never got this message"
                ),
                (
                    "lost-failed", .idle, true,
                    [user("u1", "Use the staging database", Delivery(written: now - 60_000, lost: now - 50_000))],
                    "The model never got this message"
                ),
                (
                    "not-answered", .idle, true,
                    [user("u1", "Fix the title", Delivery(written: now - 30_000, received: now - 29_000))],
                    ""
                ),
            ]
            func shown(_ id: String, _ items: [ConversationItem], status: SessionStatus, failed: Bool) -> Conversation {
                var conversation = Conversation(id: id, provider: .claude, cwd: Paths.dir.path)
                conversation.status = status
                conversation.turn = status == .working ? "t1" : nil
                conversation.items = items
                if failed {
                    conversation.failure = try? JSONDecoder().decode(
                        Failure.self, from: Data(#"{"kind":"network","message":"API Error: 500"}"#.utf8))
                }
                conversation.seq = 3
                return conversation
            }
            func picture(_ view: NSView) -> Data? {
                view.layoutSubtreeIfNeeded()
                let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds)
                if let rep { view.cacheDisplay(in: view.bounds, to: rep) }
                return rep?.representation(using: .png, properties: [:])
            }
            let before = app.navigation.place
            for c in cases {
                // A task of its own each: opened, it's all there (no playback carried over from the case before).
                let id = "e2e-delivery-\(c.name)"
                let with = shown(id, c.items, status: c.status, failed: c.failed)
                let line = DeliveryLine.of(with.items)["u1"]
                let words = line?.words(provider: .claude, now: Date()) ?? ""
                var without = with
                for index in without.items.indices { without.items[index].delivery = nil }
                workspace.devShow(with, id: id)
                app.navigation.place = .task(id)
                await pause(1.5)
                let drawn = window.contentView.flatMap(picture)
                let file = out.appendingPathComponent("lifecycle-\(c.name).png")
                try? drawn?.write(to: file)
                workspace.devShow(without, id: id)
                await pause(1.5)
                let bare = window.contentView.flatMap(picture)
                if c.name == "not-answered" {
                    check(
                        "A message whose turn failed shows its Not answered line alone, not its delivery's too",
                        with.unanswered == "u1" && drawn != nil && drawn == bare,
                        "unanswered \(with.unanswered ?? "none"); same page with delivery and without: \(drawn == bare); \(file.path)",
                        how: "render")
                } else {
                    let stop =
                        c.name == "queue-command"
                        ? line == .waiting(behind: "“make install”", written: now - 40_000, running: now - 125_000, command: "c1") : true
                    check(
                        "Under the user's message, \(c.name): “\(words)”\(c.name == "queue-command" ? " with Stop it for the command" : "")",
                        words.contains(c.expect) && stop && drawn != nil && drawn != bare,
                        "model \(String(describing: line)); drawn differs from the page without delivery: \(drawn != bare); \(file.path)",
                        how: "render")
                }
                if c.name == "received" {
                    // Its writes through Zero open what they wrote; the counts with nothing to open stay words.
                    let parts = line?.parts(provider: .claude, now: Date()) ?? []
                    let opens = parts.compactMap { part in part.opens.map { "\(part.text) → \($0)" } }
                    check(
                        "The trail's note opens its step, its pad write the pad; tool calls and first words stay words",
                        parts.first { $0.text == "1 note" }?.opens == .item("c1")
                            && parts.first { $0.text == "1 pad write" }?.opens == .pad("zero://pad/e2epad")
                            && parts.filter { $0.opens != nil }.count == 2,
                        opens.joined(separator: "; "), how: "call")
                }
                if c.name == "queue-command" {
                    let tip = DeliveryLine.stopTip(with)
                    let host = NSHostingView(rootView: TipLabel(text: tip, shortcut: "⌘.").padding(8).background(Theme.card))
                    host.frame = NSRect(origin: .zero, size: host.fittingSize)
                    let holder = NSWindow(contentRect: host.frame, styleMask: .borderless, backing: .buffered, defer: false)
                    holder.isReleasedWhenClosed = false
                    holder.contentView = host
                    holder.setFrameOrigin(DevWindow.away)
                    await pause(0.4)
                    let tipFile = out.appendingPathComponent("lifecycle-stop-tip.png")
                    try? picture(host)?.write(to: tipFile)
                    holder.close()
                    check(
                        "Stop, with the user's message waiting in the CLI, says it starts the next turn",
                        tip == "Stop. Your waiting message starts the next turn" && DeliveryLine.stopTip(without) == "Stop",
                        "tip “\(tip)”; without a waiting message “\(DeliveryLine.stopTip(without))”; \(tipFile.path)", how: "render")
                }
                app.navigation.place = before
                workspace.devShow(nil, id: id)
            }

            // Nothing jumps: the message's block is as tall with no state as in each, its time's row holding them all.
            let states: [(String, DeliveryLine?)] = [
                ("none", nil),
                ("waiting", .waiting(behind: "“make install”", written: now - 40_000, running: now - 125_000, command: "c1")),
                ("received", DeliveryLine.of(cases[2].items)["u1"]), ("lost", .lost),
            ]
            var heights: [String] = []
            var tall = Set<CGFloat>()
            for (name, line) in states {
                let mark = line.map { DeliveryMark(line: $0, provider: .claude, stopCommand: { _ in }, open: { _ in }) }
                let block = MessageBlock(
                    text: "Stop when it's built", date: Date(), mine: true, quote: { _ in }, save: { _ in }, delivery: mark
                ) { Text("Stop when it's built").font(.system(size: 14.5)) }
                let host = NSHostingView(rootView: block.frame(width: 900))
                let height = host.fittingSize.height
                tall.insert(height)
                heights.append("\(name) \(height)")
            }
            check(
                "A message's block keeps its height whatever its state: nothing moves as it changes", tall.count == 1,
                heights.joined(separator: ", "), how: "render")

            // Held by Zero: the queue strip, as it was.
            let strip = QueueStrip(
                queued: [Queued(id: "q1", text: "After this, update the docs", images: nil)], held: false, steer: { _ in }, edit: { _ in },
                remove: { _ in }, release: {})
            let host = NSHostingView(rootView: strip.frame(width: 520).padding(12).background(Theme.card))
            host.frame = NSRect(origin: .zero, size: host.fittingSize)
            let holder = NSWindow(contentRect: host.frame, styleMask: .borderless, backing: .buffered, defer: false)
            holder.isReleasedWhenClosed = false
            holder.contentView = host
            holder.setFrameOrigin(DevWindow.away)
            await pause(0.4)
            let heldFile = out.appendingPathComponent("lifecycle-held.png")
            let held = picture(host)
            try? held?.write(to: heldFile)
            holder.close()
            check("Held by Zero: the queue strip draws, as before (look at the image)", held != nil, heldFile.path, how: "render")
            await pause(0.5)
        }
    }

    extension DevE2E {
        /// vmmap's dirty + swapped MB for IOSurface, CoreAnimation and Malloc Small.
        nonisolated static func regions() -> String {
            let p = Process()
            p.executableURL = URL(fileURLWithPath: "/usr/bin/vmmap")
            p.arguments = ["--summary", "\(getpid())"]
            let pipe = Pipe()
            p.standardOutput = pipe
            p.standardError = FileHandle.nullDevice
            guard (try? p.run()) != nil else { return "no vmmap | | " }
            let text = String(decoding: pipe.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
            p.waitUntilExit()
            func mb(_ s: Substring) -> Double {
                let n = Double(s.dropLast()) ?? 0
                switch s.last {
                case "G": return n * 1024;
                case "K": return n / 1024;
                case "M": return n;
                default: return 0
                }
            }
            return ["IOSurface", "CoreAnimation", "Malloc Small"].map { name in
                let line = text.split(separator: "\n").first { $0.hasPrefix(name + "  ") }
                let cols = Array(line?.dropFirst(name.count).split(separator: " ") ?? [])
                return String(format: "%.0f", cols.count > 3 ? mb(cols[2]) + mb(cols[3]) : 0)
            }.joined(separator: " | ")
        }

        /// Zero's memory as 16 long conversations are opened one by one, then switched between: its footprint stays
        /// under a bound however many pages are kept (TaskPages' budget). `--memory` runs only this, with vmmap's
        /// regions at each step and more rounds, into memory.md beside the results.
        /// Whether every message on the shown conversation's page holds a drawing (its layer's contents, what the window
        /// server shows). Not read by OCR: a view's layer rendered here (render(in:), cacheDisplay) has its view draw what
        /// it doesn't hold, AppKit's contents can't be drawn outside the window server, and a picture of the window from
        /// it needs the Screen Recording permission.
        func messagesHeld(_ window: NSWindow) -> (ok: Bool, said: String) {
            guard
                let scroll = views(NSScrollView.self, in: window.contentView).filter({
                    !$0.isHiddenOrHasHiddenAncestor && !($0 is ComposeScroll)
                        && ($0.documentView?.frame.height ?? 0) > $0.contentView.bounds.height * 3
                }).max(by: { $0.frame.height < $1.frame.height })
            else { return (false, "no conversation") }
            let page = scroll.convert(scroll.contentView.bounds, from: scroll.contentView)
            let shown = views(RichTextView.self, in: scroll).filter {
                !$0.isHiddenOrHasHiddenAncestor && $0.convert($0.bounds, to: scroll).intersects(page) && $0.bounds.height > 8
            }
            let blank = shown.filter { $0.layer?.contents == nil }
            let said =
                "\(shown.count - blank.count) of \(shown.count) messages drawn"
                + (blank.isEmpty
                    ? "" : " ✗ " + blank.prefix(3).map { "\"\($0.string.prefix(14))\" \($0.devDrawn)" }.joined(separator: "; "))
            return (!shown.isEmpty && blank.isEmpty, said)
        }

        /// Messages that let their drawing go far off the page (RichTextView.near) are drawn again whenever they show:
        /// switches between long conversations, pages built hidden, a page kept behind getting new messages, resizes
        /// (height alone too), scrolls, rows above taken away (what was far moves onto the page with no scroll).
        func messagesDrawn(_ workspace: Workspace, _ window: NSWindow) async {
            let name = "Messages on the page hold their drawing after switches, new messages, resizes, scrolls and rows going"
            var ids: [String] = []
            for i in 0..<5 {
                guard let id = await adoptTask(label: "Zero Dev e2e drawn \(i)", answers: 60),
                    await until(10, { workspace.conversation(id) != nil })
                else { return check(name, false, "task \(i) not taken in", how: "event") }
                await workspace.pause([id])
                ids.append(id)
            }
            func conversation() -> NSScrollView? {
                views(NSScrollView.self, in: window.contentView).filter {
                    !$0.isHiddenOrHasHiddenAncestor && !($0 is ComposeScroll)
                        && ($0.documentView?.frame.height ?? 0) > $0.contentView.bounds.height * 3
                }.max(by: { $0.frame.height < $1.frame.height })
            }
            var said: [String] = [], ok = true
            func step(_ what: String) async {
                await pause(1.2)
                let r = messagesHeld(window)
                ok = ok && r.ok
                said.append("\(what): \(r.said)")
            }
            func scroll(to fraction: CGFloat) async {
                guard let scroll = conversation() else { return }
                let clip = scroll.contentView
                let room = (scroll.documentView?.frame.height ?? 0) - clip.bounds.height + scroll.contentInsets.bottom
                clip.scroll(to: NSPoint(x: 0, y: max(-scroll.contentInsets.top, room * fraction)))
                scroll.reflectScrolledClipView(clip)
                await pause(0.6)
            }
            let frame = window.frame
            func size(_ w: CGFloat, _ h: CGFloat) {
                window.setFrame(NSRect(origin: frame.origin, size: NSSize(width: w, height: h)), display: true)
            }
            for (n, id) in ids.prefix(3).enumerated() {
                app.navigation.place = .task(id)
                await step("opened \(n)")
            }
            // Still let go far off the page (two screens and more): the memory the let-go is for.
            if let scroll = conversation() {
                let page = scroll.convert(scroll.contentView.bounds, from: scroll.contentView)
                let far = views(RichTextView.self, in: scroll).filter {
                    !$0.convert($0.bounds, to: scroll).intersects(page.insetBy(dx: 0, dy: -3 * page.height))
                }
                let held = far.filter { $0.layer?.contents != nil }.count
                ok = ok && !far.isEmpty && held == 0
                said.append(
                    "far off the page: \(far.count - held) of \(far.count) let go\(far.isEmpty || held > 0 ? " ✗ \(far.first.map(\.devDrawn) ?? "")" : "")"
                )
            }
            // The reader sees a message that holds no drawing: one on the page made blank, then drawn again.
            if let scroll = conversation(),
                let text = views(RichTextView.self, in: scroll).first(where: {
                    !$0.isHiddenOrHasHiddenAncestor && $0.convert($0.bounds, to: scroll).intersects(scroll.bounds) && $0.bounds.height > 40
                })
            {
                text.layer?.contents = nil
                let blind = messagesHeld(window)
                text.needsDisplay = true
                ok = ok && !blind.ok
                said.append("one made blank: \(blind.ok ? "not seen ✗" : "seen")")
            }
            // Built hidden as the pointer rests on its row (TaskPeek), then opened, as from the sidebar.
            for (n, id) in ids.suffix(2).enumerated() {
                TaskPeek.shared.next = id
                await pause(1.5)
                app.navigation.place = .task(id)
                TaskPeek.shared.next = nil
                await step("built hidden, opened \(n + 3)")
            }
            // New messages on pages kept behind: each arrives while another is shown.
            for (n, id) in ids.prefix(2).enumerated() {
                guard var c = workspace.live(id)?.conversation else { continue }
                let at = Int(Date().timeIntervalSince1970 * 1000)
                let paragraph = String(repeating: "A new answer, come while the page was kept behind the one shown. ", count: 10)
                c.items += [
                    ConversationItem(id: "late-u\(n)", turn: "late", kind: .user(text: "One more question"), status: .done, at: at),
                    ConversationItem(
                        id: "late-a\(n)", turn: "late", kind: .agent(text: paragraph + "\n\n" + paragraph, finalAnswer: true),
                        status: .done,
                        at: at),
                ]
                c.seq += 1
                workspace.devShow(c, id: id)
            }
            await pause(1)
            app.navigation.place = .task(ids[0])
            await step("back to 0, new messages behind")
            app.navigation.place = .task(ids[1])
            await step("to 1, new messages behind")
            size(frame.width, frame.height * 0.45)
            await step("shorter")
            await scroll(to: 0.5)
            await step("middle")
            size(frame.width, frame.height * 1.6)
            await step("taller")
            app.navigation.place = .task(ids[2])
            await step("to 2")
            app.navigation.place = .task(ids[1])
            await step("back to 1's middle")
            // The last answer grows while it's far: what changed is drawn, into a drawing let go.
            await scroll(to: 0)
            if var c = workspace.live(ids[1])?.conversation, let last = c.items.indices.last,
                case .agent(let text, let final) = c.items[last].kind
            {
                c.items[last].kind = .agent(text: text + " And a last sentence, come while it was far off the page.", finalAnswer: final)
                c.seq += 1
                workspace.devShow(c, id: ids[1])
            }
            await pause(0.8)
            await scroll(to: 1)
            await step("grown while far")
            size(frame.width - 260, frame.height)
            await step("narrower")
            await scroll(to: 0)
            await scroll(to: 1)
            await step("top and back")
            window.setFrame(frame, display: true)
            await step("as it was")
            // Rows above taken away while it's scrolled part way: what was far below moves onto the page, no scroll.
            app.navigation.place = .task(ids[2])
            await pause(1)
            await scroll(to: 0.3)
            if var c = workspace.live(ids[2])?.conversation, c.items.count > 30 {
                c.items.removeSubrange(4..<24)
                c.seq += 1
                workspace.devShow(c, id: ids[2])
            }
            await step("rows above taken away")
            app.navigation.place = .task(task)
            for id in ids { await workspace.archive(id) }
            check(name, ok, said.joined(separator: "; "), how: "render")
        }

        func memory(_ workspace: Workspace, _ window: NSWindow) async {
            let full = CommandLine.arguments.contains("--memory")
            var md =
                "| Step | Footprint MB | IOSurface | CoreAnimation | Malloc Small | Kept pages | Switch ms |\n|---|---|---|---|---|---|---|\n"
            func mb() -> Double { Double(MemoryWatch.footprint()) / 1_048_576 }
            /// The kept task pages' hosts (PageHost's, named for their tasks), by task, each by identity.
            func hosts() -> [String: ObjectIdentifier] {
                var found: [String: ObjectIdentifier] = [:]
                for view in views(NSView.self, in: window.contentView) {
                    guard let name = view.identifier?.rawValue, name.hasPrefix("page ") else { continue }
                    found[String(name.dropFirst(5))] = ObjectIdentifier(view)
                }
                return found
            }
            func pages() -> Int { hosts().keys.filter { $0 != task }.count }
            func read(_ step: String, _ ms: String = "") async {
                guard full else { return }
                await pause(2)
                let regions = await Task.detached { DevE2E.regions() }.value
                md += "| \(step) | \(String(format: "%.0f", mb())) | \(regions) | \(pages()) | \(ms) |\n"
                try? md.write(to: out.appendingPathComponent("memory.md"), atomically: true, encoding: .utf8)
            }
            /// A switch to a task: from the place set to its page laid out, drawn and committed, in ms.
            func open(_ id: String) -> Double {
                let t = CACurrentMediaTime()
                app.navigation.place = .task(id)
                window.contentView?.layoutSubtreeIfNeeded()
                window.displayIfNeeded()
                CATransaction.flush()
                return (CACurrentMediaTime() - t) * 1000
            }
            // TaskPages keeps pages while Zero is under 300 MB, and four whatever it is: so at most ~200 MB past the larger of
            // 300 and where Zero started (after the other checks, anywhere from 70 to 450). Before, 16 added ~520 MB.
            let name = "16 long conversations opened take Zero at most 200 MB past 300 MB or its start, the last four kept"
            // Runs stopped part way leave their tasks behind, and every task Zero holds adds to its footprint.
            for c in workspace.conversations
            where c.id != task && ["Memory ", "Zero Dev e2e"].contains(where: Workspace.label(of: c).hasPrefix) {
                await workspace.archive(c.id)
            }
            let start = mb()
            await read("start")
            var ids: [String] = []
            for i in 0..<16 {
                guard let id = await adoptTask(label: "Memory \(i)", answers: 80), await until(10, { workspace.conversation(id) != nil })
                else { return check(name, false, "task \(i) not taken in", how: "event") }
                await workspace.pause([id])
                ids.append(id)
            }
            await read("16 tasks made, none opened")
            var peak = 0.0
            for (n, id) in ids.enumerated() {
                let ms = open(id)
                await pause(full ? 1.5 : 0.6)
                peak = max(peak, mb())
                if [1, 4, 8, 16].contains(n + 1) { await read("\(n + 1) opened", String(format: "%.0f", ms)) }
            }
            // As before the budget: round and round all 16, each switch to the page least recently shown.
            for round in 1..<(full ? 5 : 1) {
                var round_: [Double] = []
                for id in ids {
                    round_.append(open(id))
                    await pause(0.4)
                }
                round_.sort()
                await read("all 16, round \(round)", String(format: "median %.0f, min %.0f", round_[round_.count / 2], round_[0]))
            }
            // Back and forth between the last four, as the user goes between the tasks at hand: each opened once, then
            // the same four pages kept (none built again) however far over the budget Zero is.
            for id in ids.suffix(4) {
                _ = open(id)
                await pause(0.4)
            }
            let hand = hosts()
            var times: [Double] = []
            for round in 1...(full ? 2 : 1) {
                var round_: [Double] = []
                for id in ids.suffix(4) + ids.suffix(4) {
                    round_.append(open(id))
                    await pause(0.4)
                    peak = max(peak, mb())
                }
                times += round_
                round_.sort()
                await read("last 4, round \(round)", String(format: "median %.0f, min %.0f", round_[round_.count / 2], round_[0]))
            }
            times.sort()
            // Each of the last four still on the very host it had once opened: none let go and built again.
            let last = hosts()
            let held = ids.suffix(4).allSatisfy { hand[$0] != nil && hand[$0] == last[$0] }
            let (now, kept) = (mb(), pages())
            // A page let go over the budget, built again: its messages from the pool, a view with the same words back
            // as it was, its drawing let go on the page it left.
            let before = hosts()
            _ = open(ids[ids.count - 6])
            await pause(1.2)
            let rebuilt = !Set(hosts().values).subtracting(before.values).isEmpty
            let words = messagesHeld(window)
            check(
                "A page built again holds its messages' drawing", words.ok,
                "\(rebuilt ? "built again" : "still kept"): \(words.said)", how: "render")
            app.navigation.place = .task(task)
            for id in ids { await workspace.archive(id) }
            check(
                name, start > 0 && peak < max(start, 300) + 200 && held,
                String(
                    format:
                        "%.0f MB at the start, peak %.0f, now %.0f, %d pages kept, the last four's %@; a switch between them: median %.0f ms, min %.0f",
                    start, peak, now, kept, held ? "kept throughout" : "not all kept",
                    times[times.count / 2], times[0]),
                how: "event")
        }
    }
#endif

import AppKit
import ShellRules
import WebKit

/// The page and the app between them: `zero` messages in (main frame, the home origin only), `zero-shell` events out,
/// and what a browser would do that a web view leaves to its app (links out, files in, downloads, dialogs).
@MainActor final class Shell: NSObject, WKScriptMessageHandler, WKNavigationDelegate, WKUIDelegate, WKDownloadDelegate,
    NSMenuItemValidation
{
    static let shared = Shell()
    /// The height of the window's top band (the compact toolbar's) where the page's empty places move the window, until
    /// `chrome()` measures it.
    static let band = 38
    private(set) var home = Home.console
    /// The port zerod answered on at launch, when the home is its page (not the console, nor a `start` override).
    private var localPort: Int?
    private var view: WebView?
    /// The page's window, once the page is in one.
    var window: NSWindow? { view?.window }
    private var queued: [[String: Any]] = []
    /// The tasks that need the user, as the page last said (`needs`): the Dock menu's.
    private(set) var needs: [(id: String, title: String)] = []
    private var counts = (tasks: 0, workspaces: 0)
    private var ready = false
    private var hasParent = false
    private var saving: [ObjectIdentifier: URL] = [:]
    private var watch: NSKeyValueObservation?
    private var visited: NSKeyValueObservation?
    /// A zero:// link that launched the app, opened once the page is there.
    private var pending: URL?
    /// Since when this Mac's page hasn't answered: nil once it has, or with the console as the home.
    private var unansweredSince: Date?

    /// The page in its view, loading: this Mac's own when zerod serves here, else the console (`Home`).
    func start() async -> NSView {
        (home, localPort) = await Self.pickHome()
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .default()
        // The page's sign it runs in the Mac app (the iPhone's is ZeroApp/1: the page's iPhone look keys on that).
        configuration.applicationNameForUserAgent = "ZeroMac/1"
        // Hidden (the window closed) the page keeps running: its notifications and the Dock's count go on.
        configuration.preferences.inactiveSchedulingPolicy = .none
        let content = configuration.userContentController
        content.add(self, name: "zero")
        content.addUserScript(
            WKUserScript(source: Notes.script(await Notes.permission()) + Self.drag, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        content.addUserScript(WKUserScript(source: Self.style, injectionTime: .atDocumentEnd, forMainFrameOnly: true))
        let view = WebView(frame: .zero, configuration: configuration)
        view.navigationDelegate = self
        view.uiDelegate = self
        view.allowsBackForwardNavigationGestures = false
        view.allowsMagnification = false
        view.pageZoom = TextSize.kept(UserDefaults.standard.double(forKey: "textSize"))
        // Web Inspector, and its Inspect Element, only when asked: `defaults write dev.withzero.mac inspect -bool true`.
        view.isInspectable = UserDefaults.standard.bool(forKey: "inspect")
        // Clear where the page draws nothing, so the window's material shows through there (WebKit's key: no API).
        view.setValue(false, forKey: "drawsBackground")
        self.view = view
        // The page counts what needs the user in its title: the Dock shows it.
        watch = view.observe(\.title) { view, _ in
            Task { @MainActor in
                NSApp.dockTile.badgeLabel = badge(title: view.title)
                view.window?.title = view.title ?? "Zero"
            }
        }
        // Each page the user goes to (the page's own navigation changes the address too), kept for the next launch.
        visited = view.observe(\.url) { view, _ in
            Task { @MainActor in
                // Without its fragment: a pair link's (its code) is never kept.
                if let url = view.url, Home.sameOrigin(url, Shell.shared.home), var parts = URLComponents(url: url, resolvingAgainstBaseURL: false) {
                    parts.fragment = nil
                    UserDefaults.standard.set(parts.string, forKey: "last")
                }
            }
        }
        NotificationCenter.default.addObserver(forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in
            Task { @MainActor in Shell.shared.permission(await Notes.permission()) }
        }
        // Where the user was when the app last ran, when that page is this home's.
        view.load(URLRequest(url: Home.reopen(UserDefaults.standard.string(forKey: "last"), home: home)))
        if let pending { open(pending) }
        pending = nil
        return view
    }

    /// `defaults write dev.withzero.mac start <url>` (the mock, a dev page) first; then this Mac's page when its zerod
    /// answers within 5 s of launch, on the port it noted (~/.zero/web-port, never removed: a stale one is only
    /// waited for) or the default; else this Mac's page if the app was last on it (at login zerod starts after the app),
    /// else the console (`Home.unanswered`).
    private static func pickHome() async -> (URL, Int?) {
        if let start = UserDefaults.standard.string(forKey: "start").flatMap(URL.init(string:)), start.host != nil { return (start, nil) }
        let noted = try? String(
            contentsOf: FileManager.default.homeDirectoryForCurrentUser.appending(path: ".zero/web-port"), encoding: .utf8)
        let port = Home.port(noted)
        var probe = URLRequest(url: Home.probe(port: port))
        probe.timeoutInterval = 1
        let until = Date.now.addingTimeInterval(5)
        repeat {
            if let (_, response) = try? await URLSession.shared.data(for: probe), (response as? HTTPURLResponse)?.statusCode == 200 {
                return (Home.local(port: port), port)
            }
            try? await Task.sleep(for: .milliseconds(500))
        } while Date.now < until
        return Home.unanswered(saved: UserDefaults.standard.string(forKey: "last"))
    }

    // MARK: The bridge

    /// An event for the page, held until it said "ready".
    func tell(_ detail: [String: Any]) {
        guard ready, let view else { return queued.append(detail) }
        guard let json = try? JSONSerialization.data(withJSONObject: detail), let text = String(data: json, encoding: .utf8)
        else { return }
        view.evaluateJavaScript("window.dispatchEvent(new CustomEvent('zero-shell',{detail:\(text)}))")
    }

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        let origin = message.frameInfo.securityOrigin
        guard message.frameInfo.isMainFrame,
            Home.sameOrigin(scheme: origin.protocol, host: origin.host, port: origin.port, home),
            let body = message.body as? [String: Any]
        else { return }
        switch body["type"] as? String {
        case "ready":
            ready = true
            let waiting = queued
            queued = []
            waiting.forEach(tell)
            chrome()
        case "parent": hasParent = body["has"] as? Bool == true
        // How many tasks the sidebar lists and workspaces the rail has: the Tasks and Workspaces items past them grey.
        case "counts": counts = (body["tasks"] as? Int ?? 0, body["workspaces"] as? Int ?? 0)
        case "needs":
            needs = (body["tasks"] as? [[String: Any]] ?? []).prefix(10).compactMap { task in
                guard let id = task["id"] as? String, !id.isEmpty else { return nil }
                return (id, task["title"] as? String ?? "Task")
            }
        case "drag":
            // The page's answer comes after the mouse-down was handled: the window follows from it while the button is
            // still held.
            if let event = Mouse.pressed, NSEvent.pressedMouseButtons & 1 != 0 { view?.window?.performDrag(with: event) }
        case "zoom": Self.doubleClick(view?.window)
        case "notify":
            Notes.show(
                id: body["id"] as? String ?? "", title: body["title"] as? String ?? "Zero", body: body["body"] as? String ?? "",
                data: body["data"] as? [String: Any])
        case "unnotify": Notes.remove(id: body["id"] as? String ?? "")
        case "notifyPermission": Task { permission(await Notes.ask()) }
        // The page on this Mac isn't paired yet: zerod gives the app (by its signature) a one-use code, which the page
        // pairs with as it would with a typed one. Only to zerod's own page (never the console, nor a `start` override).
        case "needPair" where Home.pairs(home, localPort: localPort):
            Task {
                if let code = await Self.browserCode() { tell(["type": "pair", "code": code]) }
            }
        default: break
        }
    }

    /// The title bar's double-click, as the user set it in System Settings (Desktop & Dock).
    private static func doubleClick(_ window: NSWindow?) {
        switch UserDefaults.standard.string(forKey: "AppleActionOnDoubleClick") {
        case "Minimize": window?.performMiniaturize(nil)
        case "None": break
        default: window?.performZoom(nil)
        }
    }

    private func permission(_ state: String) {
        view?.evaluateJavaScript("window.__zeroNotes?.permission(\(Self.quoted(state)))")
    }

    /// A notification clicked: its page's own handler when the page that made it is still there, else the task opened
    /// by its id (the tag: a task's id, or `ask-` and an ask's).
    func clicked(_ id: String) {
        guard let view else { return tell(["type": "open", "session": id]) }
        view.evaluateJavaScript("window.__zeroNotes?.click(\(Self.quoted(id))) === true") { done, _ in
            if done as? Bool != true { Shell.shared.tell(["type": "open", "session": id]) }
        }
    }

    /// A fresh code from zerod's `browserCode` (its socket, ~/.zero/zerod.sock), or nil.
    private static func browserCode() async -> String? {
        let path = FileManager.default.homeDirectoryForCurrentUser.appending(path: ".zero/zerod.sock").path
        return await Task.detached {
            guard let answer = ZerodSocket.ask(path, ["id": 1, "op": "browserCode"]), answer["ok"] as? Bool == true
            else { return nil }
            return (answer["result"] as? [String: Any])?["code"] as? String
        }.value
    }

    private static func quoted(_ text: String) -> String {
        (try? JSONSerialization.data(withJSONObject: text, options: .fragmentsAllowed)).flatMap { String(data: $0, encoding: .utf8) } ?? "\"\""
    }

    // MARK: Menus

    @objc func menu(_ item: NSMenuItem) {
        guard let name = item.representedObject as? String else { return }
        tell(["type": "menu", "item": name])
    }

    @objc func indexed(_ item: NSMenuItem) {
        guard let name = item.representedObject as? String else { return }
        go(name, item.tag)
    }

    /// The page's `index`th task or workspace (-1: the last), when it has one there.
    func go(_ name: String, _ index: Int) {
        guard ready, Self.has(index, of: name == "task" ? counts.tasks : counts.workspaces) else { return }
        tell(["type": "menu", "item": name, "index": index])
    }

    private static func has(_ index: Int, of count: Int) -> Bool { index == -1 ? count > 0 : index < count }

    @objc func reload(_ item: NSMenuItem) { view?.reload() }

    // The text size, kept for the next launch.
    @objc func bigger(_ item: NSMenuItem) { textSize(TextSize.next(Double(view?.pageZoom ?? 1), by: 1)) }
    @objc func smaller(_ item: NSMenuItem) { textSize(TextSize.next(Double(view?.pageZoom ?? 1), by: -1)) }
    @objc func actualSize(_ item: NSMenuItem) { textSize(1) }

    private func textSize(_ size: Double?) {
        guard let size, let view else { return }
        view.pageZoom = size
        UserDefaults.standard.set(size, forKey: "textSize")
        chrome()
    }

    /// The window's own chrome as the page measures it, so it lines its title bar up with it instead of guessing:
    /// `band`, the toolbar band's height (0 in full screen), and `lights`, the traffic lights' frame from close to
    /// zoom, in CSS pixels from the page's top-left (points over the text size). On ready, on a text size, in and out
    /// of full screen.
    func chrome() {
        guard ready, let view, let window = view.window else { return }
        let zoom = max(Double(view.pageZoom), 0.1)
        let css = { (points: CGFloat) in (Double(points) / zoom * 2).rounded() / 2 }
        var detail: [String: Any] = ["type": "chrome", "band": css(max(window.frame.height - window.contentLayoutRect.maxY, 0))]
        if let close = window.standardWindowButton(.closeButton), let zoomButton = window.standardWindowButton(.zoomButton),
            !close.isHidden, close.superview != nil
        {
            let lights = view.convert(close.convert(close.bounds, to: nil).union(zoomButton.convert(zoomButton.bounds, to: nil)), from: nil)
            detail["lights"] = ["x": css(lights.minX), "y": css(lights.minY), "width": css(lights.width), "height": css(lights.height)]
        }
        tell(detail)
        // The drag script's band, measured too.
        view.evaluateJavaScript("window.__zeroBand = \(detail["band"] ?? Self.band)")
    }

    /// The mouse's side buttons: Back and Forward, as the View menu's (Back only where the page has somewhere to go).
    func step(_ name: String) {
        guard ready, name != "back" || hasParent else { return }
        tell(["type": "menu", "item": name])
    }

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        let size = Double(view?.pageZoom ?? 1)
        switch item.action {
        case #selector(bigger(_:)): return TextSize.next(size, by: 1) != nil
        case #selector(smaller(_:)): return TextSize.next(size, by: -1) != nil
        case #selector(actualSize(_:)): return size != 1
        default: break
        }
        if item.action == #selector(indexed(_:)) {
            return ready && Self.has(item.tag, of: item.representedObject as? String == "task" ? counts.tasks : counts.workspaces)
        }
        guard item.action == #selector(menu(_:)) else { return true }
        return ready && (item.representedObject as? String != "back" || hasParent)
    }

    // MARK: Links

    /// A link from another app (zero://…), or one the page opened.
    func open(_ url: URL) {
        guard view != nil else { return pending = url }
        switch place(of: url, home: home) {
        case .inside: view?.load(URLRequest(url: url))
        case .page(let path):
            if ready { tell(["type": "go", "to": path]) } else if let url = URL(string: path, relativeTo: home) { view?.load(URLRequest(url: url)) }
        case .load(let url): view?.load(URLRequest(url: url))
        case .outside: NSWorkspace.shared.open(url)
        case .drop: break
        }
    }

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
        if action.shouldPerformDownload { return .download }
        guard let url = action.request.url, action.targetFrame?.isMainFrame != false else { return .allow }
        // The waiting screen's button, and only while it shows: the console as the home, on the user's click.
        if url == Home.toConsole {
            if unansweredSince != nil { useConsole(webView) }
            return .cancel
        }
        if place(of: url, home: home) == .inside { return .allow }
        open(url)
        return .cancel
    }

    func webView(_ webView: WKWebView, decidePolicyFor response: WKNavigationResponse) async -> WKNavigationResponsePolicy {
        response.canShowMIMEType ? .allow : .download
    }

    // target=_blank and window.open: the page's own in place, the rest outside.
    func webView(
        _ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration, for action: WKNavigationAction,
        windowFeatures: WKWindowFeatures
    ) -> WKWebView? {
        if let url = action.request.url { open(url) }
        return nil
    }

    // MARK: Loading

    // This Mac's page answered: no longer waited for.
    func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
        if let url = webView.url, Home.sameOrigin(url, home) { unansweredSince = nil }
    }

    /// The console as the home, from the waiting screen's button: its page from now on, kept as the next launch's.
    private func useConsole(_ webView: WKWebView) {
        (home, localPort, unansweredSince) = (Home.console, nil, nil)
        webView.load(URLRequest(url: Home.console))
    }

    // A page loaded again says "ready" again.
    func webView(_ webView: WKWebView, didStartProvisionalNavigation navigation: WKNavigation!) {
        ready = false
        hasParent = false
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        failed(webView, error)
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) { failed(webView, error) }

    /// Not loaded (zerod not up yet, no network): said in the window, and tried again, never another page by itself.
    /// This Mac's page unanswered for 30 s, the window offers the console too (`Home.offersConsole`).
    private func failed(_ webView: WKWebView, _ error: Error) {
        let error = error as NSError
        // Cancelled by a newer load, or turned into a download: not a failure.
        if error.code == NSURLErrorCancelled || (error.domain == "WebKitErrorDomain" && error.code == 102) { return }
        let url = error.userInfo[NSURLErrorFailingURLErrorKey] as? URL ?? home
        let local = url.host == "zero.localhost"
        if local { unansweredSince = unansweredSince ?? .now }
        let offer = Home.offersConsole(local: local, waited: Date.now.timeIntervalSince(unansweredSince ?? .now))
        webView.loadHTMLString(
            Self.waiting(
                local ? "Zero isn't answering on this Mac yet." : "The console can't be reached.", error.localizedDescription, console: offer),
            baseURL: nil)
        // Tried again while it is still the home: not once the console was taken instead.
        Task { @MainActor in
            try? await Task.sleep(for: .seconds(3))
            if Home.sameOrigin(url, home) { webView.load(URLRequest(url: url)) }
        }
    }

    // The page's process ended (memory, a crash): loaded again rather than left blank.
    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { webView.reload() }

    // MARK: Files, dialogs, downloads

    func webView(_ webView: WKWebView, runOpenPanelWith parameters: WKOpenPanelParameters, initiatedByFrame frame: WKFrameInfo) async -> [URL]? {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = parameters.allowsMultipleSelection
        panel.canChooseDirectories = parameters.allowsDirectories
        panel.canChooseFiles = true
        guard let window = webView.window else { return panel.runModal() == .OK ? panel.urls : nil }
        return await panel.beginSheetModal(for: window) == .OK ? panel.urls : nil
    }

    func webView(_ webView: WKWebView, runJavaScriptAlertPanelWithMessage message: String, initiatedByFrame frame: WKFrameInfo) async {
        _ = await sheet(Self.alert(message, ["OK"]), webView)
    }

    func webView(_ webView: WKWebView, runJavaScriptConfirmPanelWithMessage message: String, initiatedByFrame frame: WKFrameInfo) async -> Bool {
        await sheet(Self.alert(message, ["OK", "Cancel"]), webView) == .alertFirstButtonReturn
    }

    func webView(
        _ webView: WKWebView, runJavaScriptTextInputPanelWithPrompt prompt: String, defaultText: String?, initiatedByFrame frame: WKFrameInfo
    ) async -> String? {
        let alert = Self.alert(prompt, ["OK", "Cancel"])
        let field = NSTextField(string: defaultText ?? "")
        field.frame = NSRect(x: 0, y: 0, width: 260, height: 22)
        alert.accessoryView = field
        alert.window.initialFirstResponder = field
        return await sheet(alert, webView) == .alertFirstButtonReturn ? field.stringValue : nil
    }

    private static func alert(_ message: String, _ buttons: [String]) -> NSAlert {
        let alert = NSAlert()
        alert.messageText = message
        buttons.forEach { alert.addButton(withTitle: $0) }
        return alert
    }

    private func sheet(_ alert: NSAlert, _ view: WKWebView) async -> NSApplication.ModalResponse {
        guard let window = view.window else { return alert.runModal() }
        return await alert.beginSheetModal(for: window)
    }

    func webView(_ webView: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload) { download.delegate = self }
    func webView(_ webView: WKWebView, navigationResponse: WKNavigationResponse, didBecome download: WKDownload) { download.delegate = self }

    // Into Downloads, as a browser saves them, under a name not taken ("report 2.pdf").
    func download(_ download: WKDownload, decideDestinationUsing response: URLResponse, suggestedFilename: String) async -> URL? {
        let folder = FileManager.default.urls(for: .downloadsDirectory, in: .userDomainMask)[0]
        let name = (suggestedFilename as NSString).lastPathComponent
        let stem = (name as NSString).deletingPathExtension, ext = (name as NSString).pathExtension
        var url = folder.appending(path: name)
        var n = 2
        while FileManager.default.fileExists(atPath: url.path) {
            url = folder.appending(path: ext.isEmpty ? "\(stem) \(n)" : "\(stem) \(n).\(ext)")
            n += 1
        }
        saving[ObjectIdentifier(download)] = url
        return url
    }

    // The Dock's Downloads stack bounces, as it does for a browser's.
    func downloadDidFinish(_ download: WKDownload) {
        guard let url = saving.removeValue(forKey: ObjectIdentifier(download)) else { return }
        DistributedNotificationCenter.default().post(name: .init("com.apple.DownloadFileFinished"), object: url.path)
    }

    func download(_ download: WKDownload, didFailWithError error: Error, resumeData: Data?) {
        saving.removeValue(forKey: ObjectIdentifier(download))
    }

    // MARK: Scripts

    /// A mouse-down in the top band on a place of the page's that does nothing (no control, the plain arrow) moves the
    /// window, a double-click there zooms it, as a native toolbar does. After the page's own handlers: one that took
    /// the press keeps it.
    private static let drag = """
        addEventListener("mousedown", (e) => {
          if (e.button !== 0 || e.defaultPrevented || e.clientY > (window.__zeroBand ?? \(band)) || !(e.target instanceof Element)) return;
          if (e.target.closest("a,button,input,textarea,select,label,summary,[contenteditable]:not([contenteditable=false]),[role=button],[role=tab],[role=menuitem],[role=separator],[role=slider],[draggable=true]")) return;
          if (!["auto", "default"].includes(getComputedStyle(e.target).cursor)) return;
          window.webkit.messageHandlers.zero.postMessage({ type: e.detail === 2 ? "zoom" : "drag" });
        });
        """

    /// No rubber band past the page's edges: an app's window doesn't stretch.
    private static let style = """
        document.head.append(Object.assign(document.createElement("style"), { textContent: "html,body{overscroll-behavior:none}" }));
        """

    private static func waiting(_ title: String, _ detail: String, console: Bool = false) -> String {
        let escape = { (s: String) in s.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "<", with: "&lt;") }
        let button = console ? "<p><button onclick=\"location.href='\(Home.toConsole.absoluteString)'\">Open the console</button></p>" : ""
        return """
            <!doctype html><meta name="color-scheme" content="light dark"><style>
            body{font:13px -apple-system;margin:0;height:100vh;display:grid;place-content:center;text-align:center;
            -webkit-user-select:none;cursor:default}p{margin:4px 0}.d{opacity:.55}button{margin-top:12px;font:inherit}</style>
            <p>\(escape(title))</p><p class="d">Trying again. \(escape(detail))</p>\(button)
            """
    }
}

/// The context menu without a browser's items (Reload, Back, open or download in a new window): the page's own
/// menus come first; what's left is text's (copy, look up, spelling) and Inspect Element.
final class WebView: WKWebView {
    private static let browser: Set<String> = [
        "WKMenuItemIdentifierReload", "WKMenuItemIdentifierGoBack", "WKMenuItemIdentifierGoForward",
        "WKMenuItemIdentifierOpenLinkInNewWindow", "WKMenuItemIdentifierDownloadLinkedFile",
        "WKMenuItemIdentifierOpenImageInNewWindow", "WKMenuItemIdentifierDownloadImage",
        "WKMenuItemIdentifierOpenFrameInNewWindow", "WKMenuItemIdentifierOpenMediaInNewWindow",
        "WKMenuItemIdentifierDownloadMedia", "WKMenuItemIdentifierToggleFullScreen",
        "WKMenuItemIdentifierToggleEnhancedFullScreen",
    ]

    override func willOpenMenu(_ menu: NSMenu, with event: NSEvent) {
        menu.items.removeAll { $0.identifier.map { Self.browser.contains($0.rawValue) } ?? false }
        // No separator first, last or twice.
        var previous: NSMenuItem?
        for item in menu.items {
            if item.isSeparatorItem, previous?.isSeparatorItem ?? true { menu.removeItem(item) } else { previous = item }
        }
        if let last = menu.items.last, last.isSeparatorItem { menu.removeItem(last) }
        super.willOpenMenu(menu, with: event)
    }
}

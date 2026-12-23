import SwiftUI
import UserNotifications
import WebKit

/// The app's screen: the console (the page every browser gets), in a web view. What the web can't do stays native
/// underneath: push and its notifications, the share sheet, Siri and the Watch, through the phone's own pairing.
struct WebShell: View {
    var body: some View {
        // Under the bars, as the page draws its own insets; never under the keyboard: the view ends where it starts,
        // so the page's bottom (its composer) sits on the keyboard, as a native app's does.
        ShellView().ignoresSafeArea(.container)
            // Notifications asked for once (iOS remembers the answer), then the push token, every launch.
            .task {
                let center = UNUserNotificationCenter.current()
                if (try? await center.requestAuthorization(options: [.alert, .sound, .badge])) == true {
                    UIApplication.shared.registerForRemoteNotifications()
                }
            }
    }
}

/// Between the page and the app: `zero` messages in (main frame, the console's origin only), `zero-shell` events out.
@MainActor final class Shell: NSObject, WKScriptMessageHandler, WKNavigationDelegate, WKUIDelegate, WKURLSchemeHandler {
    static let shared = Shell()
    static let home = URL(string: "https://console.withzero.dev")!
    weak var view: WKWebView?
    /// Told before the page listened (a notification tapped at launch): sent on its "ready".
    private var queued: [[String: Any]] = []
    private var ready = false
    /// The page has a level above where it is (a task's list): the edge swipe goes up to it. Said on every route change.
    private(set) var hasParent = false
    /// The back swipe waiting for the page to show the task again after a cancel.
    var shown: (() -> Void)?
    /// The share sheet's hand-overs told to this page (since it last loaded), so each is told once.
    private var toldShares: Set<String> = []

    /// Apple's push token, as the app delegate last had it: the page registers it, with the note key, with every Mac.
    private var pushToken: String?

    func push(_ token: String) {
        pushToken = token
        tellPush()
    }

    private func tellPush() {
        guard let pushToken else { return }
        let note = NoteKey.made().publicKey.rawRepresentation.base64EncodedString()
        tell(["type": "push", "token": pushToken, "note": note])
    }

    func tell(_ detail: [String: Any]) {
        guard ready, let view else { return queued.append(detail) }
        guard let json = try? JSONSerialization.data(withJSONObject: detail), let text = String(data: json, encoding: .utf8) else { return }
        view.evaluateJavaScript("window.dispatchEvent(new CustomEvent('zero-shell',{detail:\(text)}))")
    }

    /// The edge swipe on a page with no level above: the page opens its drawer, the app's root (open already, it does
    /// nothing). Not kept for a page still loading, which would open it on its own later.
    func drawer() { if ready { tell(["type": "drawer"]) } }

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        guard message.frameInfo.isMainFrame, message.frameInfo.securityOrigin.host == Self.home.host,
            message.frameInfo.securityOrigin.protocol == "https", let body = message.body as? [String: Any]
        else { return }
        switch body["type"] as? String {
        case "ready":
            ready = true
            PhoneModel.shared.askedForCode = false
            let waiting = queued
            queued = []
            waiting.forEach(tell)
            tellPush()
            offerShares()
        case "parent": hasParent = body["has"] as? Bool == true
        // The Macs the page links to (their public keys): whose sealed pushes the Notify extension opens.
        // Where they are too (`machines`): the ones the app's own key dials, for Siri and the Watch.
        case "macs":
            NoteKey.macs = (body["keys"] as? [String] ?? []).compactMap { Data(base64Encoded: $0) }
            PhoneModel.shared.machines(Tunnel.Machine.list(body["machines"]))
        // The page's code for the app's own key (asked with `pairNative`).
        case "nativeCode": if let link = body["link"] as? String { PhoneModel.shared.take(code: link) }
        case "shown": shown?(); shown = nil
        case "haptic": Self.haptic(body["style"] as? String)
        // The page has a share's files: its folder goes, and with it the files' addresses.
        case "shared":
            if let id = body["id"] as? String, let folder = Shares.folder(id) {
                try? FileManager.default.removeItem(at: folder)
                toldShares.remove(id)
            }
        default: break
        }
    }

    /// The share sheet's hand-overs still open, told to the page (their files' names, types and sizes; the page fetches
    /// them from `zero-share://`). One a day old is deleted instead: the page never took it.
    func offerShares() {
        guard let root = Shares.root, let ids = try? FileManager.default.contentsOfDirectory(atPath: root.path) else { return }
        for id in ids {
            guard let folder = Shares.folder(id) else { continue }
            let made = (try? folder.resourceValues(forKeys: [.creationDateKey]).creationDate) ?? Date()
            if made < Date(timeIntervalSinceNow: -86_400) {
                try? FileManager.default.removeItem(at: folder)
                continue
            }
            guard !toldShares.contains(id), let manifest = Shares.manifest(id) else { continue }
            toldShares.insert(id)
            tell(["type": "share", "id": id, "items": manifest.items.map { ["name": $0.name, "type": $0.type, "size": $0.size] }])
        }
    }

    // `zero-share://<id>/<name>`: a share's file for the page, its bytes as they are (a video can be large: not base64
    // over the bridge). Only the names its list holds, only while its folder is there.
    func webView(_ webView: WKWebView, start task: any WKURLSchemeTask) {
        guard let url = task.request.url else { return }
        let id = url.host ?? ""
        var headers = ["Access-Control-Allow-Origin": Self.home.absoluteString]
        guard let folder = Shares.folder(id), let item = Shares.manifest(id)?.items.first(where: { "/" + $0.name == url.path }),
            let data = try? Data(contentsOf: folder.appendingPathComponent(item.name), options: .mappedIfSafe)
        else {
            task.didReceive(HTTPURLResponse(url: url, statusCode: 404, httpVersion: "HTTP/1.1", headerFields: headers)!)
            return task.didFinish()
        }
        headers["Content-Type"] = item.type
        headers["Content-Length"] = String(data.count)
        task.didReceive(HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: headers)!)
        task.didReceive(data)
        task.didFinish()
    }

    // Answered at once in `start`: nothing left to stop.
    func webView(_ webView: WKWebView, stop task: any WKURLSchemeTask) {}

    private static func haptic(_ style: String?) {
        switch style {
        case "success": UINotificationFeedbackGenerator().notificationOccurred(.success)
        case "warning": UINotificationFeedbackGenerator().notificationOccurred(.warning)
        case "error": UINotificationFeedbackGenerator().notificationOccurred(.error)
        case "light": UIImpactFeedbackGenerator(style: .light).impactOccurred()
        case "medium": UIImpactFeedbackGenerator(style: .medium).impactOccurred()
        default: UISelectionFeedbackGenerator().selectionChanged()
        }
    }

    // The console's own pages stay here; every other link opens in its own app (Safari, Mail, …).
    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
        guard let url = action.request.url, action.targetFrame?.isMainFrame != false else { return .allow }
        if url.host == Self.home.host || url.scheme == "about" || url.scheme == "blob" || url.scheme == "data" { return .allow }
        await UIApplication.shared.open(url)
        return .cancel
    }

    // A page reloaded with the app: the next one says "ready" again.
    func webView(_ webView: WKWebView, didStartProvisionalNavigation navigation: WKNavigation!) {
        ready = false
        hasParent = false
        toldShares = []
    }

    // target=_blank: the console's in place, the rest outside.
    func webView(
        _ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration, for action: WKNavigationAction,
        windowFeatures: WKWindowFeatures
    ) -> WKWebView? {
        if let url = action.request.url {
            if url.host == Self.home.host { webView.load(URLRequest(url: url)) } else { UIApplication.shared.open(url) }
        }
        return nil
    }

    // The page's process ended (memory, in the background): loaded again rather than left blank.
    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { webView.reload() }
}

private struct ShellView: UIViewRepresentable {
    func makeUIView(context: Context) -> BackSwipe {
        let shell = Shell.shared
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .default()
        configuration.userContentController.add(shell, name: "zero")
        configuration.setURLSchemeHandler(shell, forURLScheme: "zero-share")
        configuration.allowsInlineMediaPlayback = true
        // The page's sign it runs in the app, before any script (the bridge, `zero`, is there from the start too).
        configuration.applicationNameForUserAgent = "Mobile/15E148 ZeroApp/1"
        let view = WKWebView(frame: .zero, configuration: configuration)
        // The launch screen's colour until the page paints, not WebKit's white.
        view.isOpaque = false
        view.backgroundColor = UIColor(named: "page")
        view.navigationDelegate = shell
        view.uiDelegate = shell
        // No browser history gestures (no forward at all): back is the app's own, up its hierarchy (BackSwipe).
        view.allowsBackForwardNavigationGestures = false
        // The page draws under the bars itself (viewport-fit=cover and its safe-area insets).
        view.scrollView.contentInsetAdjustmentBehavior = .never
        // The page is the app: it doesn't stretch past its edges (bars stay put, nothing shows behind it). WebKit's
        // own under-page colour, the page's background, covers what's left.
        view.scrollView.bounces = false
        view.scrollView.alwaysBounceVertical = false
        view.isInspectable = true
        // A long press is the page's (its own menus), not Safari's link preview.
        view.allowsLinkPreview = false
        NoAccessoryBar.apply(to: view)
        shell.view = view
        let start = UserDefaults.standard.string(forKey: "shellStart").flatMap(URL.init(string:)) ?? Shell.home
        view.load(URLRequest(url: start))
        return BackSwipe(view)
    }

    func updateUIView(_ view: BackSwipe, context: Context) {}
}

/// The keyboard without Safari's form bar (up, down, Done) above it: the page's content view answers no accessory
/// view. A subclass of WebKit's own content view made at run time, as WebKit names no API for it.
@MainActor private enum NoAccessoryBar {
    static func apply(to view: WKWebView) {
        guard let content = view.scrollView.subviews.first(where: { NSStringFromClass(type(of: $0)).hasPrefix("WKContent") })
        else { return }
        let base: AnyClass = type(of: content)
        let name = NSStringFromClass(base) + "_ZeroNoBar"
        let made: AnyClass? =
            NSClassFromString(name)
            ?? {
                guard let made = objc_allocateClassPair(base, name, 0),
                    let method = class_getInstanceMethod(UIView.self, #selector(getter: UIResponder.inputAccessoryView))
                else { return nil }
                let none: @convention(block) (AnyObject) -> UIView? = { _ in nil }
                class_addMethod(
                    made, #selector(getter: UIResponder.inputAccessoryView), imp_implementationWithBlock(none),
                    method_getTypeEncoding(method))
                objc_registerClassPair(made)
                return made
            }()
        if let made { object_setClass(content, made) }
    }
}

/// Back as a navigation controller's: from the left edge, the screen follows the finger off to the right and the level
/// above shows beneath, sliding in from a little to the left under a fading shade; let go past half way (or flicked)
/// and it's there, else the screen springs back. The screen that leaves is a still picture of the page; under it the
/// page shows its parent at once ("peek"), changes route only once the swipe is through ("commit"), or shows the task
/// again as it was ("cancel", then "shown"). On a page with no parent, the same swipe opens the page's drawer. Never
/// while typing.
final class BackSwipe: UIView, UIGestureRecognizerDelegate {
    let web: WKWebView
    private let shade = UIView()
    private var picture: UIView?
    private var typing = false

    init(_ web: WKWebView) {
        self.web = web
        super.init(frame: .zero)
        backgroundColor = .black
        addSubview(web)
        shade.backgroundColor = .black
        shade.isUserInteractionEnabled = false
        let pan = UIScreenEdgePanGestureRecognizer(target: self, action: #selector(panned))
        pan.edges = .left
        // iOS 27 never asks the recognizer's own view whether it should begin, only a delegate: without this every edge
        // swipe slid the page, parent or none.
        pan.delegate = self
        addGestureRecognizer(pan)
        web.scrollView.panGestureRecognizer.require(toFail: pan)
        NotificationCenter.default.addObserver(
            self, selector: #selector(keyboard), name: UIResponder.keyboardWillShowNotification, object: nil)
        NotificationCenter.default.addObserver(
            self, selector: #selector(keyboard), name: UIResponder.keyboardWillHideNotification, object: nil)
    }

    required init?(coder: NSCoder) { nil }

    override func layoutSubviews() {
        super.layoutSubviews()
        if picture == nil { web.frame = bounds }
    }

    @objc private func keyboard(_ note: Notification) { typing = note.name == UIResponder.keyboardWillShowNotification }

    override func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
        guard gesture is UIScreenEdgePanGestureRecognizer else { return super.gestureRecognizerShouldBegin(gesture) }
        return !typing && picture == nil
    }

    @objc private func panned(_ pan: UIScreenEdgePanGestureRecognizer) {
        let width = max(bounds.width, 1)
        switch pan.state {
        case .began:
            guard Shell.shared.hasParent else { return Shell.shared.drawer() }
            guard let still = web.snapshotView(afterScreenUpdates: false) else { return pan.state = .cancelled }
            still.frame = bounds
            still.layer.shadowColor = UIColor.black.cgColor
            still.layer.shadowOpacity = 0.25
            still.layer.shadowRadius = 10
            still.layer.shadowPath = UIBezierPath(rect: still.bounds).cgPath
            // In dark, a black page over a black page has no shadow to see: a hairline at its edge (--border).
            // The page's own colour asked, not the system's: Settings can hold the page dark.
            var white: CGFloat = 1
            if web.underPageBackgroundColor.resolvedColor(with: traitCollection).getWhite(&white, alpha: nil), white < 0.5 {
                let edge = UIView(frame: CGRect(x: -1, y: 0, width: 1, height: bounds.height))
                edge.backgroundColor = UIColor(white: 1, alpha: 0.15)
                still.addSubview(edge)
            }
            shade.frame = bounds
            addSubview(shade)
            addSubview(still)
            picture = still
            Shell.shared.tell(["type": "back", "phase": "peek"])
            UISelectionFeedbackGenerator().selectionChanged()
            slide(0)
        case .changed:
            guard picture != nil else { return }
            slide(min(max(pan.translation(in: self).x / width, 0), 1))
        case .ended, .cancelled, .failed:
            guard picture != nil else { return }
            let done = pan.state == .ended && (pan.translation(in: self).x + pan.velocity(in: self).x * 0.2) / width > 0.5
            let speed = abs(pan.velocity(in: self).x) / width
            UIView.animate(
                withDuration: 0.35, delay: 0, usingSpringWithDamping: 1, initialSpringVelocity: speed,
                options: [.allowUserInteraction, .beginFromCurrentState]
            ) {
                self.slide(done ? 1 : 0)
            } completion: { _ in
                self.settle(done)
            }
        default: break
        }
    }

    /// `progress` 0 (the screen in place) to 1 (gone right, the level above in place).
    // Not `move(_:)`: that is UIResponder's edit action, and a call to it here went to UIKit's selector and crashed.
    private func slide(_ progress: CGFloat) {
        let width = bounds.width
        picture?.transform = CGAffineTransform(translationX: progress * width, y: 0)
        web.transform = CGAffineTransform(translationX: (progress - 1) * width * 0.3, y: 0)
        shade.alpha = (1 - progress) * 0.12
    }

    private func settle(_ done: Bool) {
        let finish = { [weak self] in
            guard let self else { return }
            self.picture?.removeFromSuperview()
            self.picture = nil
            self.shade.removeFromSuperview()
            self.web.transform = .identity
        }
        Shell.shared.tell(["type": "back", "phase": done ? "commit" : "cancel"])
        if done { return finish() }
        // The picture stays over the page until it shows the task again (or a moment passes, if it never says).
        Shell.shared.shown = finish
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) {
            Shell.shared.shown?(); Shell.shared.shown = nil
        }
    }
}

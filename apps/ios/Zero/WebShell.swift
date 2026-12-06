import SwiftUI
import WebKit

/// The app's screen: the console (the page every browser gets), in a web view. What the web can't do stays native
/// underneath: push and its notifications, the share sheet, Siri and the Watch, through the phone's own pairing.
struct WebShell: View {
    var body: some View {
        ShellView().ignoresSafeArea()
    }
}

/// Between the page and the app: `zero` messages in (main frame, the console's origin only), `zero-shell` events out.
@MainActor final class Shell: NSObject, WKScriptMessageHandler, WKNavigationDelegate, WKUIDelegate {
    static let shared = Shell()
    static let home = URL(string: "https://console.withzero.dev")!
    weak var view: WKWebView?
    /// Told before the page listened (a notification tapped at launch): sent on its "ready".
    private var queued: [[String: Any]] = []
    private var ready = false

    func tell(_ detail: [String: Any]) {
        guard ready, let view else { return queued.append(detail) }
        guard let json = try? JSONSerialization.data(withJSONObject: detail), let text = String(data: json, encoding: .utf8) else { return }
        view.evaluateJavaScript("window.dispatchEvent(new CustomEvent('zero-shell',{detail:\(text)}))")
    }

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        guard message.frameInfo.isMainFrame, message.frameInfo.securityOrigin.host == Self.home.host,
            message.frameInfo.securityOrigin.protocol == "https", let body = message.body as? [String: Any]
        else { return }
        switch body["type"] as? String {
        case "ready":
            ready = true
            let waiting = queued
            queued = []
            waiting.forEach(tell)
        case "haptic": Self.haptic(body["style"] as? String)
        default: break
        }
    }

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
    func webView(_ webView: WKWebView, didStartProvisionalNavigation navigation: WKNavigation!) { ready = false }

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
    func makeUIView(context: Context) -> WKWebView {
        let shell = Shell.shared
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .default()
        configuration.userContentController.add(shell, name: "zero")
        configuration.allowsInlineMediaPlayback = true
        // The page's sign it runs in the app, before any script (the bridge, `zero`, is there from the start too).
        configuration.applicationNameForUserAgent = "Mobile/15E148 ZeroApp/1"
        let view = WKWebView(frame: .zero, configuration: configuration)
        view.navigationDelegate = shell
        view.uiDelegate = shell
        view.allowsBackForwardNavigationGestures = true
        // The page draws under the bars itself (viewport-fit=cover and its safe-area insets).
        view.scrollView.contentInsetAdjustmentBehavior = .never
        // The page is the app: it doesn't stretch past its edges (bars stay put, nothing shows behind it). WebKit's
        // own under-page colour, the page's background, covers what's left.
        view.scrollView.bounces = false
        view.scrollView.alwaysBounceVertical = false
        view.isInspectable = true
        shell.view = view
        let start = UserDefaults.standard.string(forKey: "shellStart").flatMap(URL.init(string:)) ?? Shell.home
        view.load(URLRequest(url: start))
        return view
    }

    func updateUIView(_ view: WKWebView, context: Context) {}
}

import Foundation

/// Which page the app shows, and what stays in it. The rule: this Mac's own page when its zerod serves one (no relay,
/// fastest), else the console. Chosen once at launch; a page that fails to load is tried again, never swapped.
public enum Home {
    public static let console = URL(string: "https://console.withzero.dev")!
    /// `zerod serve`'s port unless it noted another (own.rs WEB_PORT).
    public static let defaultPort = 47300

    /// The port noted in ~/.zero/web-port, or the default.
    public static func port(_ noted: String?) -> Int {
        guard let port = noted.flatMap({ Int($0.trimmingCharacters(in: .whitespacesAndNewlines)) }), (1...65535).contains(port)
        else { return defaultPort }
        return port
    }

    /// The page's one name (web.rs NAME): a browser's key is bound to it.
    public static func local(port: Int) -> URL { URL(string: "http://zero.localhost:\(port)")! }

    /// What zerod answers without a pairing (GET /pair), on an address that needs no name lookup.
    public static func probe(port: Int) -> URL { URL(string: "http://127.0.0.1:\(port)/pair")! }

    /// Where the app opens: the page the user was last on (`saved`), when it is the home's own; else the home.
    public static func reopen(_ saved: String?, home: URL) -> URL {
        guard let url = saved.flatMap(URL.init(string:)), sameOrigin(url, home) else { return home }
        return url
    }

    /// Whether a pairing code from zerod may go to `home`: only zerod's own page, on the port it was found on at launch
    /// (`localPort`, nil when the home is the console or a `start` override), never any other page on that name.
    public static func pairs(_ home: URL, localPort: Int?) -> Bool {
        guard let port = localPort else { return false }
        return sameOrigin(home, local(port: port))
    }

    /// Scheme, host and port the same (a missing port as its scheme's default).
    public static func sameOrigin(_ a: URL, _ b: URL) -> Bool {
        a.scheme?.lowercased() == b.scheme?.lowercased() && a.host?.lowercased() == b.host?.lowercased()
            && effectivePort(a) == effectivePort(b)
    }

    /// Same, for a frame's origin as WebKit gives it (port 0 for the default).
    public static func sameOrigin(scheme: String, host: String, port: Int, _ home: URL) -> Bool {
        scheme.lowercased() == home.scheme?.lowercased() && host.lowercased() == home.host?.lowercased()
            && (port == 0 ? defaultPort(scheme) : port) == effectivePort(home)
    }

    private static func effectivePort(_ url: URL) -> Int? { url.port ?? defaultPort(url.scheme ?? "") }
    private static func defaultPort(_ scheme: String) -> Int? {
        switch scheme.lowercased() {
        case "http": 80
        case "https": 443
        default: nil
        }
    }
}

/// Where a link the page (or another app) opens goes.
public enum Place: Equatable {
    /// The page's own: loaded in the window.
    case inside
    /// A page path the page's router opens in place (a zero://pad link).
    case page(String)
    /// Loaded in the window as a new page (a zero://pair link: the page reads its fragment on load).
    case load(URL)
    /// Another site or app (Safari, Mail, …).
    case outside
    /// Nowhere: a zero:// link no page has (opening it outside would come back here).
    case drop
}

public func place(of url: URL, home: URL) -> Place {
    switch url.scheme?.lowercased() {
    case "about", "blob", "data": return .inside
    case "zero": return zeroLink(url, home: home) ?? .drop
    default: return Home.sameOrigin(url, home) ? .inside : .outside
    }
}

/// zero://pad/<id>#<section> as the page's /pads/<id>#<section> (lib/pads.ts padHref), zero://later/<id> as
/// /later/<id>; zero://pair?<fields> as the page's /#<fields> (lib/remote.ts reads the fragment and takes it off).
func zeroLink(_ url: URL, home: URL) -> Place? {
    switch url.host {
    case "pad", "later":
        let id = url.path.split(separator: "/").first.map(String.init) ?? ""
        guard !id.isEmpty, let kind = url.host else { return nil }
        return .page("/\(kind == "pad" ? "pads" : "later")/\(id)" + (url.fragment.map { "#\($0)" } ?? ""))
    case "pair":
        guard let fields = url.query, !fields.isEmpty, var parts = URLComponents(url: home, resolvingAgainstBaseURL: false)
        else { return nil }
        parts.path = "/"
        parts.percentEncodedFragment = fields
        return parts.url.map(Place.load)
    default: return nil
    }
}

/// The Dock's badge from the page's title, which counts what needs the user: "(3) Zero" → "3", "Zero" → "".
public func badge(title: String?) -> String {
    guard let title, title.hasPrefix("("), let end = title.firstIndex(of: ")") else { return "" }
    let count = title[title.index(after: title.startIndex)..<end]
    return Int(count).map { $0 > 0 ? String($0) : "" } ?? ""
}

/// The page's text size (View › Bigger, Smaller, Actual Size), in Safari's steps.
public enum TextSize {
    public static let steps: [Double] = [0.75, 0.85, 1, 1.1, 1.25, 1.5, 1.75, 2]

    /// The step after `size` (`by` 1) or before it (`by` -1); nil past either end. A size between steps goes to the
    /// nearest one that way.
    public static func next(_ size: Double, by: Int) -> Double? {
        by > 0 ? steps.first { $0 > size + 0.001 } : steps.last { $0 < size - 0.001 }
    }

    /// A kept size, if it is one of the steps; else 1.
    public static func kept(_ size: Double) -> Double { steps.contains(size) ? size : 1 }
}

/// What an action on a notification asks of the page, or nil for a plain click.
public func notificationAnswer(_ action: String, text: String?, data: [AnyHashable: Any]) -> [String: Any]? {
    let words = text?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    if let ask = data["ask"] as? String {
        if action.hasPrefix("option-"), let option = Int(action.dropFirst(7)) { return ["type": "answer", "ask": ask, "option": option] }
        if action == "reply", !words.isEmpty { return ["type": "answer", "ask": ask, "text": words] }
    }
    if let session = data["session"] as? String, action == "reply", !words.isEmpty {
        return ["type": "reply", "session": session, "text": words]
    }
    return nil
}

/// ⌥1 to ⌥9 as the rail's workspaces: the digit's place (0 to 8) by its physical key, with Option alone held, when
/// the character the key types is no plain ASCII one (a US layout's ¡™£): then the app takes it, and no field types
/// it. A layout that types ASCII there (a German ⌥5 to ⌥9: [ ] | { }) keeps it for typing; the page's rail still
/// switches outside a field. nil: not the app's.
public func workspaceKey(keyCode: UInt16, optionAlone: Bool, typed: String?) -> Int? {
    // kVK_ANSI_1 to kVK_ANSI_9.
    let digits: [UInt16] = [18, 19, 20, 21, 23, 22, 26, 28, 25]
    guard optionAlone, let index = digits.firstIndex(of: keyCode) else { return nil }
    if let typed, !typed.isEmpty, typed.unicodeScalars.allSatisfy({ $0.isASCII && $0.value >= 0x20 }) { return nil }
    return index
}

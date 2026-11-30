import CryptoKit
import Foundation
import os

/// Another Mac this one joined as a device (Settings › Devices), to show and steer its tasks: where its relay is, its
/// id there and its key, and its name.
public struct JoinedMac: Codable, Equatable, Identifiable, Sendable {
    public var relay: String
    public var mac: String
    public var key: Data
    public var name: String
    public var id: String { mac }

    public init(relay: String, mac: String, key: Data, name: String) {
        self.relay = relay; self.mac = mac; self.key = key; self.name = name
    }
}

/// The Macs this one joined, and whose agents the app uses: this Mac's own zerod, or a joined Mac's over the tunnel.
/// The joined Macs in defaults; this Mac's key as their device in the Keychain, beside the tunnel's own (Phones).
public enum Joined {
    static let macsKey = "joinedMacs", agentsKey = "agents"

    public static var macs: [JoinedMac] {
        get { state.withLock { $0.macs } }
        set {
            state.withLock { $0.macs = newValue }
            UserDefaults.standard.set(try? JSONEncoder().encode(newValue), forKey: macsKey)
        }
    }

    /// The joined Mac whose agents the app uses, by id: none, this Mac's.
    public static var agents: String? {
        get { state.withLock { $0.agents } }
        set {
            state.withLock { $0.agents = newValue }
            UserDefaults.standard.set(newValue, forKey: agentsKey)
        }
    }

    /// The Mac whose agents the app uses: nil for this one, also when the one picked was left since.
    public static func host(agents: String?, among macs: [JoinedMac]) -> JoinedMac? { macs.first { $0.mac == agents } }
    public static var current: JoinedMac? { state.withLock { host(agents: $0.agents, among: $0.macs) } }

    private struct State { var macs: [JoinedMac]; var agents: String?; var folders: [String] = []; var home: Home? }
    private static let state = OSAllocatedUnfairLock(
        initialState: State(
            macs: UserDefaults.standard.data(forKey: macsKey).flatMap { try? JSONDecoder().decode([JoinedMac].self, from: $0) } ?? [],
            agents: UserDefaults.standard.string(forKey: agentsKey)))

    /// This Mac's key as a device of the Macs it joins: one for all of them, made the first time.
    static let key: Curve25519.KeyAgreement.PrivateKey =
        Keychain.loadString(service: "Zero tunnel", account: "device key").flatMap { Data(base64Encoded: $0) }
        .flatMap { try? Curve25519.KeyAgreement.PrivateKey(rawRepresentation: $0) }
        ?? {
            let fresh = Curve25519.KeyAgreement.PrivateKey()
            Keychain.saveString(fresh.rawRepresentation.base64EncodedString(), service: "Zero tunnel", account: "device key")
            return fresh
        }()

    static var thisMac: String { Host.current().localizedName ?? "Mac" }

    static func lines(to mac: JoinedMac, code: String? = nil) throws -> TunnelLines {
        try TunnelLines(relay: mac.relay, mac: mac.mac, macKey: mac.key, key: key, code: code, name: thisMac, kind: .mac)
    }

    /// Joins the Mac whose pair link this is: connects with its code and asks the Mac's name, which says it took this
    /// one. Kept only then. Throws what went wrong.
    public static func join(_ link: String) async throws -> JoinedMac {
        guard let invite = Tunnel.Invite(link: link.trimmingCharacters(in: .whitespacesAndNewlines)) else {
            throw ZerodError(message: "That isn't a pair link")
        }
        var joined = JoinedMac(relay: invite.relay, mac: invite.mac, key: invite.key, name: "Mac")
        let zerod = ZerodLink(connection: try lines(to: joined, code: invite.code))
        // No answer in time: given up (a Mac that refuses the code closes the connection, which fails the call at once).
        let late = Task {
            try await Task.sleep(for: .seconds(20))
            zerod.end()
        }
        defer { late.cancel(); zerod.end() }
        guard let name = try? await zerod.call("name") as? String else {
            throw ZerodError(message: "The other Mac didn't take the code. Make a new one there and paste its link again.")
        }
        joined.name = name
        macs = macs.filter { $0.mac != joined.mac } + [joined]
        return joined
    }

    /// Forgets a joined Mac (it keeps this one in its own list until removed there); its agents no longer used.
    public static func leave(_ id: String) {
        if agents == id { agents = nil }
        macs = macs.filter { $0.mac != id }
    }

    /// The joined Mac's folders for New task, read each time the app connects to it.
    public static var folders: [String] {
        get { state.withLock { $0.folders } }
        set { state.withLock { $0.folders = newValue } }
    }

    /// Where the joined Mac keeps what Zero makes (the Bridge's `home`): its home folder and Zero's own. Nil until it
    /// says, and from a Mac whose Zero is older than the question.
    public struct Home: Equatable, Sendable {
        public var home: String
        public var zero: String
        public init(home: String, zero: String) { self.home = home; self.zero = zero }
        public init?(_ reply: Any?) {
            guard let reply = reply as? [String: Any], let home = reply["home"] as? String, let zero = reply["zero"] as? String
            else { return nil }
            self.init(home: home, zero: zero)
        }
        public var answer: [String: String] { ["home": home, "zero": zero] }
    }

    /// The joined Mac's, read as the app connects to it.
    public static var home: Home? {
        get { state.withLock { $0.home } }
        set { state.withLock { $0.home = newValue } }
    }
}

extension ZerodLink {
    /// The app's link for requests: this Mac's zerod, or the Mac whose agents it uses (`Joined.current`). That one is
    /// shared, so a settings view doesn't make a handshake through the relay of its own; its `close` keeps it open.
    public static func open() throws -> ZerodLink {
        guard let host = Joined.current else { return try ZerodLink() }
        return try Remote.lock.withLock { remote in
            if let link = remote.link, remote.mac == host.mac, !link.isClosed { return link }
            let link = ZerodLink(connection: try Joined.lines(to: host))
            link.shared = true
            remote = Remote(mac: host.mac, link: link)
            return link
        }
    }

    /// A link of its own, for one that follows zerod (Workspace, Store): this Mac's zerod, started if it isn't running,
    /// or the joined Mac's, tried less often each time it doesn't answer. Nil: not reached.
    public static func connect() async -> ZerodLink? {
        guard let host = Joined.current else { return await ensureRunning() ? try? ZerodLink() : nil }
        let wait = Remote.lock.withLock { remote in
            defer { remote.tries += 1 }
            return remote.tries == 0 ? 0 : min(30, 0.5 * pow(2, Double(remote.tries)))
        }
        // In short steps, so the agents moving (back to this Mac, say) cuts the wait short.
        var waited = 0.0
        while waited < wait, Joined.current == host {
            try? await Task.sleep(for: .milliseconds(250))
            waited += 0.25
        }
        guard Joined.current == host, let lines = try? Joined.lines(to: host) else { return nil }
        lines.onHeard = { Remote.lock.withLock { $0.tries = 0 } }
        return ZerodLink(connection: lines)
    }

    /// The app's agents moved: the shared link to the last Mac closed, and the next one tried at once.
    public static func moved() {
        let old = Remote.lock.withLock { remote in
            defer { remote = Remote() }
            return remote.link
        }
        old?.end()
    }

    private struct Remote {
        var mac = ""
        var link: ZerodLink?
        /// Connections to it in a row that it hasn't answered.
        var tries = 0
        static let lock = OSAllocatedUnfairLock(initialState: Remote())
    }
}

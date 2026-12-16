import CryptoKit
import Foundation

/// Zero's tunnel between a phone and the Mac, through a relay that passes frames it can't read (apps/relay): pairing
/// by a code in a QR, then Noise (Noise.swift) end to end, then zerod's own lines, as the Mac app sends them on the
/// socket. The Mac's side is `Host` and a `Link` per phone; the phone's is `Phone`. The relay's WebSocket and zerod's
/// socket are the apps'.
public enum Tunnel {
    public enum Failure: Error, Equatable { case wrongMac, notReady }

    /// What the QR code says: where the relay is, which Mac, its key, and a one-time code to pair with.
    public struct Invite: Codable, Equatable, Sendable {
        public var relay: String
        public var mac: String
        public var key: Data
        public var code: String
        /// A phone's QR while the Mac's network takes phones (build-dev/mesh/phase8.md): the Mac's mesh key, pinned in
        /// the admission, and a phone code for it. An app from before reads the four items above only.
        public var meshKey: Data?
        public var meshCode: String?

        /// As a link: zero://pair?relay=…&mac=…&key=…&code=…, then mk=…&mc=… when it has them.
        public var link: String {
            var parts = URLComponents()
            parts.scheme = "zero"; parts.host = "pair"
            parts.queryItems = [
                .init(name: "relay", value: relay), .init(name: "mac", value: mac),
                .init(name: "key", value: key.base64EncodedString()), .init(name: "code", value: code),
            ]
            if let meshKey, let meshCode {
                parts.queryItems! += [.init(name: "mk", value: meshKey.base64EncodedString()), .init(name: "mc", value: meshCode)]
            }
            return parts.string ?? ""
        }

        public init(relay: String, mac: String, key: Data, code: String, meshKey: Data? = nil, meshCode: String? = nil) {
            self.relay = relay; self.mac = mac; self.key = key; self.code = code
            self.meshKey = meshKey; self.meshCode = meshCode
        }

        public init?(link: String) {
            guard let parts = URLComponents(string: link), parts.scheme == "zero", parts.host == "pair" else { return nil }
            let value = { (name: String) in parts.queryItems?.first { $0.name == name }?.value }
            guard let relay = value("relay"), let mac = value("mac"), let key = value("key").flatMap({ Data(base64Encoded: $0) }),
                let code = value("code")
            else { return nil }
            // Both or neither: a mesh key with no code (or a key that isn't one) is the old link.
            if let meshKey = value("mk").flatMap({ Data(base64Encoded: $0) }), meshKey.count == 32, let meshCode = value("mc") {
                self.init(relay: relay, mac: mac, key: key, code: code, meshKey: meshKey, meshCode: meshCode)
            } else {
                self.init(relay: relay, mac: mac, key: key, code: code)
            }
        }
    }

    /// A paired phone: its name and its public key, which is who it is.
    public struct Device: Codable, Equatable, Identifiable, Sendable {
        public var id: String { Data(SHA256.hash(data: key)).prefix(8).map { String(format: "%02x", $0) }.joined() }
        public var name: String
        public var key: Data
        public var added: Date
        /// Where Apple's push reaches it, once it has said.
        public var push: String?
        /// Its key as zerod knows it (devices.rs).
        public var keyText: String { key.base64EncodedString() }
    }

    /// What a device says in the handshake's last message, encrypted: its name, the code when it's pairing, and what
    /// it is (none: a phone, as phones from before kinds say nothing).
    struct Hello: Codable { var name: String; var code: String?; var kind: DeviceKind? }

    /// How long a pairing code is good for.
    public static let codeLife: TimeInterval = 5 * 60

    /// The Mac's side: its key, the phones paired with it, the codes on offer.
    public final class Host {
        let key: Curve25519.KeyAgreement.PrivateKey
        public private(set) var devices: [Device]
        /// Each code on offer: until when, and the level the device pairing with it gets.
        var codes: [String: (until: Date, level: DeviceLevel)] = [:]
        /// Told the devices whenever they change, to keep them.
        public var onChange: (([Device]) -> Void)?

        public init(key: Curve25519.KeyAgreement.PrivateKey, devices: [Device] = []) {
            self.key = key
            self.devices = devices
        }

        public var publicKey: Data { key.publicKey.rawRepresentation }

        /// A new code, good once for `codeLife`, in an invite for the QR code: the device pairing with it gets `level`.
        public func invite(relay: String, mac: String, level: DeviceLevel = .work, now: Date = Date()) -> Invite {
            codes = codes.filter { $0.value.until > now }
            let code = String(format: "%06d", Int.random(in: 0..<1_000_000))
            codes[code] = (now + Tunnel.codeLife, level)
            return Invite(relay: relay, mac: mac, key: publicKey, code: code)
        }

        public func link() -> Link { Link(host: self) }

        /// A note only `device` can read.
        public func seal(_ note: Data, for device: Device) throws -> Data { try Tunnel.seal(note, from: key, to: device.key) }

        public func remove(_ id: String) {
            devices.removeAll { $0.id == id }
            onChange?(devices)
        }

        /// The phone's token for Apple's push.
        public func setPush(_ token: String, for id: String) {
            guard let index = devices.firstIndex(where: { $0.id == id }), devices[index].push != token else { return }
            devices[index].push = token
            onChange?(devices)
        }

        /// The phone with this key: known already, or paired now with a code on offer (spent by it), with that code's
        /// level.
        func admit(_ key: Data, _ hello: Hello, now: Date) -> (device: Device, paired: DeviceLevel?)? {
            if let known = devices.first(where: { $0.key == key }) { return (known, nil) }
            guard let code = hello.code, let offer = codes[code], offer.until > now else { return nil }
            codes[code] = nil
            let device = Device(name: hello.name, key: key, added: now)
            devices.append(device)
            onChange?(devices)
            return (device, offer.level)
        }
    }

    /// One phone's connection, on the Mac: the handshake, then its lines.
    public struct Link {
        public enum Event { case send(Data), ready(Device), refused(String), lines([Data]) }
        let host: Host
        var handshake: Noise.Handshake
        var transport: Noise.Transport?
        var joiner = Noise.Joiner()
        public private(set) var device: Device?
        /// The level picked for it, when it paired just now (its code's): zerod is told it before anything else.
        public private(set) var paired: DeviceLevel?
        /// What it said it is: zerod keeps it with the level when it pairs.
        public private(set) var kind = DeviceKind.phone

        init(host: Host) {
            self.host = host
            handshake = Noise.Handshake(initiator: false, key: host.key)
        }

        /// A frame from the relay.
        public mutating func receive(_ frame: Data, now: Date = Date()) throws -> Event {
            if var transport {
                defer { self.transport = transport }
                return .lines(try joiner.add(frame, with: &transport.receive).map { [$0] } ?? [])
            }
            if handshake.step == 0 {
                // The phone's first message: answered with the Mac's.
                _ = try handshake.read(frame)
                return .send(try handshake.write())
            }
            let payload = try handshake.read(frame)
            guard let key = handshake.remote, let hello = try? JSONDecoder().decode(Hello.self, from: payload) else {
                return .refused("No hello")
            }
            guard let (device, paired) = host.admit(key, hello, now: now) else { return .refused("Not paired") }
            transport = try handshake.split()
            self.device = device
            self.paired = paired
            kind = hello.kind ?? .phone
            return .ready(device)
        }

        /// A line for the phone, as the frames to send.
        public mutating func send(_ line: Data) throws -> [Data] {
            guard var transport else { throw Failure.notReady }
            defer { self.transport = transport }
            return try Noise.pieces(of: line, with: &transport.send)
        }
    }

    /// The phone's side: it starts the handshake, checks the Mac is the one it scanned, says who it is.
    public struct Phone: TunnelDevice {
        public let key: Curve25519.KeyAgreement.PrivateKey
        let mac: Data
        let hello: Hello
        var handshake: Noise.Handshake
        var transport: Noise.Transport?
        var joiner = Noise.Joiner()

        /// Pairing, with the invite's code. `kind`: none for a phone.
        public init(key: Curve25519.KeyAgreement.PrivateKey, invite: Invite, name: String, kind: DeviceKind? = nil) {
            self.init(key: key, mac: invite.key, hello: Hello(name: name, code: invite.code, kind: kind))
        }

        /// Paired already: the Mac's key, kept from the invite.
        public init(key: Curve25519.KeyAgreement.PrivateKey, mac: Data, name: String, kind: DeviceKind? = nil) {
            self.init(key: key, mac: mac, hello: Hello(name: name, code: nil, kind: kind))
        }

        init(key: Curve25519.KeyAgreement.PrivateKey, mac: Data, hello: Hello) {
            self.key = key; self.mac = mac; self.hello = hello
            handshake = Noise.Handshake(initiator: true, key: key)
        }

        public var ready: Bool { transport != nil }

        public mutating func start() throws -> Data { try handshake.write() }

        /// The Mac's answer to the first message: gives the last, or throws if the Mac isn't the one paired with.
        public mutating func receive(_ frame: Data) throws -> [Data] {
            _ = try handshake.read(frame)
            guard handshake.remote == mac else { throw Failure.wrongMac }
            let last = try handshake.write(try JSONEncoder().encode(hello))
            transport = try handshake.split()
            return [last]
        }

        public mutating func send(_ line: Data) throws -> [Data] {
            guard var transport else { throw Failure.notReady }
            defer { self.transport = transport }
            return try Noise.pieces(of: line, with: &transport.send)
        }

        /// A frame from the Mac: the lines it completes.
        public mutating func lines(_ frame: Data) throws -> [Data] {
            guard var transport else { throw Failure.notReady }
            defer { self.transport = transport }
            return try joiner.add(frame, with: &transport.receive).map { [$0] } ?? []
        }
    }

    /// A note for one phone that only it can read (a push's words, through Apple): sealed with the key the Mac's and
    /// the phone's static keys agree on, a fresh nonce each time.
    public static func seal(_ plain: Data, from mine: Curve25519.KeyAgreement.PrivateKey, to theirs: Data) throws -> Data {
        try ChaChaPoly.seal(plain, using: noteKey(mine, theirs)).combined
    }

    public static func open(_ sealed: Data, with mine: Curve25519.KeyAgreement.PrivateKey, from theirs: Data) throws -> Data {
        try ChaChaPoly.open(ChaChaPoly.SealedBox(combined: sealed), using: noteKey(mine, theirs))
    }

    /// What a push shows (the Notify extension): nil fields keep the push's own.
    public struct Shown: Equatable {
        public struct Ask: Equatable { public let id: String, kind: String, options: [String] }
        public var title: String?, body: String?
        /// Answered from its buttons.
        public var ask: Ask?
        /// Whether a tap opens the task it names.
        public var opens = true
    }

    /// The note a Mac sealed for this phone, opened. From a Mac a removal the phone keeps names (`claimed`), one fixed
    /// line and nothing of its own: no words, no buttons, no task to open.
    public static func shown(
        _ sealed: Data?, with mine: Curve25519.KeyAgreement.PrivateKey, from theirs: Data, claimed: Bool
    ) -> Shown {
        if claimed { return Shown(title: "Zero: open the app", body: "", ask: nil, opens: false) }
        guard let sealed, let plain = try? open(sealed, with: mine, from: theirs),
            let note = try? JSONDecoder().decode([String: String].self, from: plain)
        else { return Shown() }
        let ask = note["ask"].flatMap { id in
            note["kind"].flatMap { kind in
                note["options"].flatMap { try? JSONDecoder().decode([String].self, from: Data($0.utf8)) }
                    .map { Shown.Ask(id: id, kind: kind, options: $0) }
            }
        }
        return Shown(title: note["title"], body: note["body"], ask: ask)
    }

    static func noteKey(_ mine: Curve25519.KeyAgreement.PrivateKey, _ theirs: Data) throws -> SymmetricKey {
        try mine.sharedSecretFromKeyAgreement(with: .init(rawRepresentation: theirs))
            .hkdfDerivedSymmetricKey(using: SHA256.self, salt: Data("zero note".utf8), sharedInfo: Data(), outputByteCount: 32)
    }

    /// What needs the Mac in front of you: setting up Chrome, a provider's own terminal, pairing another phone.
    public static let macOnly: Set<String> = [
        "browserAttach", "browserAnswer", "browserSetup", "openTerminal", "closeTerminal", "saveMcpServer", "deleteMcpServer",
    ]

    /// A phone's request line: passed on to zerod, or (a Mac-only op) answered here with an error.
    public static func screen(_ line: Data) -> (pass: Data?, reply: Data?) {
        guard let request = try? JSONSerialization.jsonObject(with: line) as? [String: Any], let op = request["op"] as? String,
            macOnly.contains(op)
        else {
            return (line, nil)
        }
        let reply: [String: Any] = ["id": request["id"] ?? NSNull(), "ok": false, "error": "Only on the Mac: \(op)"]
        return (nil, try? JSONSerialization.data(withJSONObject: reply))
    }
}

extension Tunnel {
    /// A phone's frames kept under the relay's rate (apps/relay `limits`: 1000 frames at once, then 100 a second, both
    /// ways for a Mac; past it the relay closes the phone). Half the burst and 60 a second, the rest left for the Mac's
    /// frames (a video's parts' answers among them): a video goes up at about 2.8 MB a second, rather than all at once
    /// and cut.
    public struct Pace {
        let burst: Double, rate: Double
        var allowance: Double, at: Date
        public init(burst: Double = 500, rate: Double = 60, now: Date = Date()) {
            self.burst = burst; self.rate = rate; allowance = burst; at = now
        }

        /// One frame more: how long to wait before sending it.
        public mutating func next(now: Date = Date()) -> TimeInterval {
            allowance = min(burst, allowance + max(0, now.timeIntervalSince(at)) * rate)
            at = now
            allowance -= 1
            return allowance >= 0 ? 0 : -allowance / rate
        }
    }
}

/// What a paired device may do on this Mac, each level all of the one before: see (watch), act on tasks (work), change
/// Zero's setup (owner). Set on the Mac, kept by zerod (devices.rs), which checks every op it answers against it.
public enum DeviceLevel: String, Codable, CaseIterable, Comparable, Sendable {
    case watch, work, owner

    public static func < (a: DeviceLevel, b: DeviceLevel) -> Bool {
        allCases.firstIndex(of: a)! < allCases.firstIndex(of: b)!
    }
}

/// `browser`: a page, or the iPhone app's own key paired as one (the standalone serves no phone).
public enum DeviceKind: String, Codable, Sendable { case mac, phone, browser }

/// A paired device as zerod keeps it: its key (base64), name, kind and level.
public struct PairedDevice: Codable, Equatable, Sendable {
    public var key: String
    public var name: String
    public var kind: DeviceKind
    public var level: DeviceLevel

    public init(key: String, name: String, kind: DeviceKind, level: DeviceLevel) {
        self.key = key; self.name = name; self.kind = kind; self.level = level
    }
}

/// The requests the Mac app answers for a device rather than zerod (zerod's tunnel asks the app: tunnel.rs,
/// Phones.swift), and the level each needs, by the same rule as zerod's (devices.rs's LEVELS): an op not here isn't
/// answered by the app at all.
public enum DeviceOps {
    public static let levels: [String: DeviceLevel] = [
        "name": .watch, "projects": .watch, "sidebar": .watch, "models": .watch, "image": .watch, "downloadPart": .watch,
        // Where the Mac keeps what Zero makes (its home, Zero's folder): which of its tasks' folders are Zero's own.
        "home": .watch,
        // Taking a task's notification off, and where the device's own pushes go.
        "looked": .watch, "pushToken": .watch,
        // A file kept on the Mac for a task to read: sending one to a task is work.
        "upload": .work, "uploadPart": .work, "uploadDone": .work,
        "mcpServers": .owner,
    ]

    /// Whether a device at `level` (none: zerod doesn't know it) may make `op`, one the app answers.
    public static func allows(_ level: DeviceLevel?, _ op: String) -> Bool {
        guard let level, let needs = levels[op] else { return false }
        return needs <= level
    }

    /// The answer to an op refused.
    public static func refusal(id: Any?, op: String) -> Data? {
        try? JSONSerialization.data(withJSONObject: [
            "id": id ?? NSNull(), "ok": false, "error": "Your device's level doesn't allow \(op)",
        ])
    }
}

/// A device's end of a conn to a Mac: its handshake, then lines sealed and opened (Tunnel.Phone, MeshPhone.Link).
public protocol TunnelDevice {
    var ready: Bool { get }
    mutating func start() throws -> Data
    /// The Mac's answer to the first message: the last one to send.
    mutating func receive(_ frame: Data) throws -> [Data]
    mutating func send(_ line: Data) throws -> [Data]
    mutating func lines(_ frame: Data) throws -> [Data]
}

extension Tunnel {
    /// A machine the iPhone app's own key reaches as a browser (the standalone serves no phone): its relay, id and
    /// key, as the app's page keeps its pairings and hands them over (its `macs` message's `machines`).
    public struct Machine: Codable, Equatable, Sendable {
        public var relay: String, mac: String, key: Data
        public init(relay: String, mac: String, key: Data) { self.relay = relay; self.mac = mac; self.key = key }

        /// The machines a page said: `[{relay, mac, key}]`, the key base64; any other entry left out.
        public static func list(_ said: Any?) -> [Machine] {
            (said as? [[String: Any]] ?? []).compactMap { entry in
                guard let relay = entry["relay"] as? String, relay.hasPrefix("wss://") || relay.hasPrefix("ws://"),
                    let mac = entry["mac"] as? String, !mac.isEmpty,
                    let key = (entry["key"] as? String).flatMap({ Data(base64Encoded: $0) }), key.count == 32
                else { return nil }
                return Machine(relay: relay, mac: mac, key: key)
            }
        }
    }

    /// The probe a browser's link sends first, as zerod says nothing to a browser until asked.
    public static let probe = #"{"id":"probe","op":"hello"}"#

    /// A browser link's first line, the probe's answer: whether the machine knows the key. `{"forgotten":true}`, a key
    /// it doesn't know, is no; so is any other line.
    public static func answered(_ first: Data) -> Bool {
        guard let line = try? JSONSerialization.jsonObject(with: first) as? [String: Any] else { return false }
        return line["id"] as? String == "probe" && line["ok"] as? Bool == true
    }
}

extension Tunnel {
    /// A browser link's first line saying the machine doesn't know the key (tunnel.rs, the standalone's word).
    public static func forgotten(_ first: Data) -> Bool {
        (try? JSONSerialization.jsonObject(with: first) as? [String: Any])?["forgotten"] as? Bool == true
    }
}

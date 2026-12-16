import CryptoKit
import Foundation

/// A phone as a light member of its Macs' network (build-dev/mesh/phase8.md; zerod's mesh/phone.rs): it signs its
/// own record and nothing else, holds no log and gets no secret. What it keeps is the Macs it knows and the removals
/// they signed, and it never uses a Mac that any of those names.
public enum MeshPhone {
    /// The admission's prologue and first payload.
    public static let admit = Data("zero mesh phone v1".utf8)
    /// The phone link's.
    public static let link = Data("zero mesh phone link v1".utf8)
    static let mac: UInt8 = 1, phone: UInt8 = 2
    static let record = 1 + 32 + 32 + 64

    /// What a member signs: the context's length, the context, the mesh id, then the body (zerod's mesh.rs).
    static func signed(_ context: String, _ id: Data, _ body: Data) -> Data {
        let name = Data(context.utf8)
        return Data([UInt8(name.count)]) + name + id + body
    }

    public struct Member: Equatable, Hashable {
        public let signing: Data, noise: Data, phone: Bool
    }

    /// The phone's own keys.
    public struct Keys {
        public let signing: Curve25519.Signing.PrivateKey
        public let noise: Curve25519.KeyAgreement.PrivateKey

        public init(signing: Curve25519.Signing.PrivateKey = .init(), noise: Curve25519.KeyAgreement.PrivateKey = .init()) {
            self.signing = signing; self.noise = noise
        }

        /// Its record in network `mesh`: a phone's, signed by its own signing key.
        public func record(in mesh: Data) throws -> Data {
            let body = Data([phone]) + signing.publicKey.rawRepresentation + noise.publicKey.rawRepresentation
            return body + (try signing.signature(for: signed("zero mesh identity", mesh, body)))
        }
    }

    /// A record that checks in `mesh`, a Mac's or a phone's.
    public static func open(_ record: Data, in mesh: Data) -> Member? {
        let record = Data(record)
        guard record.count == Self.record, record[0] == mac || record[0] == phone else { return nil }
        let body = record.prefix(65), signing = record.subdata(in: 1..<33), noise = record.subdata(in: 33..<65)
        guard let key = try? Curve25519.Signing.PublicKey(rawRepresentation: signing),
            key.isValidSignature(record.suffix(64), for: signed("zero mesh identity", mesh, body)), !lowOrder(noise)
        else { return nil }
        return Member(signing: signing, noise: noise, phone: record[0] == phone)
    }

    static let nine = try! Curve25519.KeyAgreement.PrivateKey(rawRepresentation: Data(repeating: 9, count: 32))

    /// An X25519 key of small order, one no one need hold, as zerod's `low_order` has it: the shared secret with any
    /// key is zero (CryptoKit may refuse to make it).
    static func lowOrder(_ key: Data) -> Bool {
        guard let point = try? Curve25519.KeyAgreement.PublicKey(rawRepresentation: key),
            let shared = try? nine.sharedSecretFromKeyAgreement(with: point)
        else { return true }
        return shared.withUnsafeBytes { $0.allSatisfy { $0 == 0 } }
    }

    /// The phone's side of an admission (Noise XX, the phone the initiator), to the Mac whose mesh key the QR pinned.
    public struct Admission {
        var handshake: Noise.Handshake
        let pinned: Data

        public init(keys: Keys, pinned: Data, ephemeral: Curve25519.KeyAgreement.PrivateKey = .init()) {
            handshake = Noise.Handshake(initiator: true, key: keys.noise, prologue: admit, ephemeral: ephemeral)
            self.pinned = pinned
        }

        public mutating func first() throws -> Data { try handshake.write(admit) }

        /// The Mac's answer: its network's id and its record, a Mac's with the pinned key, which the handshake
        /// proved. The network's id, for the phone's record.
        public mutating func read(_ message: Data) throws -> Data {
            let said = try handshake.read(message)
            guard said.count == 32 + MeshPhone.record else { throw Refused.notTheMac }
            let id = said.prefix(32), mac = open(said.suffix(MeshPhone.record), in: id)
            guard let mac, !mac.phone, mac.noise == pinned, handshake.remote == pinned else { throw Refused.notTheMac }
            return Data(id)
        }

        /// The third message: the code, the phone's record, its tunnel key and its name.
        public mutating func third(code: String, record: Data, tunnel: Data, name: String) throws -> Data {
            try handshake.write(Data(code.utf8) + record + tunnel + Data(Self.cut(name).utf8))
        }

        /// A name zerod takes: at most 128 bytes, cut between characters (zerod spends the code before it reads the
        /// name, so a name it refuses costs the code).
        static func cut(_ name: String) -> String {
            var name = name
            while name.utf8.count > 128 { name.removeLast() }
            return name
        }

        public var hash: Data { handshake.hash }
        public func split() throws -> Noise.Transport { try handshake.split() }
    }

    public enum Refused: Error { case notTheMac, closed }

    /// The relay's socket to the Mac `mac` on `relay`, as a phone reaches it.
    static func socket(relay: String, mac: String) throws -> URLSessionWebSocketTask {
        let base = relay.replacingOccurrences(of: "https://", with: "wss://").trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        guard let url = URL(string: base + "/phone/" + mac) else { throw URLError(.badURL) }
        let task = URLSession.shared.webSocketTask(with: url)
        task.resume()
        return task
    }

    /// The phone link's handshake to a member Mac, its mesh key pinned (`LINK` its first payload, the third empty),
    /// then lines as a paired phone's: what TunnelLines carries.
    public struct Link: TunnelDevice {
        var handshake: Noise.Handshake
        let pinned: Data
        var transport: Noise.Transport?
        var joiner = Noise.Joiner()

        public init(keys: Keys, pinned: Data, ephemeral: Curve25519.KeyAgreement.PrivateKey = .init()) {
            handshake = Noise.Handshake(initiator: true, key: keys.noise, prologue: MeshPhone.link, ephemeral: ephemeral)
            self.pinned = pinned
        }

        public var ready: Bool { transport != nil }
        public mutating func start() throws -> Data { try handshake.write(MeshPhone.link) }

        public mutating func receive(_ frame: Data) throws -> [Data] {
            _ = try handshake.read(frame)
            guard handshake.remote == pinned else { throw Refused.notTheMac }
            let last = try handshake.write()
            transport = try handshake.split()
            return [last]
        }

        public mutating func send(_ line: Data) throws -> [Data] {
            guard var transport else { throw Refused.closed }
            defer { self.transport = transport }
            return try Noise.pieces(of: line, with: &transport.send)
        }

        public mutating func lines(_ frame: Data) throws -> [Data] {
            guard var transport else { throw Refused.closed }
            defer { self.transport = transport }
            return try joiner.add(frame, with: &transport.receive).map { [$0] } ?? []
        }
    }

    static func next(_ socket: any FrameSocket) async throws -> Data {
        try await withCheckedThrowingContinuation { done in socket.receive { done.resume(with: $0) } }
    }

    static func put(_ socket: any FrameSocket, _ frame: Data) async throws {
        try await withCheckedThrowingContinuation { (done: CheckedContinuation<Void, Error>) in
            socket.send(frame) { error in if let error { done.resume(throwing: error) } else { done.resume() } }
        }
    }

    /// The admission over `socket` to the Mac whose mesh key the QR pinned: its network's id and record, checked,
    /// then the code, this phone's record, its tunnel key and its name. The network, as the Mac then tells it.
    static func admit(
        keys: Keys, pinned: Data, code: String, tunnel: Data, name: String, over socket: any FrameSocket
    ) async throws -> [String: Any] {
        defer { socket.hangUp() }
        var admission = Admission(keys: keys, pinned: pinned)
        try await put(socket, try admission.first())
        let id = try admission.read(try await next(socket))
        try await put(socket, try admission.third(code: code, record: try keys.record(in: id), tunnel: tunnel, name: name))
        var transport = try admission.split(), joiner = Noise.Joiner()
        while true {
            if let line = try joiner.add(try await next(socket), with: &transport.receive) {
                guard let event = try JSONSerialization.jsonObject(with: line) as? [String: Any] else { throw Refused.closed }
                return event
            }
        }
    }

    /// The admission to the Mac a QR names, through the relay.
    public static func admit(keys: Keys, invite: Tunnel.Invite, tunnel: Data, name: String) async throws -> [String: Any] {
        guard let pinned = invite.meshKey, let code = invite.meshCode else { throw Refused.notTheMac }
        return try await admit(
            keys: keys, pinned: pinned, code: code, tunnel: tunnel, name: name, over: try socket(relay: invite.relay, mac: invite.mac))
    }

    /// The read-only dial: a Mac the phone no longer uses (or one it only listens to), dialed to hear its network.
    /// The handshake, the first line, then closed: never a word to it.
    static func read(keys: Keys, pinned: Data, over socket: any FrameSocket) async -> [String: Any]? {
        defer { socket.hangUp() }
        var link = Link(keys: keys, pinned: pinned)
        do {
            try await put(socket, try link.start())
            for frame in try link.receive(try await next(socket)) { try await put(socket, frame) }
            while true {
                if let line = try link.lines(try await next(socket)).first {
                    return try JSONSerialization.jsonObject(with: line) as? [String: Any]
                }
            }
        } catch { return nil }
    }

    public static func read(keys: Keys, mac: Mac) async -> [String: Any]? {
        guard let relay = mac.relay, let id = mac.mac, let socket = try? socket(relay: relay, mac: id) else { return nil }
        return await read(keys: keys, pinned: mac.key, over: socket)
    }

    /// A Mac as the phone knows it: its keys from its own record, where it's reached as it was told.
    public struct Mac: Equatable, Sendable {
        public let signing: Data, key: Data
        public var name: String?, relay: String?, mac: String?
    }

    /// The network as this phone has heard it (phase8.md's rule): the Macs it was admitted among (its roots), every
    /// op it was shown that brings a Mac in, and every removal. It keeps them all, and works out what it may do from
    /// all of them each time, so the order it hears in changes nothing. A Mac it uses is one its roots reach by signed
    /// links through Macs no kept removal names: a removed Mac can stop it using others, never leave it one of its own.
    public struct Network: Codable, Sendable {
        public let me: Data
        public private(set) var roots: Set<Data> = []
        var ops: Set<[Data]> = [], removals: Set<[Data]> = []
        /// What it was told of each Mac: names and where it's reached, never what it takes a Mac by.
        var told: [Data: Told] = [:]
        struct Told: Codable, Sendable { var name: String?, relay: String?, mac: String? }

        public init(me: Data) { self.me = me }

        /// The admission's answer: the Macs it names are the roots.
        public mutating func admitted(_ event: [String: Any]) {
            roots = Set((event["members"] as? [[String: Any]] ?? []).compactMap { ($0["machine"] as? String).flatMap(Data.init(hex:)) })
            hear(event)
        }

        /// A network or removed event, as a Mac says it on each link. From a Mac it only reads, its ops and removals
        /// only: never where the others are reached.
        public mutating func hear(_ event: [String: Any], reading: Bool = false) {
            for member in reading ? [] : event["members"] as? [[String: Any]] ?? [] {
                guard let signing = (member["machine"] as? String).flatMap(Data.init(hex:)) else { continue }
                told[signing] = Told(name: member["name"] as? String, relay: member["relay"] as? String, mac: member["mac"] as? String)
            }
            let signed = { (list: Any?) in
                (list as? [[String: Any]] ?? []).compactMap { item -> [Data]? in
                    guard let op = (item["op"] as? String).flatMap({ Data(base64Encoded: $0) }),
                        let id = (item["id"] as? String).flatMap({ Data(base64Encoded: $0) }), id.count == 32
                    else { return nil }
                    return [op, id]
                }
            }
            ops.formUnion(signed(event["ops"]))
            removals.formUnion(signed(event["removals"]))
        }

        /// Each Mac's X25519 key from its own records (a Mac with two different ones has none), and the links.
        func macs() -> (keys: [Data: Data?], links: [(Data, Data)]) {
            var keys: [Data: Data?] = [:], links: [(Data, Data)] = []
            for item in ops {
                guard let found = introduction(item[0], id: item[1]) else { continue }
                let (mac, link) = found
                if let mac {
                    if let had = keys[mac.signing] {
                        if had != mac.noise { keys[mac.signing] = .some(nil) }
                    } else {
                        keys[mac.signing] = .some(mac.noise)
                    }
                }
                if let link { links.append(link) }
            }
            return (keys, links)
        }

        func reach(_ links: [(Data, Data)], skipping skip: Set<Data>) -> Set<Data> {
            var reached = roots.subtracting(skip)
            while true {
                let more = links.flatMap { [($0.0, $0.1), ($0.1, $0.0)] }
                    .filter { reached.contains($0.0) && !reached.contains($0.1) && !skip.contains($0.1) }.map(\.1)
                if more.isEmpty { return reached }
                reached.formUnion(more)
            }
        }

        /// The removals it keeps: each signed, under the id it came with, by a Mac its roots reach. Author, target.
        var claims: [(Data, Data)] {
            let linked = reach(macs().links, skipping: [])
            return removals.compactMap { claim($0[0], id: $0[1]) }.filter { linked.contains($0.0) }
        }

        func shown(_ signings: Set<Data>) -> [Mac] {
            let keys = macs().keys
            return signings.compactMap { signing in
                guard let key = keys[signing] ?? nil else { return nil }
                let told = told[signing]
                return Mac(signing: signing, key: key, name: told?.name, relay: told?.relay, mac: told?.mac)
            }.sorted { $0.key.base64EncodedString() < $1.key.base64EncodedString() }
        }

        /// The Macs it may dial and use.
        public var usable: [Mac] { shown(reach(macs().links, skipping: Set(claims.map(\.1)))) }

        /// The Macs it may still dial only to read their network, then close, never a word to one: those a kept
        /// removal names, of the Macs its roots reach.
        public var readable: [Mac] { shown(reach(macs().links, skipping: []).intersection(claims.map(\.1))) }

        /// Whether it's no longer in the network (a kept removal names it, or no Mac is left to use) and needs adding
        /// again.
        public var out: Bool { usable.isEmpty || claims.contains { $0.1 == me } }

        /// Whether a kept removal names the Mac whose mesh key is `key`.
        func claimed(_ key: Data) -> Bool {
            let keys = macs().keys
            return claims.contains { (keys[$0.1] ?? nil) == key }
        }
    }

    /// What a phone keeps of its network across launches (in its Keychain group): its keys, the network as heard, and
    /// the Mac it last used.
    public struct Kept: Codable, Sendable {
        let signing: Data, noise: Data
        public var network: Network
        /// The Mac it was last linked to, by signing key: dialed first.
        public var linked: Data?
        /// The mesh key of the Mac whose code it scanned, the one its old pairing reaches.
        public var scanned: Data?

        public init(keys: Keys = .init()) {
            signing = keys.signing.rawRepresentation
            noise = keys.noise.rawRepresentation
            network = Network(me: keys.signing.publicKey.rawRepresentation)
        }

        public var keys: Keys? {
            guard let signing = try? Curve25519.Signing.PrivateKey(rawRepresentation: signing),
                let noise = try? Curve25519.KeyAgreement.PrivateKey(rawRepresentation: noise)
            else { return nil }
            return Keys(signing: signing, noise: noise)
        }

        /// The Macs to dial, as the phone may use them: the one last used first, each where it's reached.
        public var dials: [Mac] {
            let reached = network.usable.filter { $0.relay != nil && $0.mac != nil }
            return reached.filter { $0.signing == linked } + reached.filter { $0.signing != linked }
        }

        /// Once linked: every other Mac to hear, those it may use, then those it may only read.
        public var hears: [Mac] { network.usable.filter { $0.signing != linked } + network.readable }

        /// How a Mac's word is taken now: false, used (names and reach too); true, only read (its removals); nil, not
        /// at all. Asked again before each Mac, as a claim heard from one changes what the next may say.
        public func reading(_ signing: Data) -> Bool? {
            if network.usable.contains(where: { $0.signing == signing }) { return false }
            return network.readable.contains { $0.signing == signing } ? true : nil
        }

        /// Whether the Mac it is linked to may still be used: once a claim names it, the link closes.
        public var linkUsable: Bool { linked.map { reading($0) == false } ?? false }

        /// Whether its old pairing may still be used: never once a kept removal names the Mac it reaches, as a claimed
        /// Mac gets nothing from the phone.
        public var oldPairing: Bool { scanned.map { !network.claimed($0) } ?? true }
    }

    private enum Dialed<Target: Sendable, Answer: Sendable>: Sendable { case answered(Target, Answer), failed, timeUp }

    /// The first of `macs` to answer within `seconds` that `takes` accepts, all dialed side by side; every other
    /// answer, refused or late, goes to `drop`. Nil when none did in time. A network's Macs, or a browser's machines.
    public static func first<Target: Sendable, Answer: Sendable>(
        of macs: [Target], within seconds: Double, dial: @escaping @Sendable (Target) async -> Answer?,
        takes: (Target, Answer) -> Bool, drop: @escaping @Sendable (Answer) -> Void,
        isolation: isolated (any Actor)? = #isolation
    ) async -> (Target, Answer)? {
        await withTaskGroup(of: Dialed<Target, Answer>.self) { group in
            for mac in macs { group.addTask { await dial(mac).map { .answered(mac, $0) } ?? .failed } }
            group.addTask {
                try? await Task.sleep(for: .seconds(seconds)); return .timeUp
            }
            var taken: (Target, Answer)?, late = false
            for await dialed in group {
                switch dialed {
                case .answered(let mac, let answer) where taken == nil && !late && takes(mac, answer):
                    taken = (mac, answer)
                    group.cancelAll()
                case .answered(_, let answer): drop(answer)
                case .timeUp:
                    late = true
                    group.cancelAll()
                case .failed: break
                }
            }
            return taken
        }
    }

    static func key(_ op: Data, at: Int) -> Data? { op.count >= at + 32 ? op.subdata(in: at..<at + 32) : nil }

    /// Where a list of parents (a big-endian u16 count, then 32 bytes each) that starts at `at` ends.
    static func afterParents(_ op: Data, at: Int) -> Int? {
        op.count >= at + 2 ? at + 2 + 32 * (Int(op[at]) << 8 | Int(op[at + 1])) : nil
    }

    static func checks(_ by: Data, _ id: Data, _ body: Data, _ signature: Data) -> Bool {
        (try? Curve25519.Signing.PublicKey(rawRepresentation: by))?.isValidSignature(signature, for: signed("zero mesh op", id, body))
            ?? false
    }

    /// An op that brings a Mac in, as zerod's log writes it, checked with no log under the `id` it came with: the Mac
    /// whose own record it carries, and the link between two Macs it makes, once its signatures check. A genesis:
    /// `[1, 0]`, a nonce, the record (no link). An admission: `[1, 1]`, parents, the author, the record, a handshake
    /// hash, the author's signature (author to admitted). A join: `[1, 2]`, the taker's parents, the giver's, the
    /// taker, the giver, a handshake hash, both signatures (the two).
    static func introduction(_ op: Data, id: Data) -> (Member?, (Data, Data)?)? {
        let op = Data(op)
        guard op.count > 2, op[0] == 1 else { return nil }
        switch op[1] {
        case 0:
            guard op.count == 34 + record + 64 else { return nil }
            return (open(op.subdata(in: 34..<34 + record), in: id).flatMap { $0.phone ? nil : $0 }, nil)
        case 1:
            guard let at = afterParents(op, at: 2), let author = key(op, at: at) else { return nil }
            let body = at + 32 + record + 32
            guard op.count == body + 64, checks(author, id, op.prefix(body), op.suffix(64)),
                let mac = open(op.subdata(in: at + 32..<at + 32 + record), in: id), !mac.phone
            else { return nil }
            return (mac, (author, mac.signing))
        case 2:
            guard let one = afterParents(op, at: 2), let at = afterParents(op, at: one),
                let taker = key(op, at: at), let giver = key(op, at: at + 32)
            else { return nil }
            let body = at + 96
            guard op.count == body + 128, checks(taker, id, op.prefix(body), op.subdata(in: body..<body + 64)),
                checks(giver, id, op.prefix(body), op.suffix(64))
            else { return nil }
            return (nil, (taker, giver))
        default: return nil
        }
    }

    /// A Remove op (`[1, 3]`, the parents, the author, the target; the author's signature under `id`): its author and
    /// target, once it checks.
    static func claim(_ op: Data, id: Data) -> (Data, Data)? {
        let op = Data(op)
        guard op.count > 2, op[0] == 1, op[1] == 3, let at = afterParents(op, at: 2),
            let author = key(op, at: at), let target = key(op, at: at + 32), op.count == at + 128,
            checks(author, id, op.prefix(at + 64), op.suffix(64))
        else { return nil }
        return (author, target)
    }
}

fileprivate extension Data {
    init?(hex: String) {
        guard hex.count % 2 == 0 else { return nil }
        var bytes = [UInt8](), at = hex.startIndex
        while at < hex.endIndex {
            let next = hex.index(at, offsetBy: 2)
            guard let byte = UInt8(hex[at..<next], radix: 16) else { return nil }
            bytes.append(byte)
            at = next
        }
        self.init(bytes)
    }
}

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

    public enum Refused: Error { case notTheMac }

    /// A Mac as the phone knows it: its keys from its own record, where it's reached as it was told.
    public struct Mac: Equatable {
        public let signing: Data, key: Data
        public var name: String?, relay: String?, mac: String?
    }

    /// The network as this phone has heard it (phase8.md's rule): the Macs it was admitted among (its roots), every
    /// op it was shown that brings a Mac in, and every removal. It keeps them all, and works out what it may do from
    /// all of them each time, so the order it hears in changes nothing. A Mac it uses is one its roots reach by signed
    /// links through Macs no kept removal names: a removed Mac can stop it using others, never leave it one of its own.
    public struct Network {
        public let me: Data
        public private(set) var roots: Set<Data> = []
        var ops: Set<[Data]> = [], removals: Set<[Data]> = []
        /// What it was told of each Mac: names and where it's reached, never what it takes a Mac by.
        var told: [Data: (name: String?, relay: String?, mac: String?)] = [:]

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
                told[signing] = (member["name"] as? String, member["relay"] as? String, member["mac"] as? String)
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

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
            key.isValidSignature(record.suffix(64), for: signed("zero mesh identity", mesh, body))
        else { return nil }
        return Member(signing: signing, noise: noise, phone: record[0] == phone)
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

    /// A Mac as the phone knows it.
    public struct Mac: Equatable {
        public let signing: Data, key: Data
        public var name: String?, relay: String?, mac: String?
    }

    /// The network as this phone has heard it: every Mac it was told of, and every removal one of them signed. It
    /// keeps them all (a later word never undoes a removal) and uses only the Macs none names: a removed Mac can stop
    /// the phone using another, but never keep it for itself, as the other's removal of it is kept too.
    public struct Network {
        public let me: Data
        public private(set) var macs: [Mac] = []
        /// Each kept removal: who signed it, whom it names.
        public private(set) var claims: Set<[Data]> = []

        public init(me: Data) { self.me = me }

        /// A network or removed event, as a Mac says it on each link.
        public mutating func hear(_ event: [String: Any]) {
            for member in event["members"] as? [[String: Any]] ?? [] {
                guard let signing = (member["machine"] as? String).flatMap(Data.init(hex:)), signing.count == 32,
                    let key = (member["key"] as? String).flatMap({ Data(base64Encoded: $0) }), key.count == 32
                else { continue }
                let mac = Mac(
                    signing: signing, key: key, name: member["name"] as? String, relay: member["relay"] as? String,
                    mac: member["mac"] as? String)
                if let at = macs.firstIndex(where: { $0.signing == signing }) {
                    // Its keys never change: a word that changes them is a different Mac's.
                    if macs[at].key == key { macs[at] = mac }
                } else {
                    macs.append(mac)
                }
            }
            for removal in event["removals"] as? [[String: Any]] ?? [] {
                guard let op = (removal["op"] as? String).flatMap({ Data(base64Encoded: $0) }),
                    let id = (removal["id"] as? String).flatMap({ Data(base64Encoded: $0) }),
                    let claim = claim(op, id: id)
                else { continue }
                claims.insert(claim)
            }
        }

        /// A Remove op (zerod's log.rs: `[1, 3]`, a big-endian u16 count of parents, 32 bytes each, the author's
        /// signing key, the target's, then the author's signature under `id`): its author and target, if a Mac this
        /// phone knows signed it.
        func claim(_ op: Data, id: Data) -> [Data]? {
            let op = Data(op)
            guard op.count >= 4, op[0] == 1, op[1] == 3, id.count == 32 else { return nil }
            let parents = Int(op[2]) << 8 | Int(op[3])
            let body = 4 + parents * 32 + 64
            guard op.count == body + 64 else { return nil }
            let author = op.subdata(in: body - 64..<body - 32), target = op.subdata(in: body - 32..<body)
            guard macs.contains(where: { $0.signing == author }),
                let key = try? Curve25519.Signing.PublicKey(rawRepresentation: author),
                key.isValidSignature(op.suffix(64), for: signed("zero mesh op", id, op.prefix(body)))
            else { return nil }
            return [author, target]
        }

        /// The Macs it may dial: those no kept removal names.
        public var usable: [Mac] {
            let named = Set(claims.map { $0[1] })
            return macs.filter { !named.contains($0.signing) }
        }

        /// Whether it's no longer in the network (a removal names it, or no Mac is left to use) and needs adding
        /// again.
        public var out: Bool { usable.isEmpty || claims.contains { $0[1] == me } }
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

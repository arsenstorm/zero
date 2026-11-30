import CryptoKit
import Foundation
import Testing

/// What zerod's mesh members sign and seal, checked with CryptoKit as a phone will (crates/zerod/tests/fixtures/
/// mesh-vectors.json, written by zerod's mesh_vectors test from fixed fake keys). Each signature checks under
/// Curve25519.Signing over the context's length, the context, the mesh id and the rest; the envelope opens with
/// CryptoKit's HPKE; a flipped bit in each is refused.
private struct MeshVectors {
    let json: [String: Any]

    init() throws {
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent(
            "../../../../crates/zerod/tests/fixtures/mesh-vectors.json"
        ).standardizedFileURL
        json = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])
    }

    func bytes(_ key: String, in object: [String: Any]? = nil) throws -> Data {
        let hex = try #require((object ?? json)[key] as? String)
        return try #require(Data(hex: hex))
    }
}

private extension Data {
    init?(hex: String) {
        guard hex.count % 2 == 0 else { return nil }
        var bytes = [UInt8]()
        var at = hex.startIndex
        while at < hex.endIndex {
            let next = hex.index(at, offsetBy: 2)
            guard let byte = UInt8(hex[at..<next], radix: 16) else { return nil }
            bytes.append(byte)
            at = next
        }
        self.init(bytes)
    }

    func flipped(at index: Int) -> Data {
        var data = self
        data[data.startIndex + index] ^= 1
        return data
    }
}

/// Whether `signed` (a body, then its 64-byte signature) checks under `key` for `context` in `mesh`.
private func checks(_ signed: Data, key: Curve25519.Signing.PublicKey, context: String, mesh: Data) -> Bool {
    let body = signed.prefix(signed.count - 64), signature = signed.suffix(64)
    let name = Data(context.utf8)
    return key.isValidSignature(signature, for: Data([UInt8(name.count)]) + name + mesh + body)
}

@Test func cryptoKitChecksWhatMeshMembersSign() throws {
    let vectors = try MeshVectors()
    let signer = try Curve25519.Signing.PrivateKey(rawRepresentation: try vectors.bytes("signingSeed"))
    #expect(signer.publicKey.rawRepresentation == (try vectors.bytes("signingKey")))
    let mesh = try vectors.bytes("mesh")
    let derived = SHA256.hash(
        data: Data("zero mesh genesis".utf8) + signer.publicKey.rawRepresentation + (try vectors.bytes("genesisNonce")))
    #expect(Data(derived) == mesh, "the mesh id is the genesis id")
    let signed = try #require(vectors.json["signed"] as? [[String: Any]])
    #expect(signed.count == 4)
    for item in signed {
        let what = item["what"] as? String ?? "?"
        let context = try #require(item["context"] as? String)
        let bytes = try vectors.bytes("bytes", in: item)
        #expect(checks(bytes, key: signer.publicKey, context: context, mesh: mesh), "\(what) doesn't check")
        #expect(!checks(bytes.flipped(at: 1), key: signer.publicKey, context: context, mesh: mesh), "\(what) checks with a bit flipped")
        #expect(
            !checks(bytes.flipped(at: bytes.count - 1), key: signer.publicKey, context: context, mesh: mesh),
            "\(what)'s flipped signature checks")
        #expect(!checks(bytes, key: signer.publicKey, context: context, mesh: mesh.flipped(at: 0)), "\(what) checks in another mesh")
    }
}

@Test func cryptoKitOpensWhatAMeshMemberSeals() throws {
    let vectors = try MeshVectors()
    let envelope = try #require(vectors.json["envelope"] as? [String: Any])
    let recipient = try Curve25519.KeyAgreement.PrivateKey(rawRepresentation: try vectors.bytes("recipientSecret", in: envelope))
    #expect(recipient.publicKey.rawRepresentation == (try vectors.bytes("recipientKey", in: envelope)))
    let signed = try #require((vectors.json["signed"] as? [[String: Any]])?.first { $0["context"] as? String == "zero mesh envelope" })
    let bytes = try vectors.bytes("bytes", in: signed)
    let headerLength = try #require(envelope["headerLength"] as? Int)
    let header = bytes.prefix(headerLength)
    let sealed = bytes.dropFirst(headerLength).dropLast(64)
    let info = Data("zero mesh envelope".utf8) + (try vectors.bytes("mesh")) + header
    let open = { (sealed: Data, info: Data) throws -> Data in
        var opener = try HPKE.Recipient(
            privateKey: recipient, ciphersuite: .Curve25519_SHA256_ChachaPoly, info: info, encapsulatedKey: sealed.prefix(32))
        return try opener.open(sealed.dropFirst(32))
    }
    let value = try open(Data(sealed), info)
    #expect(String(decoding: value, as: UTF8.self) == envelope["value"] as? String)
    #expect(throws: (any Error).self, "a flipped ciphertext opens") { try open(Data(sealed).flipped(at: sealed.count - 1), info) }
    #expect(throws: (any Error).self, "another header opens it") { try open(Data(sealed), info.flipped(at: info.count - 1)) }
}

import CryptoKit
import Foundation
import Testing

@testable import ZeroCore

/// A phone in its Macs' network (build-dev/mesh/phase8.md), checked against what zerod makes: phone-vectors.json
/// (zerod's mesh_vectors test, fixed fake keys) and phone-xx.json, which this writes with ZERO_WRITE_FIXTURE=1 and
/// zerod's test reads back.
private func fixture(_ name: String) -> URL {
    URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent(
        "../../../../crates/zerod/tests/fixtures/\(name)"
    ).standardizedFileURL
}

private func vectors() throws -> [String: Any] {
    try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: fixture("phone-vectors.json"))) as? [String: Any])
}

private func b64(_ value: Any?) throws -> Data { try #require((value as? String).flatMap { Data(base64Encoded: $0) }) }

private func seed(_ byte: UInt8) -> Data { Data(repeating: byte, count: 32) }

/// A Remove op as zerod's log makes one: `author` (its signing seed) removes `target`, signed under `id`.
private func removal(by author: UInt8, of target: Data, id: Data) throws -> Data {
    let signer = try Curve25519.Signing.PrivateKey(rawRepresentation: seed(author))
    let body = Data([1, 3, 0, 1]) + seed(9) + signer.publicKey.rawRepresentation + target
    return body + (try signer.signature(for: MeshPhone.signed("zero mesh op", id, body)))
}

private let me = seed(42)

@Test func aPhoneOpensItsMacsRecordsAndKeepsOnlyTheRemovalsTheySigned() throws {
    let vectors = try vectors(), mesh = try b64(vectors["mesh"])
    let network = try #require(vectors["network"] as? [String: Any])
    for member in try #require(network["members"] as? [[String: Any]]) {
        let record = try b64(member["record"])
        let opened = try #require(MeshPhone.open(record, in: mesh))
        let key = try b64(member["key"])
        #expect(!opened.phone && opened.noise == key)
        var bad = record
        bad[40] ^= 1
        #expect(MeshPhone.open(bad, in: mesh) == nil)
        #expect(MeshPhone.open(record, in: seed(6)) == nil, "a record of another network")
    }
    var phone = MeshPhone.Network(me: me)
    phone.hear(network)
    // a's removal of m and m's of a are both kept; the stranger's, the flipped one and the other network's aren't.
    #expect(phone.claims.count == 2)
    let usable = try #require(vectors["usable"] as? [String]).map { try b64($0) }
    #expect(phone.usable.map(\.key) == usable)
    #expect(!phone.out)
    // A later word without them undoes neither.
    phone.hear(["event": "network", "members": network["members"]!, "removals": []])
    #expect(phone.usable.count == 1)
}

@Test func aPhoneWithNoMacLeftNeedsAddingAgain() throws {
    let vectors = try vectors(), mesh = try b64(vectors["mesh"])
    let network = try #require(vectors["network"] as? [String: Any])
    var phone = MeshPhone.Network(me: me)
    phone.hear(network)
    let c = try #require(phone.usable.first)
    phone.hear([
        "event": "network",
        "removals": [
            [
                "op": try removal(by: 1, of: c.signing, id: mesh).base64EncodedString(),
                "id": mesh.base64EncodedString(),
            ]
        ],
    ])
    #expect(phone.usable.isEmpty && phone.out)
}

@Test func aPhoneToldOfItsOwnRemovalIsOut() throws {
    let vectors = try vectors(), mesh = try b64(vectors["mesh"])
    var phone = MeshPhone.Network(me: me)
    phone.hear(try #require(vectors["network"] as? [String: Any]))
    let unsigned = Data([1, 3, 0, 0]) + seed(1) + me + Data(count: 64)
    phone.hear(["event": "removed", "removals": [["op": unsigned.base64EncodedString(), "id": mesh.base64EncodedString()]]])
    #expect(!phone.out, "never on an unsigned word")
    let signed = try removal(by: 5, of: me, id: mesh)
    phone.hear(["event": "removed", "removals": [["op": signed.base64EncodedString(), "id": mesh.base64EncodedString()]]])
    #expect(phone.out && !phone.usable.isEmpty)
}

@Test func aPhonesInviteCarriesTheMeshKeyAndCodeOldAppsIgnore() throws {
    let old = Tunnel.Invite(relay: "wss://relay.example", mac: "m1", key: seed(1), code: "111111")
    let new = Tunnel.Invite(relay: old.relay, mac: old.mac, key: old.key, code: old.code, meshKey: seed(2), meshCode: "222222")
    #expect(Tunnel.Invite(link: new.link) == new)
    #expect(Tunnel.Invite(link: old.link) == old)
    #expect(new.link.hasPrefix(old.link + "&"), "the four items first, as an older app reads them")
    #expect(Tunnel.Invite(link: old.link + "&mk=" + seed(2).base64EncodedString())?.meshKey == nil, "a key with no code")
}

/// The admission with fixed keys, the Mac's side played by Noise.Handshake here, zerod's replayed by its test.
@Test func aPhonesAdmissionIsWhatZerodReads() throws {
    let vectors = try vectors(), mesh = try b64(vectors["mesh"])
    let members = try #require((vectors["network"] as? [String: Any])?["members"] as? [[String: Any]])
    let c = members[2], macRecord = try b64(c["record"])
    let keys = MeshPhone.Keys(
        signing: try .init(rawRepresentation: seed(11)), noise: try .init(rawRepresentation: seed(12)))
    let file = fixture("phone-xx.json")
    let writing = ProcessInfo.processInfo.environment["ZERO_WRITE_FIXTURE"] == "1"
    // CryptoKit's signatures are randomized: the kept record is used again, so the messages come out the same.
    let record =
        writing
        ? try keys.record(in: mesh)
        : try b64((try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])?["record"])
    #expect(
        MeshPhone.open(record, in: mesh)
            == .init(
                signing: keys.signing.publicKey.rawRepresentation,
                noise: keys.noise.publicKey.rawRepresentation, phone: true))

    let macKey = try Curve25519.KeyAgreement.PrivateKey(rawRepresentation: seed(6)), macEphemeral = seed(14)
    var admission = MeshPhone.Admission(keys: keys, pinned: try b64(c["key"]), ephemeral: try .init(rawRepresentation: seed(13)))
    var mac = Noise.Handshake(
        initiator: false, key: macKey, prologue: MeshPhone.admit,
        ephemeral: try .init(rawRepresentation: macEphemeral))
    let tunnel = try Curve25519.KeyAgreement.PrivateKey(rawRepresentation: seed(15)).publicKey.rawRepresentation
    let payloads = [MeshPhone.admit, mesh + macRecord, Data("123456".utf8) + record + tunnel + Data("iPhone".utf8)]
    let one = try admission.first()
    let first = try mac.read(one)
    #expect(first == payloads[0])
    let two = try mac.write(payloads[1])
    let id = try admission.read(two)
    #expect(id == mesh)
    let three = try admission.third(code: "123456", record: record, tunnel: tunnel, name: "iPhone")
    let third = try mac.read(three)
    #expect(third == payloads[2])
    #expect(mac.hash == admission.hash)

    // A Mac other than the pinned one is refused before the phone says anything.
    var elsewhere = MeshPhone.Admission(keys: keys, pinned: seed(3))
    var other = Noise.Handshake(initiator: false, key: macKey, prologue: MeshPhone.admit)
    _ = try other.read(try elsewhere.first())
    #expect(throws: MeshPhone.Refused.self) { try elsewhere.read(try other.write(payloads[1])) }

    let made: [String: Any] = [
        "note": "Fake keys only. The phone's record (CryptoKit) and an admission with fixed keys: written by MeshPhoneTests.",
        "mesh": mesh.base64EncodedString(), "record": record.base64EncodedString(),
        "keys": ["signing": seed(11), "noise": seed(12), "phoneEphemeral": seed(13), "mac": seed(6), "macEphemeral": macEphemeral]
            .mapValues { $0.base64EncodedString() },
        "messages": [one, two, three].map { $0.base64EncodedString() },
        "payloads": payloads.map { $0.base64EncodedString() },
        "hash": admission.hash.base64EncodedString(),
    ]
    let json = try JSONSerialization.data(withJSONObject: made, options: [.prettyPrinted, .sortedKeys]) + Data("\n".utf8)
    if writing { try json.write(to: file) }
    let kept = try Data(contentsOf: file)
    #expect(kept == json, "phone-xx.json isn't what ZeroCore makes: ZERO_WRITE_FIXTURE=1 writes it")
}

@Test func aLongNameIsCutBetweenCharacters() {
    let name = String(repeating: "é", count: 100) + "x"
    let cut = MeshPhone.Admission.cut(name)
    #expect(cut.utf8.count <= 128 && name.hasPrefix(cut) && cut.count == 64)
    #expect(MeshPhone.Admission.cut("iPhone") == "iPhone")
}

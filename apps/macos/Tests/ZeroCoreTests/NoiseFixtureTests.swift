import CryptoKit
import Foundation
import Testing
@testable import ZeroCore

/// zerod's port of the tunnel (crates/zerod/src/noise.rs) is checked against this handshake: fixed keys, the three
/// messages, a line each way after, and a note for a phone. ZERO_WRITE_FIXTURE=1 writes it; otherwise it must still be
/// what this code makes, so a change on either side fails a test.
@Test func theTunnelsFixtureIsWhatThisNoiseMakes() throws {
    let key = { (byte: UInt8) in try Curve25519.KeyAgreement.PrivateKey(rawRepresentation: Data(repeating: byte, count: 32)) }
    let (phone, phoneE, mac, macE) = (try key(1), try key(2), try key(3), try key(4))
    var initiator = Noise.Handshake(initiator: true, key: phone, ephemeral: phoneE)
    var responder = Noise.Handshake(initiator: false, key: mac, ephemeral: macE)
    let hello = Data(#"{"name":"Phone","code":"123456"}"#.utf8)
    let one = try initiator.write()
    _ = try responder.read(one)
    let two = try responder.write()
    _ = try initiator.read(two)
    let three = try initiator.write(hello)
    #expect(try responder.read(three) == hello)
    var (toMac, toPhone) = (try initiator.split(), try responder.split())
    let up = Data(#"{"op":"hello"}"#.utf8), down = Data(#"{"ok":true}"#.utf8)
    let sealedUp = try Noise.pieces(of: up, with: &toMac.send)
    let sealedDown = try Noise.pieces(of: down, with: &toPhone.send)
    let long = Data(repeating: 0x61, count: 70_000)
    let sealedLong = try Noise.pieces(of: long, with: &toMac.send)
    let note = Data("A task needs you".utf8)
    let sealedNote = try Tunnel.seal(note, from: mac, to: phone.publicKey.rawRepresentation)
    let b64 = { (data: Data) in data.base64EncodedString() }
    let fixture: [String: Any] = [
        "keys": [
            "phone": b64(phone.rawRepresentation), "phoneEphemeral": b64(phoneE.rawRepresentation),
            "mac": b64(mac.rawRepresentation), "macEphemeral": b64(macE.rawRepresentation),
        ],
        "messages": [b64(one), b64(two), b64(three)],
        "hello": String(decoding: hello, as: UTF8.self),
        "up": ["plain": String(decoding: up, as: UTF8.self), "frames": sealedUp.map(b64)],
        "down": ["plain": String(decoding: down, as: UTF8.self), "frames": sealedDown.map(b64)],
        "long": ["bytes": long.count, "frames": sealedLong.map(b64)],
        "note": ["plain": String(decoding: note, as: UTF8.self), "sealed": b64(sealedNote)],
    ]
    let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent(
        "../../../../crates/zerod/tests/fixtures/noise-xx.json"
    ).standardizedFileURL
    if ProcessInfo.processInfo.environment["ZERO_WRITE_FIXTURE"] == "1" {
        let data = try JSONSerialization.data(withJSONObject: fixture, options: [.prettyPrinted, .sortedKeys])
        try data.write(to: file)
    }
    let kept = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])
    #expect(kept["messages"] as? [String] == fixture["messages"] as? [String], "the handshake is the fixture's")
    #expect((kept["up"] as? [String: Any])?["frames"] as? [String] == sealedUp.map(b64))
    #expect((kept["long"] as? [String: Any])?["frames"] as? [String] == sealedLong.map(b64))
    // A note's nonce is fresh each time: the kept one still opens.
    let keptNote = try #require(Data(base64Encoded: (kept["note"] as? [String: Any])?["sealed"] as? String ?? ""))
    #expect(try Tunnel.open(keptNote, with: phone, from: mac.publicKey.rawRepresentation) == note)
}

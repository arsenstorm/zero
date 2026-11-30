import CryptoKit
import Foundation
import Testing

@testable import ZeroCore

/// A Mac's end of a phone's mesh conns (zerod's mesh/phone.rs) on a fake relay: the admission or the link
/// handshake answered with its mesh key, then the network line, then each line the phone sends back.
private final class MeshMac: FrameSocket, @unchecked Sendable {
    enum Kind { case admission, link }
    private let lock = NSLock()
    private var handshake: Noise.Handshake
    private var transport: Noise.Transport?
    private var joiner = Noise.Joiner()
    private var waiting: (@Sendable (Result<Data, Error>) -> Void)?
    private var queued: [Data] = []
    private let kind: Kind, network: [String: Any], mesh: Data, record: Data
    private(set) var told: Data?
    private(set) var closed = false
    private var step = 0

    init(_ kind: Kind, key: Curve25519.KeyAgreement.PrivateKey, mesh: Data, record: Data, network: [String: Any]) {
        self.kind = kind; self.mesh = mesh; self.record = record; self.network = network
        let prologue: Data = if case .link = kind { MeshPhone.link } else { MeshPhone.admit }
        handshake = Noise.Handshake(initiator: false, key: key, prologue: prologue)
    }

    func send(_ frame: Data, done: @escaping @Sendable (Error?) -> Void) {
        lock.lock()
        do {
            if var transport {
                if let line = try joiner.add(frame, with: &transport.receive) {
                    queued += try Noise.pieces(of: line, with: &transport.send)
                }
                self.transport = transport
            } else if step == 0 {
                _ = try handshake.read(frame)
                if case .link = kind { queued.append(try handshake.write()) } else { queued.append(try handshake.write(mesh + record)) }
                step = 1
            } else {
                told = try handshake.read(frame)
                var transport = try handshake.split()
                queued += try Noise.pieces(of: try JSONSerialization.data(withJSONObject: network), with: &transport.send)
                self.transport = transport
            }
        } catch { closed = true }
        let deliver = next()
        lock.unlock()
        deliver?()
        done(nil)
    }

    func receive(_ got: @escaping @Sendable (Result<Data, Error>) -> Void) {
        lock.lock()
        waiting = got
        let deliver = next()
        lock.unlock()
        deliver?()
    }

    private func next() -> (() -> Void)? {
        guard let waiting, !queued.isEmpty else { return nil }
        self.waiting = nil
        let frame = queued.removeFirst()
        return { waiting(.success(frame)) }
    }

    func hangUp() { lock.lock(); closed = true; lock.unlock() }
}

private func seed(_ byte: UInt8) -> Data { Data(repeating: byte, count: 32) }

private struct Fixture {
    let mesh: Data, mac: Curve25519.KeyAgreement.PrivateKey, record: Data, network: [String: Any]
    init() throws {
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../../crates/zerod/tests/fixtures/phone-vectors.json").standardizedFileURL
        let vectors = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])
        mesh = try #require((vectors["mesh"] as? String).flatMap { Data(base64Encoded: $0) })
        let c = try #require(vectors["macs"] as? [[String: Any]])[2]
        record = try #require((c["record"] as? String).flatMap { Data(base64Encoded: $0) })
        mac = try .init(rawRepresentation: seed(6))
        let scenarios = try #require(vectors["scenarios"] as? [[String: Any]])
        network = try #require((scenarios[1]["steps"] as? [[String: Any]])?[0]["event"] as? [String: Any])
    }
}

@Test func aPhoneIsAdmittedOverTheRelayAndToldTheNetwork() async throws {
    let f = try Fixture()
    let keys = MeshPhone.Keys()
    let mac = MeshMac(.admission, key: f.mac, mesh: f.mesh, record: f.record, network: f.network)
    let tunnel = seed(15)
    let admitted = try await MeshPhone.admit(
        keys: keys, pinned: f.mac.publicKey.rawRepresentation, code: "222222", tunnel: tunnel, name: "iPhone", over: mac)
    #expect(admitted["event"] as? String == "network")
    let told = try #require(mac.told)
    #expect(told.prefix(6) == Data("222222".utf8) && told.suffix(6 + 32) == tunnel + Data("iPhone".utf8))
    #expect(MeshPhone.open(told.dropFirst(6).prefix(129), in: f.mesh)?.phone == true, "its record, under the network's id")
    // Pinned to another Mac: refused before it says anything.
    let other = MeshMac(.admission, key: f.mac, mesh: f.mesh, record: f.record, network: f.network)
    await #expect(throws: MeshPhone.Refused.self) {
        try await MeshPhone.admit(keys: keys, pinned: seed(3), code: "222222", tunnel: tunnel, name: "iPhone", over: other)
    }
    #expect(other.told == nil)
}

@Test func aPhonesMeshLinkGivesTheNetworkFirstThenCarriesLines() throws {
    let f = try Fixture()
    let keys = MeshPhone.Keys()
    let mac = MeshMac(.link, key: f.mac, mesh: f.mesh, record: f.record, network: f.network)
    let heard = Heard()
    let lines = try TunnelLines(
        device: MeshPhone.Link(keys: keys, pinned: f.mac.publicKey.rawRepresentation), socket: mac, first: { heard.line = $0 })
    try lines.write(line: #"{"id":1,"op":"name"}"#)
    #expect(lines.readLine() == #"{"id":1,"op":"name"}"#, "the network line never reaches the reader")
    let line = try #require(heard.line)
    let network = try #require(try JSONSerialization.jsonObject(with: line) as? [String: Any])
    #expect(network["event"] as? String == "network")
    #expect(mac.told == Data(), "the link's third message says nothing")
    lines.close()
}

@Test func aMeshLinkToAMacNotPinnedIsRefused() throws {
    let f = try Fixture()
    let mac = MeshMac(.link, key: f.mac, mesh: f.mesh, record: f.record, network: f.network)
    let lines = try TunnelLines(device: MeshPhone.Link(keys: .init(), pinned: seed(3)), socket: mac)
    #expect(lines.readLine() == nil)
    #expect(mac.told == nil)
}

@Test func aReadOnlyDialHearsTheNetworkAndSaysNothing() async throws {
    let f = try Fixture()
    let mac = MeshMac(.link, key: f.mac, mesh: f.mesh, record: f.record, network: f.network)
    let network = await MeshPhone.read(keys: .init(), pinned: f.mac.publicKey.rawRepresentation, over: mac)
    #expect(network?["event"] as? String == "network")
    #expect(mac.closed && mac.told == Data())
}

@Test func aPhonesNetworkIsKeptAsItWas() throws {
    let f = try Fixture()
    var network = MeshPhone.Network(me: seed(42))
    network.admitted(f.network)
    let kept = try JSONDecoder().decode(MeshPhone.Network.self, from: JSONEncoder().encode(network))
    #expect(kept.usable == network.usable && kept.roots == network.roots && kept.out == network.out && !kept.usable.isEmpty)
}

private final class Heard: @unchecked Sendable { var line: Data? }

/// What the phone keeps across launches: its keys, the network, the Mac it last used, which it dials first; once
/// linked, every other Mac it may use or only read, to hear them all.
@Test func aPhoneKeepsItsNetworkAndDialsTheMacItLastUsedFirst() throws {
    let f = try Fixture()
    var kept = MeshPhone.Kept()
    var event = f.network
    // Where each is reached, as zerod tells it.
    event["members"] = (f.network["members"] as? [[String: Any]] ?? []).enumerated().map { at, m in
        m.merging(["relay": "wss://relay.example", "mac": "mac-\(at)", "name": "Mac \(at)"]) { $1 }
    }
    kept.network.admitted(event)
    let usable = kept.network.usable
    #expect(usable.count == 3 && kept.dials.map(\.signing) == usable.map(\.signing))
    kept.linked = usable[2].signing
    #expect(kept.dials.first == usable[2] && kept.dials.count == 3)
    #expect(kept.hears.map(\.signing) == usable.prefix(2).map(\.signing))
    let again = try JSONDecoder().decode(MeshPhone.Kept.self, from: JSONEncoder().encode(kept))
    #expect(again.dials == kept.dials && again.keys?.signing.publicKey.rawRepresentation == kept.keys?.signing.publicKey.rawRepresentation)
    #expect(again.network.me == kept.keys?.signing.publicKey.rawRepresentation)
}

/// Zerod's third scenario: three Macs, then two of them claimed by the one left (their signing keys).
private func claimedMidRound() throws -> (MeshPhone.Kept, [String: Any], [Data]) {
    let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .appendingPathComponent("../../../../crates/zerod/tests/fixtures/phone-vectors.json").standardizedFileURL
    let vectors = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])
    let scenarios = try #require(vectors["scenarios"] as? [[String: Any]])
    let steps = try #require(scenarios[2]["steps"] as? [[String: Any]])
    var kept = MeshPhone.Kept()
    kept.network.admitted(try #require(steps[0]["event"] as? [String: Any]))
    // The vectors name Macs by their mesh keys.
    let readable = try #require(steps[1]["readable"] as? [String])
    let claimed = kept.network.usable.filter { readable.contains($0.key.base64EncodedString()) }.map(\.signing)
    return (kept, try #require(steps[1]["event"] as? [String: Any]), claimed)
}

@Test func aMacClaimedMidRoundIsOnlyRead() throws {
    var (kept, claims, claimed) = try claimedMidRound()
    #expect(claimed.count == 2 && claimed.allSatisfy { kept.reading($0) == false })
    kept.network.hear(claims)
    #expect(claimed.allSatisfy { kept.reading($0) == true })
    #expect(kept.reading(seed(4)) == nil, "a Mac it never heard of: not even read")
}

@Test func theLinkedMacClaimedIsDialedNoMore() throws {
    var (kept, claims, claimed) = try claimedMidRound()
    kept.linked = claimed[0]
    #expect(kept.linkUsable)
    kept.network.hear(claims)
    #expect(!kept.linkUsable && !kept.dials.contains { $0.signing == claimed[0] })
}

@Test func theOldPairingToAClaimedMacIsUsedNoMore() throws {
    var (kept, claims, claimed) = try claimedMidRound()
    let key = { (signing: Data) in kept.network.usable.first { $0.signing == signing }?.key }
    let left = try #require(kept.network.usable.first { !claimed.contains($0.signing) })
    kept.scanned = key(claimed[0])
    #expect(kept.scanned != nil && kept.oldPairing)
    kept.network.hear(claims)
    #expect(!kept.oldPairing, "a claimed Mac gets nothing from the phone, the old way either")
    kept.scanned = left.key
    #expect(kept.oldPairing)
}

private actor Dialed {
    var dropped: [String] = []
    func drop(_ name: String) { dropped.append(name) }
}

@Test func aPhoneDialsItsMacsSideBySideAndTakesTheFirstUsable() async throws {
    let macs = ["slow", "refused", "fast"].map { MeshPhone.Mac(signing: Data($0.utf8), key: Data($0.utf8)) }
    let wait: [String: Double] = ["slow": 0.6, "refused": 0.05, "fast": 0.15]
    let dialed = Dialed()
    let started = Date()
    let first = await MeshPhone.first(
        of: macs, within: 2,
        dial: { mac in
            let name = String(decoding: mac.signing, as: UTF8.self)
            try? await Task.sleep(for: .seconds(wait[name]!))
            return name
        },
        takes: { _, name in name != "refused" },
        drop: { name in Task { await dialed.drop(name) } })
    #expect(first?.1 == "fast")
    #expect(Date().timeIntervalSince(started) < 0.5, "not waiting for the slow one")
    try await Task.sleep(for: .seconds(0.2))
    #expect(await Set(dialed.dropped) == ["refused", "slow"])
    let none = await MeshPhone.first(
        of: macs, within: 0.1,
        dial: { _ in
            try? await Task.sleep(for: .seconds(5)); return "late"
        }, takes: { _, _ in true },
        drop: { _ in })
    #expect(none == nil && Date().timeIntervalSince(started) < 1.5, "none within the budget: nil, in time")
}

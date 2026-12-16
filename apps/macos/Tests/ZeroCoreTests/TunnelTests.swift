import CryptoKit
import Foundation
import Testing
@testable import ZeroCore

/// A phone's connection through the relay, both ends in one process: the phone (Tunnel.Phone) and the Mac's side of
/// it (Tunnel.Host and its Tunnel.Link), the relay's frames passed by hand.
private struct Clock { var now = Date(timeIntervalSince1970: 1_000_000) }

/// Runs the handshake to its end; gives the Mac's link and the phone, or what refused.
private func connect(_ host: Tunnel.Host, _ phone: inout Tunnel.Phone, at now: Date) throws -> Tunnel.Link? {
    var link = host.link()
    var toMac = [try phone.start()]
    while !toMac.isEmpty {
        let frame = toMac.removeFirst()
        switch try link.receive(frame, now: now) {
        case .send(let reply): toMac = try phone.receive(reply)
        case .ready: return link
        case .refused: return nil
        case .lines: Issue.record("lines before the handshake ended")
        }
    }
    return nil
}

private func invite(_ host: Tunnel.Host, at now: Date) -> Tunnel.Invite {
    host.invite(relay: "wss://relay.example", mac: "mac-1", now: now)
}

@Test func aPhonePairsWithTheCodeAndIsKnownAfter() throws {
    let clock = Clock()
    let host = Tunnel.Host(key: .init())
    var phone = Tunnel.Phone(key: .init(), invite: invite(host, at: clock.now), name: "Arsen's iPhone")
    #expect(try connect(host, &phone, at: clock.now) != nil)
    #expect(host.devices.map(\.name) == ["Arsen's iPhone"])
    // Again, paired: no code needed (the invite's is spent).
    var again = Tunnel.Phone(key: phone.key, mac: host.publicKey, name: "Arsen's iPhone")
    #expect(try connect(host, &again, at: clock.now) != nil)
    #expect(host.devices.count == 1)
}

@Test func anUnknownPhoneWithoutACodeIsRefused() throws {
    let host = Tunnel.Host(key: .init())
    var stranger = Tunnel.Phone(key: .init(), mac: host.publicKey, name: "Someone")
    #expect(try connect(host, &stranger, at: Date()) == nil)
    #expect(host.devices.isEmpty)
}

@Test func aCodeIsGoodOnceAndForFiveMinutes() throws {
    var clock = Clock()
    let host = Tunnel.Host(key: .init())
    let code = invite(host, at: clock.now)
    var first = Tunnel.Phone(key: .init(), invite: code, name: "One")
    #expect(try connect(host, &first, at: clock.now) != nil)
    var second = Tunnel.Phone(key: .init(), invite: code, name: "Two")
    #expect(try connect(host, &second, at: clock.now) == nil, "spent")
    let late = invite(host, at: clock.now)
    clock.now += 6 * 60
    var third = Tunnel.Phone(key: .init(), invite: late, name: "Three")
    #expect(try connect(host, &third, at: clock.now) == nil, "expired")
}

@Test func aPhoneWontTalkToAMacThatIsntTheOneItScanned() throws {
    let host = Tunnel.Host(key: .init()), impostor = Tunnel.Host(key: .init())
    var phone = Tunnel.Phone(key: .init(), invite: invite(host, at: Date()), name: "Phone")
    #expect(throws: Tunnel.Failure.wrongMac) { try connect(impostor, &phone, at: Date()) }
}

@Test func aRemovedPhoneIsRefused() throws {
    let host = Tunnel.Host(key: .init())
    var phone = Tunnel.Phone(key: .init(), invite: invite(host, at: Date()), name: "Phone")
    _ = try connect(host, &phone, at: Date())
    host.remove(try #require(host.devices.first).id)
    var again = Tunnel.Phone(key: phone.key, mac: host.publicKey, name: "Phone")
    #expect(try connect(host, &again, at: Date()) == nil)
}

@Test func linesGoBothWaysOnceConnected() throws {
    let host = Tunnel.Host(key: .init())
    var phone = Tunnel.Phone(key: .init(), invite: invite(host, at: Date()), name: "Phone")
    var link = try #require(try connect(host, &phone, at: Date()))
    let request = Data(#"{"id":1,"op":"board"}"#.utf8)
    var toMac = try phone.send(request)
    var heard: [Data] = []
    for frame in toMac { if case .lines(let lines) = try link.receive(frame, now: Date()) { heard += lines } }
    #expect(heard == [request])
    toMac = try link.send(Data(#"{"id":1,"ok":true}"#.utf8))
    var back: [Data] = []
    for frame in toMac { back += try phone.lines(frame) }
    #expect(back == [Data(#"{"id":1,"ok":true}"#.utf8)])
}

@Test func whatOnlyTheMacMayDoIsAnsweredNotPassedOn() throws {
    let (pass, reply) = Tunnel.screen(Data(#"{"id":7,"op":"openTerminal","session":"x"}"#.utf8))
    #expect(pass == nil)
    let answer = try JSONSerialization.jsonObject(with: try #require(reply)) as? [String: Any]
    #expect(answer?["id"] as? Int == 7 && answer?["ok"] as? Bool == false)
    #expect(Tunnel.screen(Data(#"{"id":8,"op":"board"}"#.utf8)).pass != nil)
    // An MCP server's values are the Mac's: a phone can't set or remove one.
    #expect(Tunnel.screen(Data(#"{"id":9,"op":"saveMcpServer","server":{}}"#.utf8)).pass == nil)
}

@Test func anInviteTravelsAsALink() throws {
    let host = Tunnel.Host(key: .init())
    let sent = invite(host, at: Date())
    #expect(Tunnel.Invite(link: sent.link) == sent)
}

@Test func aNoteForAPhoneOpensOnlyThere() throws {
    let host = Tunnel.Host(key: .init())
    let phone = Curve25519.KeyAgreement.PrivateKey(), stranger = Curve25519.KeyAgreement.PrivateKey()
    let device = Tunnel.Device(name: "Phone", key: phone.publicKey.rawRepresentation, added: Date())
    let sealed = try host.seal(Data("Merge it?".utf8), for: device)
    #expect(try Tunnel.open(sealed, with: phone, from: host.publicKey) == Data("Merge it?".utf8))
    #expect(throws: (any Error).self) { try Tunnel.open(sealed, with: stranger, from: host.publicKey) }
}

@Test func paceSendsABurstAtOnceThenAtItsRate() {
    let start = Date(timeIntervalSince1970: 1_000_000)
    var pace = Tunnel.Pace(burst: 3, rate: 10, now: start)
    #expect((0..<3).map { _ in pace.next(now: start) } == [0, 0, 0])
    #expect(abs(pace.next(now: start) - 0.1) < 1e-9)
    #expect(abs(pace.next(now: start) - 0.2) < 1e-9)
    // Later, the waits served: the bucket refilled from there, never past its burst.
    let later = start.addingTimeInterval(10)
    #expect((0..<3).map { _ in pace.next(now: later) } == [0, 0, 0])
    #expect(pace.next(now: later) > 0)
}

@Test func aPhonePairedWithACodeGetsItsLevelOnce() throws {
    let host = Tunnel.Host(key: .init())
    let now = Date()
    var phone = Tunnel.Phone(
        key: .init(), invite: host.invite(relay: "wss://relay.example", mac: "mac-1", level: .watch, now: now), name: "Phone")
    #expect(try connect(host, &phone, at: now)?.paired == .watch)
    // Known after: its level is zerod's now, not the code's.
    var again = Tunnel.Phone(key: phone.key, mac: host.publicKey, name: "Phone")
    #expect(try connect(host, &again, at: now)?.paired == nil)
}

@Test func theAppAnswersADeviceOnlyWhatItsLevelAllows() {
    #expect(DeviceOps.allows(.watch, "name"))
    #expect(!DeviceOps.allows(.watch, "upload"))
    #expect(DeviceOps.allows(.work, "uploadPart"))
    #expect(!DeviceOps.allows(.work, "mcpServers"))
    #expect(DeviceOps.allows(.owner, "mcpServers"))
    // zerod not knowing the device, or an op the table lacks: refused.
    #expect(!DeviceOps.allows(nil, "name"))
    #expect(!DeviceOps.allows(.owner, "somethingNew"))
}

@Test func zerodsDevicesDecode() throws {
    let line = #"[{"key":"a2V5","name":"Phone","kind":"phone","level":"owner","addedAt":1700000000}]"#
    let devices = try JSONDecoder().decode([PairedDevice].self, from: Data(line.utf8))
    #expect(devices == [PairedDevice(key: "a2V5", name: "Phone", kind: .phone, level: .owner)])
    #expect(DeviceLevel.watch < .work && DeviceLevel.work < .owner)
}

@Test func aMacSaysItsKindAndAPhoneFromBeforeKindsIsAPhone() throws {
    let clock = Clock()
    let host = Tunnel.Host(key: .init())
    var mac = Tunnel.Phone(key: .init(), invite: invite(host, at: clock.now), name: "M1", kind: .mac)
    #expect(try connect(host, &mac, at: clock.now)?.kind == .mac)
    // An iPhone build from before kinds says none: a phone.
    var phone = Tunnel.Phone(key: .init(), invite: invite(host, at: clock.now), name: "iPhone")
    #expect(try connect(host, &phone, at: clock.now)?.kind == .phone)
    let old = try JSONDecoder().decode(Tunnel.Hello.self, from: Data(#"{"name":"iPhone","code":"123456"}"#.utf8))
    #expect(old.kind == nil)
}

@Test func aMacJoinsWithAnotherMacsPairLink() throws {
    let host = Tunnel.Host(key: .init())
    let link = host.invite(relay: "wss://relay.example", mac: "mac-1", level: .owner).link
    let invite = try #require(Tunnel.Invite(link: link))
    #expect(invite.mac == "mac-1" && invite.key == host.publicKey && invite.relay == "wss://relay.example")
}

@Test func theAgentsAreThisMacsUnlessAJoinedMacIsPicked() {
    let m1 = JoinedMac(relay: "wss://r", mac: "a", key: Data([1]), name: "Studio")
    #expect(Joined.host(agents: nil, among: [m1]) == nil)
    #expect(Joined.host(agents: "a", among: [m1]) == m1)
    // Picked, then left: this Mac's again.
    #expect(Joined.host(agents: "a", among: []) == nil)
}

/// The relay and the Mac in one: frames from TunnelLines go to a Tunnel.Link, which answers the handshake and sends
/// each line back.
private final class EchoRelay: FrameSocket, @unchecked Sendable {
    private let lock = NSLock()
    private var link: Tunnel.Link
    private var waiting: (@Sendable (Result<Data, Error>) -> Void)?
    private var queued: [Data] = []
    private(set) var kind: DeviceKind?

    init(_ host: Tunnel.Host) { link = host.link() }

    func send(_ frame: Data, done: @escaping @Sendable (Error?) -> Void) {
        lock.lock()
        switch try? link.receive(frame) {
        case .send(let reply): queued.append(reply)
        case .ready: kind = link.kind
        case .lines(let lines): for line in lines { queued += (try? link.send(line)) ?? [] }
        default: break
        }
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

    func hangUp() {}
}

@Test func tunnelLinesPairAMacAndCarryItsLines() throws {
    let host = Tunnel.Host(key: .init())
    let relay = EchoRelay(host)
    // Its code good from now: the relay's link takes frames at the real time.
    let device = Tunnel.Phone(key: .init(), invite: host.invite(relay: "wss://relay.example", mac: "mac-1"), name: "M1", kind: .mac)
    let lines = try TunnelLines(device: device, socket: relay)
    // Written before the handshake is done: sent once it is.
    try lines.write(line: #"{"id":1,"op":"name"}"#)
    #expect(lines.readLine() == #"{"id":1,"op":"name"}"#)
    #expect(relay.kind == .mac)
    #expect(host.devices.map(\.name) == ["M1"])
    lines.close()
    #expect(lines.readLine() == nil)
}

/// The iPhone app's own key as a browser: its probe's answer goes to `first` (the side-by-side dial), the rest to the
/// reader (ZerodLink).
@Test func aBrowsersFirstLineGoesToFirstAndTheRestToTheReader() throws {
    let host = Tunnel.Host(key: .init())
    let relay = EchoRelay(host)
    let device = Tunnel.Phone(
        key: .init(), invite: host.invite(relay: "wss://relay.example", mac: "mac-1"), name: "Zero for iPhone", kind: .browser)
    let firsts = Firsts()
    let lines = try TunnelLines(device: device, socket: relay, first: { firsts.add($0) })
    try lines.write(line: Tunnel.probe)
    try lines.write(line: #"{"id":1,"op":"board"}"#)
    #expect(lines.readLine() == #"{"id":1,"op":"board"}"#)
    #expect(firsts.all == [Data(Tunnel.probe.utf8)])
    #expect(relay.kind == .browser)
    lines.close()
}

private final class Firsts: @unchecked Sendable {
    private let lock = NSLock()
    private var kept: [Data] = []
    func add(_ line: Data) { lock.lock(); kept.append(line); lock.unlock() }
    var all: [Data] { lock.lock(); defer { lock.unlock() }; return kept }
}

/// A task's own folder is in ~/Zero of the Mac it runs on: a joined Mac's home as it said, none until it has.
@Test func aTaskFolderIsInTheAgentsMacsZeroFolder() {
    #expect(Projects.isTaskFolder("/Users/studio/Zero/fix-login", home: "/Users/studio"))
    #expect(!Projects.isTaskFolder("/Users/me/Zero/fix-login", home: "/Users/studio"))
    #expect(!Projects.isTaskFolder("/Users/studio/Zero/fix-login/src", home: "/Users/studio"))
    #expect(!Projects.isTaskFolder("/Users/studio/Zero/fix-login", home: nil))
    #expect(
        Joined.Home(["home": "/Users/studio", "zero": "/Users/studio/.zero"])
            == Joined.Home(home: "/Users/studio", zero: "/Users/studio/.zero"))
    // An older Mac's Zero answers no such thing.
    #expect(Joined.Home(nil) == nil)
}

@Test func aPushFromAClaimedMacShowsOneFixedLineAndNothingOfItsOwn() throws {
    let phone = Curve25519.KeyAgreement.PrivateKey(), mac = Curve25519.KeyAgreement.PrivateKey()
    let note = try JSONEncoder().encode([
        "title": "Merge it?", "body": "PR 12", "ask": "a1", "kind": "choice", "options": #"["Yes","No"]"#,
    ])
    let sealed = try Tunnel.seal(note, from: mac, to: phone.publicKey.rawRepresentation)
    let shown = Tunnel.shown(sealed, with: phone, from: mac.publicKey.rawRepresentation, claimed: false)
    #expect(shown.title == "Merge it?" && shown.body == "PR 12" && shown.ask?.options == ["Yes", "No"] && shown.opens)
    let barred = Tunnel.shown(sealed, with: phone, from: mac.publicKey.rawRepresentation, claimed: true)
    #expect(barred == Tunnel.Shown(title: "Zero: open the app", body: "", ask: nil, opens: false))
    let unopened = Tunnel.shown(Data("not sealed".utf8), with: phone, from: mac.publicKey.rawRepresentation, claimed: false)
    #expect(unopened.title == nil && unopened.ask == nil && unopened.opens, "the push's own words stay, as today")
}

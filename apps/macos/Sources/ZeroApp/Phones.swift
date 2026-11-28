import AVFoundation
import AppKit
import CoreImage.CIFilterBuiltins
import CryptoKit
import SwiftUI
import UniformTypeIdentifiers
import UserNotifications
import ZeroCore

/// Zero's phones: the Mac's end of the tunnel (ZeroCore's Tunnel). It keeps a WebSocket to the user's relay and, for
/// each phone that connects through it, runs the handshake and then passes lines between the phone and a socket of
/// its own to zerod, bound to that device (`asDevice`) so zerod gives it only its level. The Mac's key and its relay
/// token live in the Keychain (through the `security` tool, so no build of Zero has to ask for the password); the paired
/// phones (names and public keys) in the app's defaults, their levels in zerod's vault (devices.rs).
@MainActor @Observable final class Phones {
    static let shared = Phones()

    /// `closed`: the relay said it's closed for good (its CLOSED message): not tried again until its address changes.
    /// `limited`: connected, but the relay passes nothing for now (its day's bytes for this Mac are used): its words.
    enum Status: Equatable { case off, connecting, connected, failed(String), closed(String), limited(String) }
    private(set) var status = Status.off
    private(set) var devices: [Tunnel.Device] = []
    /// zerod's devices, by key: their kinds and levels, the only levels there are. One zerod lacks has none, and is
    /// refused.
    private(set) var known: [String: PairedDevice] = [:] {
        didSet { let levels = known.mapValues(\.level); wire.queue.async { [wire] in wire.levels = levels } }
    }
    /// The QR code's invite while Add a phone is showing.
    var invite: Tunnel.Invite?

    /// Zero's own relay, used until the user sets theirs. It can close (relay.js's CLOSED): then Zero says so and stops.
    static let hosted = "wss://relay.withzero.dev"

    /// The relay in use: the user's, else Zero's hosted one. Emptied, phones are off.
    var relay: String {
        get { UserDefaults.standard.string(forKey: "relay") ?? Self.hosted }
        set { UserDefaults.standard.set(newValue, forKey: "relay"); reconnect() }
    }

    func useHostedRelay() { UserDefaults.standard.removeObject(forKey: "relay"); reconnect() }

    @ObservationIgnored private let wire: Wire
    @ObservationIgnored private let mac: String
    @ObservationIgnored private let token: String
    @ObservationIgnored private var socket: URLSessionWebSocketTask? {
        didSet { let task = socket; wire.queue.async { [wire] in wire.socket = task } }
    }
    @ObservationIgnored private var retry = 1.0
    /// When the relay last answered: a socket gone dead (the Mac slept, its network changed) says nothing, and the relay
    /// keeps handing it phones it never hears.
    @ObservationIgnored private var heardAt = Date()
    /// The notifications on the phones, by task (or ask): kept across launches, so one sent before Zero restarted is
    /// still taken off when it's seen or moves on.
    @ObservationIgnored private var pushed = Set(UserDefaults.standard.stringArray(forKey: "phonesPushed") ?? []) {
        didSet { UserDefaults.standard.set(Array(pushed), forKey: "phonesPushed") }
    }

    private init() {
        // Through macOS's `security` tool (ZeroCore's Keychain), so a rebuilt Zero reads them without the password.
        let key =
            Keychain.loadString(service: "Zero tunnel", account: "key").flatMap { Data(base64Encoded: $0) }
            .flatMap { try? Curve25519.KeyAgreement.PrivateKey(rawRepresentation: $0) }
            ?? {
                let fresh = Curve25519.KeyAgreement.PrivateKey()
                Keychain.saveString(fresh.rawRepresentation.base64EncodedString(), service: "Zero tunnel", account: "key")
                return fresh
            }()
        let kept = Keychain.loadString(service: "Zero tunnel", account: "token")
        token =
            kept
            ?? {
                let fresh = Self.random(32)
                Keychain.saveString(fresh, service: "Zero tunnel", account: "token")
                return fresh
            }()
        // A new token is a new Mac to the relay, which takes only the first token it saw for an id.
        if kept == nil { UserDefaults.standard.removeObject(forKey: "tunnel.mac") }
        mac =
            UserDefaults.standard.string(forKey: "tunnel.mac")
            ?? {
                let fresh = Self.random(16)
                UserDefaults.standard.set(fresh, forKey: "tunnel.mac")
                return fresh
            }()
        let paired =
            UserDefaults.standard.data(forKey: "tunnel.devices").flatMap { try? JSONDecoder().decode([Tunnel.Device].self, from: $0) } ?? []
        wire = Wire(host: Tunnel.Host(key: key, devices: paired))
        devices = paired
        wire.host.onChange = { [weak self] devices in
            UserDefaults.standard.set(try? JSONEncoder().encode(devices), forKey: "tunnel.devices")
            Task { @MainActor in
                self?.devices = devices
                self?.register()
            }
        }
    }

    /// Letters and digits, URL-safe: the Mac's id and its relay token.
    static func random(_ bytes: Int) -> String {
        Data((0..<bytes).map { _ in UInt8.random(in: 0...255) }).base64EncodedString()
            .replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "=", with: "")
    }

    /// Started once zerod's devices are known (`sync`): a phone reaching the Mac before then would be refused.
    func start() {
        wanted = true
        guard synced else { return }
        if !relay.isEmpty { connect() }
        watchWake()
    }
    @ObservationIgnored private var wanted = false
    @ObservationIgnored private var synced = false
    @ObservationIgnored private var link: ZerodLink?

    /// The app's link to zerod, each time it connects: the devices read from it.
    func linked(_ link: ZerodLink) {
        self.link = link
        Task { await sync() }
    }

    /// zerod's devices read again. The first time since launch, the phones paired before devices had levels are
    /// offered to zerod as owner (what they could do until now): zerod takes them once ever (adoptDevices) and never
    /// again, so a level lowered later stays, and a device missing there isn't added back. Only a code saves one after.
    func sync() async {
        guard let link else { return }
        do {
            if !synced {
                let paired = devices.map { PairedDevice(key: $0.keyText, name: $0.name, kind: .phone, level: .owner) }
                if try await link.adoptDevices(paired) { Log.write("phones: zerod took the \(paired.count) paired phones as owner") }
            }
            let list = try await link.devices()
            known = Dictionary(list.map { ($0.key, $0) }, uniquingKeysWith: { a, _ in a })
        } catch {
            Log.write("phones: couldn't read zerod's devices, \(error)")
            return
        }
        if !synced {
            synced = true
            if wanted { start() }
        }
    }

    /// A device's level, set on zerod.
    func setLevel(_ level: DeviceLevel, of device: Tunnel.Device) {
        guard var paired = known[device.keyText], paired.level != level else { return }
        paired.level = level
        Task {
            do { try await link?.saveDevice(paired) } catch { Log.write("phones: couldn't set \(device.name)'s level, \(error)") }
            await sync()
        }
    }

    /// Back from sleep: the relay's socket checked at once. Asleep, it may have died without saying so, and the ping
    /// every 20 s took up to a minute to notice, the phones told the Mac isn't connected meanwhile.
    @ObservationIgnored private var wakeWatch: Any?
    private func watchWake() {
        guard wakeWatch == nil else { return }
        wakeWatch = NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didWakeNotification, object: nil, queue: .main) {
            [weak self] _ in
            MainActor.assumeIsolated { self?.check() }
        }
    }

    /// A ping now: no answer in 5 s and the socket is dropped, which connects again (at once: the wait starts over).
    private func check() {
        guard !relay.isEmpty else { return }
        retry = 1
        // Off the relay already (waiting to try again): now. The wait's own try sees a newer socket and stands down.
        let off: Bool = { if case .failed = status { true } else { false } }()
        guard let task = socket, !off else { connect(); return }
        let asked = Date.now
        task.sendPing { [weak self] error in Task { @MainActor in if error == nil, task === self?.socket { self?.heardAt = .now } } }
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(5))
            guard let self, task === self.socket, self.heardAt < asked else { return }
            Log.write("phones: the relay didn't answer after sleep")
            task.cancel(with: .goingAway, reason: nil)
        }
    }

    /// A code for a device to pair with, the device getting `level`.
    func addDevice(level: DeviceLevel) {
        let (relay, mac) = (relay, mac)
        wire.queue.async { [wire] in
            let invite = wire.host.invite(relay: relay, mac: mac, level: level)
            DispatchQueue.main.async { MainActor.assumeIsolated { Phones.shared.invite = invite } }
        }
    }

    /// The MCP servers, for a phone to list: each one's name, how it runs and where, never its values.
    var mcpServers: (() async -> [[String: Any]])?

    /// Where pushes go: the relay in use, which sends them to Apple for its Macs' phones (none set: the Mac's own key).
    private var pushVia: APNs.Via? {
        relay.isEmpty ? nil : URL(string: Self.https(relay) + "/push/" + mac).map { APNs.Via(url: $0, token: token) }
    }

    /// The phones' push tokens, told the relay: the only ones it sends this Mac's pushes to.
    private func register() {
        guard let text = try? String(data: JSONEncoder().encode(["push": devices.compactMap(\.push)]), encoding: .utf8) else { return }
        socket?.send(.string(text)) { _ in }
    }

    /// A task's notification on every phone that takes them: its words sealed for each, so Apple carries only a
    /// generic line. One per task (its collapse id), replaced by the next.
    /// `ask`: the ask it's about, while it waits on the user: its options become the notification's buttons.
    func push(_ alert: TaskAlert, sound: String, ask: Ask? = nil) {
        for device in devices {
            guard let token = device.push, let note = try? JSONEncoder().encode(TaskAlerts.note(alert, ask: ask)),
                // Off the wire's queue: sealing reads only the Mac's key, which never changes.
                let sealed = try? wire.host.seal(note, for: device)
            else { continue }
            // content-available: the phone's app woken a moment too, to tell the watch (its complications).
            var aps: [String: Any] = ["alert": ["title": "Zero", "body": "A task has news"], "mutable-content": 1, "content-available": 1]
            if !sound.isEmpty { aps["sound"] = sound + ".aiff" }
            APNs.send(["aps": aps, "zero": sealed.base64EncodedString()], to: token, collapse: alert.session, via: pushVia)
            pushed.insert(alert.session)
        }
    }

    /// Takes tasks' notifications off the phones (seen, or moved on): told now to a phone that's connected, and a quiet
    /// push for the rest, which iOS delivers when it chooses (it rations them, and drops them for an app closed).
    func clear(_ ids: [String]) {
        wire.queue.async { [wire] in wire.event("clear", ["ids": ids]) }
        unpush(ids)
    }

    /// The quiet push half of `clear`: the bridges already told, on the wire's queue.
    fileprivate func unpush(_ ids: [String]) {
        let ids = ids.filter { pushed.contains($0) }
        guard !ids.isEmpty else { return }
        pushed.subtract(ids)
        for token in devices.compactMap(\.push) {
            APNs.send(["aps": ["content-available": 1], "clear": ids], to: token, collapse: nil, quiet: true, via: pushVia)
        }
    }

    /// Gone from both lists: the tunnel's (it can't connect) and zerod's (its connections close).
    func remove(_ device: Tunnel.Device) {
        let id = device.id
        wire.queue.async { [wire] in
            wire.host.remove(id)
            // Its connections end with it.
            for (conn, bridge) in wire.bridges where bridge.device?.id == id { wire.close(conn) }
        }
        Task {
            do { try await link?.removeDevice(key: device.keyText) } catch {
                Log.write("phones: zerod didn't remove \(device.name), \(error)")
            }
            await sync()
        }
    }

    /// The relay's word, heard on the wire's queue: what Settings shows.
    fileprivate func relaySaid(_ status: Status) { self.status = status }

    private func reconnect() {
        socket?.cancel(with: .goingAway, reason: nil)
        socket = nil
        wire.queue.async { [wire] in wire.endAll() }
        status = .off
        start()
    }

    /// The relay's word that it has closed, from its /status: its message, or nil while it's open (or can't be asked:
    /// then connecting says what's wrong).
    private static func closedMessage(_ relay: String) async -> String? {
        guard let url = URL(string: https(relay) + "/status") else { return nil }
        var request = URLRequest(url: url, timeoutInterval: 8)
        request.cachePolicy = .reloadIgnoringLocalCacheData
        guard let (data, _) = try? await URLSession.shared.data(for: request),
            let said = try? JSONSerialization.jsonObject(with: data) as? [String: Any], said["open"] as? Bool == false
        else { return nil }
        return said["message"] as? String ?? "This relay has closed."
    }

    /// The relay's address over HTTPS, for its /status and /push.
    private static func https(_ relay: String) -> String {
        relay.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: "wss://", with: "https://")
            .replacingOccurrences(of: "ws://", with: "http://").trimmingCharacters(in: CharacterSet(charactersIn: "/"))
    }

    private func connect() {
        let relay = relay
        Task { [weak self] in
            // Closed for good: said, and not tried again (a closed relay refuses every connection with 410).
            if let message = await Self.closedMessage(relay) {
                guard let self, self.relay == relay else { return }
                Log.write("phones: the relay has closed")
                self.socket = nil
                self.status = .closed(message)
                return
            }
            self?.open()
        }
    }

    private func open() {
        guard
            let url = URL(
                string: relay.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: "https://", with: "wss://")
                    .trimmingCharacters(in: CharacterSet(charactersIn: "/")) + "/mac/" + mac)
        else {
            status = .failed("That isn't a relay's address")
            return
        }
        var request = URLRequest(url: url)
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        let task = URLSession.shared.webSocketTask(with: request)
        Log.write("phones: connecting to the relay")
        socket = task
        status = .connecting
        task.resume()
        register()
        receive(on: task)
        heardAt = .now
        Task { [weak self] in
            while true {
                try? await Task.sleep(for: .seconds(20))
                guard let self, task === self.socket else { return }
                if Date.now.timeIntervalSince(self.heardAt) > 50 {
                    // Failing its receive, which connects again.
                    Log.write("phones: the relay went quiet")
                    task.cancel(with: .goingAway, reason: nil)
                    return
                }
                task.sendPing { [weak self] error in Task { @MainActor in if error == nil, task === self?.socket { self?.heardAt = .now } }
                }
            }
        }
    }

    private func receive(on task: URLSessionWebSocketTask) {
        task.receive { [weak self, wire] result in
            // The main thread first, then the wire: what the frame tells Settings comes after the connection's own news.
            // The next frame is asked for on the main thread, so the wire gets them in order.
            DispatchQueue.main.async { MainActor.assumeIsolated { self?.received(result, on: task) } }
            if case .success(.string(let text)) = result { wire.queue.async { wire.heard(text, from: task) } }
        }
        // The relay says nothing until a phone connects: a ping says the socket is up. Up, the wait before the next
        // try starts over: it grew with each drop and was only reset by a phone's frame, so after a few (sleep, a
        // network change) the Mac stayed off the relay a minute each time.
        task.sendPing { [weak self] error in
            Task { @MainActor in
                guard error == nil, let self, task === self.socket else { return }
                self.heardAt = .now
                self.retry = 1
                if self.status == .connecting { self.status = .connected }
            }
        }
    }

    /// A frame from the relay, as the main thread sees it: the socket's health and the next frame asked for. The frame's
    /// own contents are the wire's (`Wire.heard`).
    private func received(_ result: Result<URLSessionWebSocketTask.Message, any Error>, on task: URLSessionWebSocketTask) {
        guard task === socket else { return }
        switch result {
        case .success(.string):
            heardAt = .now
            // Not over the relay's limit: only a phone getting through again says that's past (heard).
            if status == .connecting { status = .connected; retry = 1 }
            receive(on: task)
        case .success: receive(on: task)
        case .failure(let error):
            Log.write("phones: relay connection failed, \(error.localizedDescription)")
            status = .failed(error.localizedDescription)
            wire.queue.async { [wire] in wire.endAll() }
            // Again, a little later each time, up to a minute (connect asks first whether it has closed).
            let wait = retry
            retry = min(retry * 2, 60)
            Task {
                try? await Task.sleep(for: .seconds(wait))
                if task === self.socket { self.connect() }
            }
        }
    }
}

/// The phones' traffic, off the main thread: the relay's frames read, each phone's handshake, Noise and base64, on one
/// serial queue, so in order. The host, the bridges and `socket` (the main thread's, copied in as it changes) are the
/// queue's alone; the main thread hears only what Settings shows (`Phones.relaySaid`). Never waited on from the main
/// thread: a phone's request for the main thread's models waits on it (`DispatchQueue.main.sync`).
private final class Wire: @unchecked Sendable {
    let queue = DispatchQueue(label: "zero.phones")
    let host: Tunnel.Host
    var socket: URLSessionWebSocketTask?
    var bridges: [String: Bridge] = [:]
    /// zerod's levels, by device key: the main thread's `known`, copied in as it changes.
    var levels: [String: DeviceLevel] = [:]

    init(host: Tunnel.Host) { self.host = host }

    /// A device paired just now, told zerod with its level before it binds a connection: on a socket of its own, as
    /// `asDevice` has to be the first line of the device's. False if zerod didn't keep it.
    func save(_ device: Tunnel.Device, kind: DeviceKind, level: DeviceLevel) -> Bool {
        let paired = PairedDevice(key: device.keyText, name: device.name, kind: kind, level: level)
        guard let socket = try? UnixSocket.connect(path: ZerodLink.socket) else { return false }
        defer { socket.close() }
        guard let fields = try? JSONSerialization.jsonObject(with: JSONEncoder().encode(paired)),
            let line = try? JSONSerialization.data(withJSONObject: ["id": 1, "op": "saveDevice", "device": fields]),
            (try? socket.write(line: String(decoding: line, as: UTF8.self))) != nil,
            Self.ok(socket.readLine())
        else { return false }
        levels[paired.key] = level
        Task { @MainActor in await Phones.shared.sync() }
        return true
    }

    /// Whether zerod's answer says it did it, its error logged if not.
    static func ok(_ answer: String?) -> Bool {
        let said = answer.flatMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? [String: Any] }
        if said?["ok"] as? Bool == true { return true }
        Log.write("phones: zerod said \(said?["error"] as? String ?? "nothing")")
        return false
    }

    private struct Frame: Codable { var conn: String; var open: Bool?; var data: String?; var close: Bool? }
    /// The relay's {"limit": why}: said until a phone reaches this Mac again.
    private struct Limit: Decodable { var limit: String }

    func heard(_ text: String, from task: URLSessionWebSocketTask) {
        guard task === socket else { return }
        if let said = try? JSONDecoder().decode(Limit.self, from: Data(text.utf8)) {
            Log.write("phones: the relay's limit, \(said.limit)")
            Self.say(.limited(said.limit))
            return
        }
        guard let frame = try? JSONDecoder().decode(Frame.self, from: Data(text.utf8)) else {
            Log.write("phones: unreadable frame"); return
        }
        if frame.open == true {
            Log.write("phones: a phone opened \(frame.conn.prefix(8))")
            Self.say(.connected)
            bridges[frame.conn] = Bridge(link: host.link(), conn: frame.conn, wire: self)
        } else if frame.close == true {
            bridges.removeValue(forKey: frame.conn)?.end()
        } else if let data = frame.data.flatMap({ Data(base64Encoded: $0) }) {
            bridges[frame.conn]?.receive(data)
        }
    }

    private static func say(_ status: Phones.Status) {
        DispatchQueue.main.async { MainActor.assumeIsolated { Phones.shared.relaySaid(status) } }
    }

    func send(_ data: Data, to conn: String) {
        guard let text = try? String(data: JSONEncoder().encode(Frame(conn: conn, data: data.base64EncodedString())), encoding: .utf8)
        else { return }
        socket?.send(.string(text)) { error in if let error { Log.write("phones: couldn't send, \(error)") } }
    }

    func close(_ conn: String) {
        bridges.removeValue(forKey: conn)?.end()
        if let text = try? String(data: JSONEncoder().encode(Frame(conn: conn, close: true)), encoding: .utf8) {
            socket?.send(.string(text)) { _ in }
        }
    }

    func event(_ name: String, _ fields: [String: Any]) { for bridge in bridges.values { bridge.event(name, fields) } }

    func endAll() {
        for bridge in bridges.values { bridge.end() }
        bridges = [:]
    }
}

/// One phone's connection: its handshake, then its lines to zerod on a socket of their own, and zerod's back. Lives on
/// its wire's queue.
private final class Bridge {
    private var link: Tunnel.Link
    private let conn: String
    private let wire: Wire
    private var zerod: UnixSocket?
    var device: Tunnel.Device? { link.device }
    /// Its level as zerod has it now: none until zerod knows it.
    private var level: DeviceLevel? { device.flatMap { wire.levels[$0.keyText] } }

    init(link: Tunnel.Link, conn: String, wire: Wire) {
        self.link = link
        self.conn = conn
        self.wire = wire
    }

    private func send(_ frame: Data) { wire.send(frame, to: conn) }
    private func close() { wire.close(conn) }

    /// The phone's request, if it's one the app answers (DeviceOps): answered, or refused for its device's level, as
    /// zerod refuses the rest. False to pass it on to zerod.
    private func handled(_ line: Data) -> Bool {
        guard let request = try? JSONSerialization.jsonObject(with: line) as? [String: Any], let op = request["op"] as? String,
            DeviceOps.levels[op] != nil,
            // A Mac reads zerod's own list (its values hidden there), as its app does here; a phone the short one.
            !(op == "mcpServers" && link.kind == .mac)
        else { return false }
        guard DeviceOps.allows(level, op) else {
            if let reply = DeviceOps.refusal(id: request["id"], op: op) { toPhone(reply) }
            return true
        }
        if op == "mcpServers" { answerLater(request); return true }
        guard let reply = answered(request, op) else { return false }
        toPhone(reply)
        return true
    }

    /// The phone's own requests, answered here rather than by zerod: where its pushes go, an image it sends (kept
    /// where zerod can read it, its path given back), and the projects a new task can start in. Each is in
    /// DeviceOps's table: one that isn't never gets here.
    private func answered(_ request: [String: Any], _ op: String) -> Data? {
        let result: Any
        switch op {
        case "pushToken":
            guard let token = request["token"] as? String, let device = device?.id else { return nil }
            wire.host.setPush(token, for: device)
            result = NSNull()
        case "upload":
            guard let data = (request["data"] as? String).flatMap({ Data(base64Encoded: $0) }) else { return nil }
            let name = URL(fileURLWithPath: request["name"] as? String ?? "image.jpg").lastPathComponent
            let folder = Paths.dir.appendingPathComponent("uploads")
            let file = folder.appendingPathComponent(UUID().uuidString.prefix(8) + "-" + name)
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            guard (try? data.write(to: file)) != nil else { return nil }
            result = file.path
        case "uploadPart", "uploadDone":
            // A video in parts (ZerodLink.Upload): kept where zerod reads it, as an image is.
            guard let answer = ZerodLink.Upload.answer(request, in: Paths.dir.appendingPathComponent("uploads")) else { return nil }
            result = answer
        case "downloadPart":
            // A message's video, in parts, for the phone to play (ZerodLink.Download): videos only, under readableRoots.
            guard let answer = ZerodLink.Download.answer(request, under: Self.readableRoots()) else { return nil }
            result = answer
        case "name":
            // The Mac's own name (System Settings › General › Sharing), for the phone to say which it's paired with.
            result = Host.current().localizedName ?? "your Mac"
        case "projects":
            result = Projects.folders
        case "home":
            // Where this Mac keeps what Zero makes: a joined Mac tells its tasks' own folders (in ~/Zero) by it.
            result = Joined.Home(home: NSHomeDirectory(), zero: Paths.dir.path).answer
        case "image":
            // An image in a message (an upload, a screenshot), or a video's first frame (one the phone sent with no
            // stills): a JPEG of it no bigger than asked, for the phone to show. Only images and videos are read.
            guard let path = request["path"] as? String, ZerodLink.Download.readable(path, under: Self.readableRoots()) else { return nil }
            let side = min(request["side"] as? Int ?? 600, 2400)
            guard let image = Self.videoFrame(path, side: side) ?? Self.picture(path, side: side),
                let jpeg = NSBitmapImageRep(cgImage: image).representation(using: .jpeg, properties: [.compressionFactor: 0.8])
            else { return nil }
            result = jpeg.base64EncodedString()
        case "looked":
            // A task opened on the phone: its notification goes from the Mac (and the other phones) too.
            guard let session = request["session"] as? String else { return nil }
            UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: [session])
            wire.event("clear", ["ids": [session]])
            DispatchQueue.main.async { MainActor.assumeIsolated { Phones.shared.unpush([session]) } }
            result = NSNull()
        case "sidebar":
            // How the Mac's sidebar orders tasks, for the phone to order them the same way. Which workspace each shows
            // is its own: one task watched on the phone, another worked on at the Mac.
            let defaults = UserDefaults.standard
            result = [
                "sort": defaults.string(forKey: "taskSort") ?? BoardRow.Sort.state.rawValue,
                "order": defaults.string(forKey: "taskOrder") ?? "",
            ]
        case "models":
            // A provider's models as the Mac's selector offers them, from its CLI's own cache.
            guard let provider = (request["provider"] as? String).flatMap(Provider.init(rawValue:)) else { return nil }
            // The selector's lists are the main thread's; waited for here, so the answer keeps its place in line.
            let catalogue = DispatchQueue.main.sync { MainActor.assumeIsolated { ComposerRows.catalogue(provider) } }
            result = catalogue.map { model in
                [
                    "id": model.id, "name": model.name, "defaultLevel": model.defaultLevel ?? "",
                    "detail": model.detail ?? "", "context": model.context ?? "", "provider": model.provider ?? "",
                    "icon": model.icon ?? "",
                    "levels": model.levels.map { ["id": $0.id, "name": $0.name] },
                ] as [String: Any]
            }
        default:
            return nil
        }
        return try? JSONSerialization.data(withJSONObject: ["id": request["id"] ?? NSNull(), "ok": true, "result": result])
    }

    /// What a phone may read files under, whatever its level: Zero's own folder (uploads, runs' output) and the folder of
    /// each task zerod has. Asked of the main thread's copy, as `models` is.
    private static func readableRoots() -> [String] {
        let tasks = DispatchQueue.main.sync {
            MainActor.assumeIsolated { (NSApp.delegate as? AppDelegate)?.workspace?.conversations.map(\.cwd) ?? [] }
        }
        return [Paths.dir.path] + tasks
    }

    private static func picture(_ path: String, side: Int) -> CGImage? {
        guard let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil),
            let type = CGImageSourceGetType(source) as String?, UTType(type)?.conforms(to: .image) == true
        else { return nil }
        return CGImageSourceCreateThumbnailAtIndex(
            source, 0,
            [
                kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceThumbnailMaxPixelSize: side,
                kCGImageSourceCreateThumbnailWithTransform: true,
            ] as CFDictionary)
    }

    /// A video's frame a moment in (its very first is often black).
    private static func videoFrame(_ path: String, side: Int) -> CGImage? {
        let url = URL(fileURLWithPath: path)
        guard UTType(filenameExtension: url.pathExtension)?.conforms(to: .movie) == true else { return nil }
        let generator = AVAssetImageGenerator(asset: AVURLAsset(url: url))
        generator.appliesPreferredTrackTransform = true
        generator.maximumSize = CGSize(width: side, height: side)
        let done = DispatchSemaphore(value: 0)
        nonisolated(unsafe) var frame: CGImage?
        generator.generateCGImageAsynchronously(for: CMTime(seconds: 0.5, preferredTimescale: 600)) { image, _, _ in
            frame = image
            done.signal()
        }
        _ = done.wait(timeout: .now() + 5)
        return frame
    }

    /// The phone's requests answered once the Mac has looked: the MCP servers (zerod's own list has their values).
    private func answerLater(_ request: [String: Any]) {
        let id = request["id"] ?? NSNull()
        Task { @MainActor [weak self, wire] in
            let servers = await Phones.shared.mcpServers?() ?? []
            if let reply = try? JSONSerialization.data(withJSONObject: ["id": id, "ok": true, "result": servers]) {
                wire.queue.async { self?.toPhone(reply) }
            }
        }
    }

    func receive(_ frame: Data) {
        do {
            switch try link.receive(frame) {
            case .send(let reply): send(reply)
            case .ready(let device):
                Log.write("phone: \(device.name) connected")
                // Paired just now: zerod keeps it with the level picked, or it isn't paired at all.
                if let level = link.paired, !wire.save(device, kind: link.kind, level: level) {
                    Log.write("phone: zerod didn't keep \(device.name), so it isn't paired")
                    wire.host.remove(device.id)
                    close()
                    return
                }
                open(device)
            case .refused(let why):
                Log.write("phone: refused, \(why)")
                close()
            case .lines(let lines):
                PhoneUse.touched()
                for line in lines {
                    if handled(line) { continue }
                    let (pass, reply) = Tunnel.screen(line)
                    if let reply { toPhone(reply) }
                    if let pass, let text = String(data: pass, encoding: .utf8) { try? zerod?.write(line: text) }
                }
            }
        } catch {
            Log.write("phone: dropped, \(error)")
            close()
        }
    }

    private func open(_ device: Tunnel.Device) {
        guard let socket = try? UnixSocket.connect(path: ZerodLink.socket) else { close(); return }
        // Bound to the device first, so zerod answers it only what its level allows; its answer is the app's, not the
        // phone's. zerod refusing (it doesn't know the device), the phone goes.
        let bind = try? JSONSerialization.data(withJSONObject: ["id": "asDevice", "op": "asDevice", "key": device.keyText])
        guard let bind, (try? socket.write(line: String(decoding: bind, as: UTF8.self))) != nil, Wire.ok(socket.readLine()) else {
            Log.write("phone: zerod refused \(device.name)'s connection")
            socket.close()
            close()
            return
        }
        zerod = socket
        // zerod's lines, read on a thread of their own, sealed and sent on the wire's queue.
        Thread.detachNewThread { [weak self, wire] in
            while let line = socket.readLine() {
                wire.queue.async { self?.toPhone(Data(line.utf8)) }
            }
            wire.queue.async { self?.close() }
        }
    }

    /// Something changed that isn't zerod's to say (the Mac's workspace): told as its event.
    func event(_ name: String, _ fields: [String: Any] = [:]) {
        if let line = try? JSONSerialization.data(withJSONObject: fields.merging(["event": name]) { a, _ in a }) { toPhone(line) }
    }

    private func toPhone(_ line: Data) {
        guard let frames = try? link.send(line) else { return }
        frames.forEach(send)
    }

    func end() { zerod?.shutdown(); zerod = nil }
}

/// Settings › Devices: the relay, the devices paired and what each can do, and Add a device's code.
struct DevicesPage: View {
    @Bindable private var phones = Phones.shared
    /// Your own relay's address, being written in its dialog.
    @State private var editing = false
    /// Pairing a phone, in its wizard.
    @State private var pairing = false
    /// Joining another Mac, in its dialog; the Macs joined, and whose agents the app uses.
    @State private var joining = false
    @State private var joined = Joined.macs
    @State private var agents = Joined.agents

    var body: some View {
        VStack(alignment: .leading, spacing: 32) {
            SettingsSection(title: "Relay") {
                Rows {
                    // Which relay and how it's doing, in one row: Zero's own chip on the right, not a text box.
                    SettingRow(.relay, detail: statusDetail) {
                        SettingChoice(
                            id: "phones.relay", choices: relayChoices,
                            selection: Binding(
                                get: { phones.relay == Phones.hosted ? "hosted" : "own" },
                                set: { picked in
                                    if picked == "hosted" { phones.useHostedRelay() } else if picked == "edit" { editing = true }
                                }))
                    }
                }
                Text(
                    "It passes your phone's messages to this Mac, end-to-end encrypted: it can't read them. You can run your own from apps/relay."
                )
                .font(.system(size: 12)).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            // Pairing as Accounts adds an account: a quiet button by the heading, its steps in a dialog.
            SettingsSection(
                title: "Devices",
                accessory: AnyView(
                    GhostButton(title: "Add device", icon: "plus", open: pairing) { pairing = true }
                        .disabled(phones.relay.isEmpty).tip(phones.relay.isEmpty ? "Set a relay first" : ""))
            ) {
                Rows {
                    ForEach(phones.devices) { device in
                        let paired = phones.known[device.keyText]
                        SettingRow(
                            picture: Nucleo.image(paired?.kind == .mac ? "monitor" : "mobile", size: 18).map(Image.init(nsImage:)),
                            title: device.name, detail: "Paired \(device.added.formatted(date: .abbreviated, time: .omitted))"
                        ) {
                            HStack(spacing: 6) {
                                // Its level is zerod's: until zerod has said, there's none to change.
                                LevelChoice(
                                    id: "device.level.\(device.id)",
                                    level: Binding(get: { paired?.level ?? .work }, set: { phones.setLevel($0, of: device) })
                                )
                                .disabled(paired == nil).opacity(paired == nil ? 0.4 : 1)
                                .tip(paired == nil ? "Zero hasn't reached zerod yet" : "")
                                RowButton(title: "Remove") { phones.remove(device) }
                            }
                        }
                    }
                    if phones.devices.isEmpty {
                        Text("None yet. Add your iPhone, and your tasks come with you.").font(.system(size: 13)).foregroundStyle(
                            .tertiary
                        )
                        .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 18).frame(height: 44)
                    }
                }
            }
            otherMacs
        }
        .zeroDialog(isPresented: $editing) { RelaySheet(address: phones.relay == Phones.hosted ? "" : phones.relay) { phones.relay = $0 } }
        .zeroDialog(isPresented: $pairing) { PairDevice() }
        .zeroDialog(isPresented: $joining) { JoinMac { joined = Joined.macs } }
    }

    /// Other Macs this one joined, to show and steer their tasks; whose agents the app uses.
    private var otherMacs: some View {
        SettingsSection(
            title: "Other Macs", accessory: AnyView(GhostButton(title: "Join a Mac", icon: "plus", open: joining) { joining = true })
        ) {
            Rows {
                SettingRow(title: "Agents", detail: "Whose tasks this window shows, and where new ones run.") {
                    SettingChoice(
                        id: "agents", choices: [[("This Mac", "")] + joined.map { ($0.name, $0.mac) }],
                        selection: Binding(get: { agents ?? "" }, set: { use($0.isEmpty ? nil : $0) }))
                }
                ForEach(joined) { mac in
                    SettingRow(
                        picture: Nucleo.image("monitor", size: 18).map(Image.init(nsImage:)), title: mac.name, detail: state(of: mac)
                    ) {
                        RowButton(title: "Leave") {
                            if agents == mac.mac { use(nil) }
                            Joined.leave(mac.mac)
                            joined = Joined.macs
                        }
                    }
                }
            }
        }
    }

    private func state(of mac: JoinedMac) -> String {
        guard agents == mac.mac else { return "Joined. Choose it under Agents to use its tasks." }
        return (NSApp.delegate as? AppDelegate)?.workspace?.connected == true
            ? "Connected: you're using its agents" : "Connecting… Zero has to be open on it."
    }

    private func use(_ mac: String?) {
        agents = mac
        (NSApp.delegate as? AppDelegate)?.useAgents(of: mac)
    }

    private var relayChoices: [[(title: String, value: String)]] {
        let own = phones.relay == Phones.hosted ? nil : URL(string: phones.relay)?.host ?? phones.relay
        return [
            [("Zero's relay", "hosted")] + (own.map { [($0, "own")] } ?? []),
            [(own == nil ? "Your own relay…" : "Change address…", "edit")],
        ]
    }

    private var statusDetail: String {
        switch phones.status {
        case .off: phones.relay.isEmpty ? "Off: no relay set" : "Off"
        case .connecting: "Connecting…"
        case .connected: "Connected: your phones can reach this Mac"
        case .failed(let why): "Can't reach it: \(why)"
        case .closed(let message): "It has closed: " + message
        case .limited(let why): why
        }
    }
}

/// What a device may do on this Mac, in Zero's selector, a line on each.
private struct LevelChoice: View {
    let id: String
    @Binding var level: DeviceLevel

    var body: some View {
        SettingChoice(
            id: id, choices: [DeviceLevel.allCases.map { (title: $0.title, value: $0) }], selection: $level, detail: \.summary)
    }
}

extension DeviceLevel {
    fileprivate var title: String {
        switch self {
        case .watch: "Watch"
        case .work: "Work"
        case .owner: "Owner"
        }
    }

    fileprivate var summary: String {
        switch self {
        case .watch: "Sees tasks, conversations and questions."
        case .work: "Also answers questions, writes to tasks, starts and stops them."
        case .owner: "Also changes settings, workspaces, MCP servers and sign-ins."
        }
    }
}

enum QRCode {
    static func image(_ text: String) -> NSImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(text.utf8)
        filter.correctionLevel = "M"
        guard let output = filter.outputImage else { return nil }
        let rep = NSCIImageRep(ciImage: output)
        let image = NSImage(size: rep.size)
        image.addRepresentation(rep)
        return image
    }
}

/// Apple's push service, through the relay: it holds the APNs key and sends to the phones this Mac registered. A relay
/// that can't (a self-hosted one without the key, or one from before) leaves it to the Mac's own key, kept in the
/// Keychain beside the tunnel's: token auth, a JWT signed with it, good for up to an hour, so made again after fifty
/// minutes.
enum APNs {
    /// The relay's /push for this Mac, and the Mac's token for it.
    struct Via: Sendable { let url: URL; let token: String }

    /// Where pushes are signed and sent with the Mac's own key, one at a time: off the main thread (the key's first
    /// read, the Keychain's `security`, cost 100 ms there, as a question's card slid in), and `made` and `sandboxed`
    /// only ever touched here.
    private static let queue = DispatchQueue(label: "zero.apns")
    nonisolated(unsafe) private static var made: (jwt: String, at: Date)?
    /// Tokens of development builds of the phone app, which only Apple's sandbox takes (it says BadDeviceToken to the
    /// other).
    nonisolated(unsafe) private static var sandboxed = Set<String>()

    private static func jwt() -> String? {
        if let made, Date().timeIntervalSince(made.at) < 50 * 60 { return made.jwt }
        let kept = { (account: String) in Keychain.loadString(service: "Zero tunnel", account: account) }
        guard let pem = kept("apns.key").flatMap({ Data(base64Encoded: $0) }).flatMap({ String(data: $0, encoding: .utf8) }),
            let key = try? P256.Signing.PrivateKey(pemRepresentation: pem), let id = kept("apns.keyid"), let team = kept("apns.team")
        else { return nil }
        let url = { (data: Data) in
            data.base64EncodedString().replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_")
                .replacingOccurrences(of: "=", with: "")
        }
        let input =
            url(Data(#"{"alg":"ES256","kid":"\#(id)"}"#.utf8)) + "."
            + url(Data(#"{"iss":"\#(team)","iat":\#(Int(Date().timeIntervalSince1970))}"#.utf8))
        guard let signature = try? key.signature(for: Data(input.utf8)) else { return nil }
        let jwt = input + "." + url(signature.rawRepresentation)
        made = (jwt, Date())
        return jwt
    }

    static func send(_ payload: [String: Any], to token: String, collapse: String?, quiet: Bool = false, via relay: Via?) {
        guard let body = try? JSONSerialization.data(withJSONObject: payload) else { return }
        guard let relay,
            let ask = try? JSONSerialization.data(withJSONObject: [
                "token": token, "payload": payload, "collapse": collapse ?? NSNull(), "quiet": quiet,
            ])
        else {
            queue.async { post(body, to: token, collapse: collapse, quiet: quiet) }
            return
        }
        var request = URLRequest(url: relay.url)
        request.httpMethod = "POST"
        request.httpBody = ask
        request.setValue("Bearer " + relay.token, forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        URLSession.shared.dataTask(with: request) { data, response, error in
            switch (response as? HTTPURLResponse)?.statusCode ?? 0 {
            case 200: break
            // A relay that doesn't send pushes (501), or from before it could (404): the Mac's own key, if it has one.
            case 404, 501: queue.async { post(body, to: token, collapse: collapse, quiet: quiet) }
            case let status:
                Log.write("push: the relay said \(status) \(error.map { "\($0)" } ?? String(decoding: data ?? Data(), as: UTF8.self))")
            }
        }.resume()
    }

    private static func post(_ body: Data, to token: String, collapse: String?, quiet: Bool, again: Bool = false) {
        guard let jwt = jwt() else { Log.write("push: the relay doesn't send pushes and there's no push key in the Keychain"); return }
        let sandbox = sandboxed.contains(token)
        guard let url = URL(string: "https://api.\(sandbox ? "sandbox." : "")push.apple.com/3/device/" + token) else { return }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.httpBody = body
        request.setValue("bearer " + jwt, forHTTPHeaderField: "authorization")
        request.setValue("com.arsen.zero.ios", forHTTPHeaderField: "apns-topic")
        request.setValue(quiet ? "background" : "alert", forHTTPHeaderField: "apns-push-type")
        request.setValue(quiet ? "5" : "10", forHTTPHeaderField: "apns-priority")
        if let collapse { request.setValue(collapse, forHTTPHeaderField: "apns-collapse-id") }
        URLSession.shared.dataTask(with: request) { data, response, error in
            let status = (response as? HTTPURLResponse)?.statusCode ?? 0
            let said = String(decoding: data ?? Data(), as: UTF8.self)
            if status == 400, said.contains("BadDeviceToken"), !again {
                queue.async {
                    if sandbox { sandboxed.remove(token) } else { sandboxed.insert(token) }
                    post(body, to: token, collapse: collapse, quiet: quiet, again: true)
                }
            } else if status != 200 {
                Log.write("push: \(status) \(error.map { "\($0)" } ?? said)")
            }
        }.resume()
    }
}

/// When a phone last asked something of the Mac (its app open and in use: it asks nothing in the background).
enum PhoneUse {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var at = Date.distantPast
    static func touched() { lock.lock(); at = Date(); lock.unlock() }
    static var last: Date { lock.lock(); defer { lock.unlock() }; return at }
}

/// Your own relay's address, in a dialog: the one Settings › Phone's chip offers instead of Zero's.
private struct RelaySheet: View {
    @State var address: String
    let done: (String) -> Void
    @Environment(\.closeDialog) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            DialogTitle(
                text: "Your own relay",
                detail: "Where your relay runs, deployed from apps/relay. Phones paired before pair again with a new code."
            )
            TextField("", text: $address, prompt: Text("wss://zero-relay.you.workers.dev")).textFieldStyle(.dialog).onSubmit(save)
                .firstField()
            HStack {
                Spacer()
                DialogButton(title: "Cancel") { dismiss() }
                DialogButton(
                    title: "Use it", kind: .primary, enabled: address.trimmingCharacters(in: .whitespaces).hasPrefix("wss://"), action: save
                )
            }
        }
        .frame(width: 400)
    }

    private func save() {
        let address = address.trimmingCharacters(in: .whitespaces)
        guard address.hasPrefix("wss://") else { return }
        done(address)
        dismiss()
    }
}

/// Joining another Mac: its pair link pasted (Settings › Devices › Add device there, then Copy), and this Mac paired
/// with it as a Mac. Its agents are then a choice under Agents.
private struct JoinMac: View {
    let joined: () -> Void
    @Environment(\.closeDialog) private var dismiss
    @State private var link = ""
    @State private var joining = false
    @State private var problem: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            DialogTitle(
                text: "Join another Mac",
                detail: "On the other Mac, open Settings › Devices, choose Add device, then Copy its link and paste it here."
            )
            TextField("", text: $link, prompt: Text("zero://pair?relay=…")).textFieldStyle(.dialog).onSubmit(join).firstField()
            // Its line kept, so nothing moves when it says what went wrong.
            Text(problem ?? " ").font(.system(size: 12)).foregroundStyle(.red).lineLimit(2).frame(height: 32, alignment: .top)
            HStack {
                Spacer()
                DialogButton(title: "Cancel") { dismiss() }
                DialogButton(
                    title: joining ? "Joining…" : "Join", kind: .primary, enabled: !joining && Tunnel.Invite(link: trimmed) != nil,
                    action: join)
            }
        }
        .frame(width: 420)
    }

    private var trimmed: String { link.trimmingCharacters(in: .whitespacesAndNewlines) }

    private func join() {
        guard !joining, Tunnel.Invite(link: trimmed) != nil else { return }
        joining = true
        problem = nil
        Task {
            do {
                _ = try await Joined.join(trimmed)
                joined()
                dismiss()
            } catch {
                problem = (error as? ZerodError)?.message ?? error.localizedDescription
            }
            joining = false
        }
    }
}

/// Pairing a device, step by step: Zero on it and what it can do here, then this Mac's code to scan or its link to
/// paste (it lasts five minutes), then the device that paired. Moves on to the last step by itself once it has.
private struct PairDevice: View {
    @Bindable private var phones = Phones.shared
    @Environment(\.closeDialog) private var dismiss
    @State private var step = 0
    /// The level the code gives the device pairing with it: Next makes a new code with it.
    @State private var level = DeviceLevel.work
    @State private var codeAt = Date.now
    /// The phones paired when the code was made: one more is the one that just paired.
    @State private var before: Set<String> = []

    private static let steps = ["Get Zero", "Scan the code", "Paired"]

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            HStack(spacing: 6) {
                ForEach(Array(Self.steps.enumerated()), id: \.offset) { index, name in
                    Capsule().fill(index <= step ? Color.primary : Theme.row).frame(height: 3)
                        .accessibilityLabel("Step \(index + 1): \(name)")
                }
            }
            Group {
                switch step {
                case 0: getZero
                case 1: scan
                default: paired
                }
            }
            .frame(minHeight: 230, alignment: .top)
            HStack {
                if step == 1 { DialogButton(title: "Back") { step = 0 } }
                Spacer()
                switch step {
                case 0:
                    DialogButton(title: "Cancel") { close() }
                    DialogButton(title: "Next", kind: .primary) {
                        newCode(); step = 1
                    }
                case 1:
                    DialogButton(title: "Cancel") { close() }
                default:
                    DialogButton(title: "Done", kind: .primary) { close() }
                }
            }
        }
        .frame(width: 440)
        // The phone paired: on to the last step.
        .onChange(of: phones.devices.map(\.id)) { _, ids in if step == 1, !Set(ids).subtracting(before).isEmpty { step = 2 } }
    }

    private var getZero: some View {
        VStack(alignment: .leading, spacing: 14) {
            DialogTitle(
                text: "Add a device",
                detail:
                    "Your tasks and questions come with you: answer what's waiting, write to a task, and get notified when something needs you."
            )
            Text("Install Zero on your iPhone, open it, and choose Next here when it shows Scan the code.")
                .font(.system(size: 12.5)).fixedSize(horizontal: false, vertical: true)
            DialogPart(title: "What it can do on this Mac") { LevelChoice(id: "pair.level", level: $level) }
        }
    }

    private var scan: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .top, spacing: 18) { scanCode }
            // The same code as a link, for a device that pastes it rather than scanning (a Mac, a simulator).
            HStack(spacing: 6) {
                Text(phones.invite?.link ?? " ").font(.system(size: 11.5, design: .monospaced)).foregroundStyle(.secondary)
                    .lineLimit(1).truncationMode(.middle).textSelection(.enabled)
                Spacer(minLength: 0)
                GhostButton(title: "Copy", icon: "copy") {
                    guard let link = phones.invite?.link else { return }
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(link, forType: .string)
                }
                .disabled(phones.invite == nil)
            }
            .frame(height: 26)
        }
    }

    @ViewBuilder private var scanCode: some View {
        Group {
            if let invite = phones.invite, let code = QRCode.image(invite.link) {
                Image(nsImage: code).interpolation(.none).resizable().frame(width: 168, height: 168)
                    .padding(10).background(.white, in: RoundedRectangle(cornerRadius: 10))
                VStack(alignment: .leading, spacing: 8) {
                    DialogTitle(
                        text: "Scan the code",
                        detail: "In Zero on your iPhone, tap Scan the code and point the camera here. Or copy the link below."
                    )
                    TimelineView(.periodic(from: .zeroBeat, by: 1)) { context in
                        let left = max(0, 300 - Int(context.date.timeIntervalSince(codeAt)))
                        Text(left == 0 ? "This code has expired" : String(format: "Expires in %d:%02d", left / 60, left % 60))
                            .font(.system(size: 12)).monospacedDigit().foregroundStyle(left == 0 ? .red : .secondary)
                    }
                    Spacer(minLength: 0)
                    GhostButton(title: "New code", icon: "arrow-rotate-clockwise:glyph") { newCode() }
                }
                .frame(height: 188, alignment: .top)
            }
        }
        .frame(height: 188, alignment: .top)
    }

    private var paired: some View {
        let phone = phones.devices.first { !before.contains($0.id) }
        return DialogTitle(
            text: "\(phone?.name ?? "Your device") is paired",
            detail:
                "It reaches this Mac through the relay whenever Zero is open here, at \(level.title). Change its level or remove it on this page any time."
        )
    }

    private func newCode() { before = Set(phones.devices.map(\.id)); phones.addDevice(level: level); codeAt = .now }

    private func close() { phones.invite = nil; dismiss() }
}

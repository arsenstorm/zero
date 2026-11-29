import AVFoundation
import AppKit
import CoreImage.CIFilterBuiltins
import CryptoKit
import SwiftUI
import UniformTypeIdentifiers
import UserNotifications
import ZeroCore

/// Zero's devices, as the app sees them: zerod ends the tunnel (tunnel.rs) and keeps the devices, their levels and the
/// phones' push tokens; the app hands it the tunnel once (adoptTunnel: the Mac's key and relay token from the Keychain,
/// its relay id and phones' push tokens from its defaults, all kept there too), shows its state, decides the phones'
/// notifications (zerod seals and sends them), and answers the device ops only it can (DeviceOps) down a connection
/// of their own (serveDevices).
@MainActor @Observable final class Phones {
    static let shared = Phones()

    /// `limited`: connected, but the relay passes nothing for now (its day's bytes for this Mac are used): its words.
    enum Status: Equatable { case off, connecting, connected, failed(String), closed(String), limited(String) }
    private(set) var status = Status.off
    /// Zero Dev's gallery: the relay's states shown without a relay. Set, zerod's status is left aside.
    @ObservationIgnored var devStatus: Status? {
        didSet { if DevBuild.on, let devStatus { status = devStatus } }
    }
    /// zerod's devices: phones and Macs, their kinds and levels.
    private(set) var devices: [PairedDevice] = []
    /// When each was paired, by key.
    private(set) var added: [String: Date] = [:]
    /// The QR code's invite while Add a device is showing.
    var invite: Tunnel.Invite?
    /// Macs pairing with this one through its code, waiting for its user to say Pair.
    private(set) var pairings: [Pairing] = []
    struct Pairing: Equatable, Identifiable { let id: String, name: String, check: String }

    /// Zero's own relay, used until the user sets theirs.
    static let hosted = "wss://relay.withzero.dev"

    /// The relay in use: the user's, else Zero's hosted one. Emptied, devices reach this Mac only straight.
    var relay: String {
        get { UserDefaults.standard.string(forKey: "relay") ?? Self.hosted }
        set { UserDefaults.standard.set(newValue, forKey: "relay"); tellRelay() }
    }

    func useHostedRelay() { UserDefaults.standard.removeObject(forKey: "relay"); tellRelay() }

    @ObservationIgnored private let key: Curve25519.KeyAgreement.PrivateKey
    @ObservationIgnored private let mac: String
    @ObservationIgnored private let token: String
    /// The notifications on the phones, by task (or ask): kept across launches, so one sent before Zero restarted is
    /// still taken off when it's seen or moves on.
    @ObservationIgnored private var pushed = Set(UserDefaults.standard.stringArray(forKey: "phonesPushed") ?? []) {
        didSet { UserDefaults.standard.set(Array(pushed), forKey: "phonesPushed") }
    }

    private init() {
        // Through macOS's `security` tool (ZeroCore's Keychain), so a rebuilt Zero reads them without the password.
        // Kept after zerod has them: what it lost, the next adoptTunnel gives back.
        key =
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
    }

    /// Letters and digits, URL-safe: the Mac's id and its relay token.
    static func random(_ bytes: Int) -> String {
        Data((0..<bytes).map { _ in UInt8.random(in: 0...255) }).base64EncodedString()
            .replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "=", with: "")
    }

    /// The phones the app paired before zerod ended the tunnel (names, keys, push tokens), as its defaults kept them.
    private var pairedBefore: [Tunnel.Device] {
        UserDefaults.standard.data(forKey: "tunnel.devices").flatMap { try? JSONDecoder().decode([Tunnel.Device].self, from: $0) } ?? []
    }

    /// Once zerod's devices are known (`sync`): its tunnel's state followed, and the app's device ops answered.
    func start() {
        wanted = true
        guard synced, !started else { return }
        started = true
        serveDevices()
        Task { [weak self] in
            while let self {
                await self.refresh()
                try? await Task.sleep(for: .seconds(3))
            }
        }
    }
    @ObservationIgnored private var wanted = false
    @ObservationIgnored private var started = false
    @ObservationIgnored private var synced = false
    @ObservationIgnored private var link: ZerodLink?

    /// The app's link to zerod, each time it connects: the devices read from it.
    func linked(_ link: ZerodLink) {
        self.link = link
        Task { await sync() }
    }

    /// zerod's devices read again. The first time since launch, the phones paired before devices had levels are
    /// offered to zerod as owner (adoptDevices: taken once ever), and the tunnel is handed over (adoptTunnel: once
    /// ever too, zerod's own kept after).
    func sync() async {
        guard let link else { return }
        do {
            if !synced {
                let before = pairedBefore
                let paired = before.map { PairedDevice(key: $0.keyText, name: $0.name, kind: .phone, level: .owner) }
                if try await link.adoptDevices(paired) { Log.write("phones: zerod took the \(paired.count) paired phones as owner") }
                let pushes = before.compactMap { device in device.push.map { ["key": device.keyText, "push": $0] } }
                let keys: [String: Any] = [
                    "key": key.rawRepresentation.base64EncodedString(), "token": token, "mac": mac, "relay": relay, "devices": pushes,
                ]
                // Zero Dev's zerod keeps its secrets in a file and has no tunnel: the Mac's key never goes there.
                if !DevBuild.on {
                    let adopted = try await link.call("adoptTunnel", ["args": keys]) as? [String: Any]
                    if adopted?["adopted"] as? Bool == true { Log.write("phones: zerod took the tunnel") }
                }
            }
            let list = try await link.call("devices") as? [[String: Any]] ?? []
            devices = try JSONDecoder().decode([PairedDevice].self, from: JSONSerialization.data(withJSONObject: list))
            added = Dictionary(
                list.compactMap { d in (d["key"] as? String).map { ($0, Date(timeIntervalSince1970: d["addedAt"] as? Double ?? 0)) } },
                uniquingKeysWith: { a, _ in a })
        } catch {
            Log.write("phones: couldn't read zerod's devices, \(error)")
            return
        }
        if !synced {
            synced = true
            if wanted { start() }
        }
    }

    /// zerod's tunnel as it is now: the relay's state, Macs waiting to pair, when a phone last said something.
    private func refresh() async {
        guard let link, let said = try? await link.call("tunnel") as? [String: Any] else { return }
        let text = said["status"] as? String ?? "off"
        let words = { (prefix: String) in String(text.dropFirst(prefix.count)) }
        if !DevBuild.on || devStatus == nil {
            status =
                text == "connected"
                ? .connected
                : text == "connecting"
                    ? .connecting
                    : text.hasPrefix("failed: ")
                        ? .failed(words("failed: ")) : text.hasPrefix("limited: ") ? .limited(words("limited: ")) : .off
        }
        pairings = (said["pairings"] as? [[String: Any]] ?? []).compactMap { p in
            guard let id = p["id"] as? String, let name = p["name"] as? String, let check = p["check"] as? String else { return nil }
            return Pairing(id: id, name: name, check: check)
        }
        if let heard = said["phoneHeard"] as? Double, heard > 0 { PhoneUse.heard(Date(timeIntervalSince1970: heard / 1000)) }
    }

    private func tellRelay() {
        let relay = relay
        Task {
            do { _ = try await link?.call("setRelay", ["args": ["relay": relay]]) } catch {
                Log.write("phones: zerod didn't take the relay, \(error)")
            }
            await refresh()
        }
    }

    /// A device's level, set on zerod.
    func setLevel(_ level: DeviceLevel, of device: PairedDevice) {
        guard device.level != level else { return }
        var changed = device
        changed.level = level
        Task {
            do { try await link?.saveDevice(changed) } catch { Log.write("phones: couldn't set \(device.name)'s level, \(error)") }
            await sync()
        }
    }

    /// A code for a device to pair with, the device getting `level`.
    func addDevice(level: DeviceLevel) {
        Task {
            do {
                let offered = try await link?.call("pairCode", ["args": ["level": level.rawValue]]) as? [String: Any]
                invite = (offered?["link"] as? String).flatMap(Tunnel.Invite.init(link:))
            } catch { Log.write("phones: zerod made no code, \(error)") }
        }
    }

    /// This Mac enters another's link: the pairing it starts, and the check code both Macs show.
    func pair(with link: String, level: DeviceLevel) async throws -> (id: String, check: String, name: String) {
        guard let zerod = self.link else { throw ZerodError(message: "Not connected to zerod") }
        let said = try await zerod.call("pairWith", ["args": ["link": link, "level": level.rawValue]]) as? [String: Any]
        guard let pairing = said?["pairing"] as? String, let check = said?["check"] as? String else {
            throw ZerodError(message: "zerod didn't start the pairing")
        }
        return (pairing, check, said?["name"] as? String ?? "The other Mac")
    }

    /// Pair or Cancel on this Mac: nil once both Macs keep each other, else why not.
    func confirm(_ pairing: String, _ ok: Bool) async -> String? {
        defer {
            Task {
                await sync(); await refresh()
            }
        }
        do {
            _ = try await link?.call("pairConfirm", ["args": ["pairing": pairing, "ok": ok]])
            return nil
        } catch {
            return (error as? ZerodError)?.message ?? error.localizedDescription
        }
    }

    /// The MCP servers, for a phone to list: each one's name, how it runs and where, never its values.
    var mcpServers: (() async -> [[String: Any]])?

    /// A task's notification on every phone that takes them: its words sealed for each by zerod, so Apple carries only
    /// a generic line. One per task (its collapse id), replaced by the next.
    /// `ask`: the ask it's about, while it waits on the user: its options become the notification's buttons.
    func push(_ alert: TaskAlert, sound: String, ask: Ask? = nil) {
        guard devices.contains(where: { $0.kind == .phone }), let data = try? JSONEncoder().encode(TaskAlerts.note(alert, ask: ask)),
            let note = try? JSONSerialization.jsonObject(with: data)
        else { return }
        // content-available: the phone's app woken a moment too, to tell the watch (its complications).
        var aps: [String: Any] = ["alert": ["title": "Zero", "body": "A task has news"], "mutable-content": 1, "content-available": 1]
        if !sound.isEmpty { aps["sound"] = sound + ".aiff" }
        send(["payload": ["aps": aps], "note": note, "collapse": alert.session])
        pushed.insert(alert.session)
    }

    /// Takes tasks' notifications off the phones (seen, or moved on): told now to a phone that's connected, and a quiet
    /// push for the rest, which iOS delivers when it chooses (it rations them, and drops them for an app closed).
    func clear(_ ids: [String]) {
        Task { _ = try? await link?.call("tellDevices", ["args": ["event": "clear", "ids": ids]]) }
        unpush(ids)
    }

    /// The quiet push half of `clear`.
    fileprivate func unpush(_ ids: [String]) {
        let ids = ids.filter { pushed.contains($0) }
        guard !ids.isEmpty else { return }
        pushed.subtract(ids)
        send(["payload": ["aps": ["content-available": 1], "clear": ids], "quiet": true])
    }

    /// Through zerod, which seals and sends to each phone; what its relay can't send goes with the Mac's own key.
    private func send(_ push: [String: Any]) {
        let quiet = push["quiet"] as? Bool ?? false, collapse = push["collapse"] as? String
        Task {
            do {
                let sent = try await link?.call("push", ["args": push]) as? [String: Any]
                for left in sent?["fallback"] as? [[String: Any]] ?? [] {
                    guard let token = left["token"] as? String, let payload = left["payload"] as? [String: Any] else { continue }
                    APNs.send(payload, to: token, collapse: collapse, quiet: quiet)
                }
            } catch { Log.write("phones: zerod didn't push, \(error)") }
        }
    }

    /// Gone from zerod's devices: its links close, and it can't connect again.
    func remove(_ device: PairedDevice) {
        Task {
            do { try await link?.removeDevice(key: device.key) } catch { Log.write("phones: zerod didn't remove \(device.name), \(error)") }
            await sync()
        }
    }

    /// zerod's requests for what only the app answers (DeviceOps), on a connection of their own, read on a thread of
    /// its own as a socket is: connected again whenever zerod restarts.
    private func serveDevices() {
        Thread.detachNewThread {
            while true {
                if let socket = try? UnixSocket.connect(path: ZerodLink.socket) {
                    let writes = NSLock()
                    let answer: @Sendable (Data) -> Void = { line in
                        writes.lock()
                        try? socket.write(line: String(decoding: line, as: UTF8.self))
                        writes.unlock()
                    }
                    try? socket.write(line: #"{"id":"serveDevices","op":"serveDevices"}"#)
                    while let line = socket.readLine() {
                        guard let event = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any],
                            event["event"] as? String == "deviceOp", let request = event["request"] as? [String: Any]
                        else { continue }
                        DeviceAnswers.queue.async { DeviceAnswers.answer(request, ticket: event["ticket"] ?? NSNull(), reply: answer) }
                    }
                    socket.close()
                }
                Thread.sleep(forTimeInterval: 2)
            }
        }
    }
}

/// The device ops the app answers for zerod (DeviceOps; zerod has checked the device's level already), one at a time
/// off the main thread: a request for the main thread's models waits on it (`DispatchQueue.main.sync`).
private enum DeviceAnswers {
    static let queue = DispatchQueue(label: "zero.devices")

    static func answer(_ request: [String: Any], ticket: Any, reply: @escaping @Sendable (Data) -> Void) {
        let op = request["op"] as? String ?? ""
        let say = { (fields: [String: Any]) in
            if let line = try? JSONSerialization.data(withJSONObject: [
                "op": "deviceAnswer", "args": fields.merging(["ticket": ticket]) { a, _ in a },
            ]) {
                reply(line)
            }
        }
        if op == "mcpServers" {
            // The MCP servers once the Mac has looked: zerod's own list has their values.
            Task { @MainActor in say(["result": await Phones.shared.mcpServers?() ?? []]) }
            return
        }
        if let result = answered(request, op) { say(["result": result]) } else { say(["error": "The Mac couldn't answer \(op)"]) }
    }

    /// The device's own requests: an image it sends (kept where zerod can read it, its path given back), the projects a
    /// new task can start in, and the rest of DeviceOps's table but pushToken (zerod's own).
    private static func answered(_ request: [String: Any], _ op: String) -> Any? {
        switch op {
        case "upload":
            guard let data = (request["data"] as? String).flatMap({ Data(base64Encoded: $0) }) else { return nil }
            let name = URL(fileURLWithPath: request["name"] as? String ?? "image.jpg").lastPathComponent
            let folder = Paths.dir.appendingPathComponent("uploads")
            let file = folder.appendingPathComponent(UUID().uuidString.prefix(8) + "-" + name)
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            guard (try? data.write(to: file)) != nil else { return nil }
            return file.path
        case "uploadPart", "uploadDone":
            // A video in parts (ZerodLink.Upload): kept where zerod reads it, as an image is.
            return ZerodLink.Upload.answer(request, in: Paths.dir.appendingPathComponent("uploads"))
        case "downloadPart":
            // A message's video, in parts, for the phone to play (ZerodLink.Download): videos only, under readableRoots.
            return ZerodLink.Download.answer(request, under: readableRoots())
        case "name":
            // The Mac's own name (System Settings › General › Sharing), for the phone to say which it's paired with.
            return Host.current().localizedName ?? "your Mac"
        case "projects":
            return Projects.folders
        case "home":
            // Where this Mac keeps what Zero makes: a joined Mac tells its tasks' own folders (in ~/Zero) by it.
            return Joined.Home(home: NSHomeDirectory(), zero: Paths.dir.path).answer
        case "image":
            // An image in a message (an upload, a screenshot), or a video's first frame (one the phone sent with no
            // stills): a JPEG of it no bigger than asked, for the phone to show. Only images and videos are read.
            guard let path = request["path"] as? String, ZerodLink.Download.readable(path, under: readableRoots()) else { return nil }
            let side = min(request["side"] as? Int ?? 600, 2400)
            guard let image = videoFrame(path, side: side) ?? picture(path, side: side),
                let jpeg = NSBitmapImageRep(cgImage: image).representation(using: .jpeg, properties: [.compressionFactor: 0.8])
            else { return nil }
            return jpeg.base64EncodedString()
        case "looked":
            // A task opened on the phone: its notification goes from the Mac (and the other phones) too.
            guard let session = request["session"] as? String else { return nil }
            UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: [session])
            DispatchQueue.main.async { MainActor.assumeIsolated { Phones.shared.clear([session]) } }
            return NSNull()
        case "sidebar":
            // How the Mac's sidebar orders tasks, for the phone to order them the same way. Which workspace each shows
            // is its own: one task watched on the phone, another worked on at the Mac.
            let defaults = UserDefaults.standard
            return [
                "sort": defaults.string(forKey: "taskSort") ?? BoardRow.Sort.state.rawValue,
                "order": defaults.string(forKey: "taskOrder") ?? "",
            ]
        case "models":
            // A provider's models as the Mac's selector offers them, from its CLI's own cache.
            guard let provider = (request["provider"] as? String).flatMap(Provider.init(rawValue:)) else { return nil }
            // The selector's lists are the main thread's; waited for here.
            let catalogue = DispatchQueue.main.sync { MainActor.assumeIsolated { ComposerRows.catalogue(provider) } }
            return catalogue.map { model in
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
    }

    /// What a phone may read files under, whatever its level: Zero's own folder (uploads, runs' output) and the folder of
    /// each task zerod has. Asked of the main thread's copy, as `models` is.
    static func readableRoots() -> [String] {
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
    /// The device (its key) or joined Mac ("mac:" and its id) whose Remove… or Leave… was picked, asking again in its
    /// row (as Accounts does).
    @State private var removing: String?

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
                                })
                        )
                        .tip("It passes your devices' messages to this Mac, end-to-end encrypted: it can't read them.")
                    }
                }
            }
            // Pairing as Accounts adds an account: a quiet button by the heading, its steps in a dialog.
            SettingsSection(
                title: "Paired",
                accessory: AnyView(
                    GhostButton(title: "Add device…", icon: "plus", open: pairing) { pairing = true }
                        .disabled(phones.relay.isEmpty).tip(phones.relay.isEmpty ? "Set a relay first" : ""))
            ) {
                Rows {
                    ForEach(phones.devices, id: \.key) { device in
                        let added = phones.added[device.key] ?? .now
                        SettingRow(
                            picture: Nucleo.image(device.kind == .mac ? "monitor" : "mobile", size: 18).map(Image.init(nsImage:)),
                            title: device.name, detail: "Paired " + When.stamp(added)
                        ) {
                            // Its level, the row's own control; Remove… in its ⋯, as Accounts has it, asking again in place.
                            if removing == device.key {
                                RowConfirm(
                                    action: "Remove", tip: "It has to be paired again to come back", cancel: { removing = nil },
                                    confirm: {
                                        removing = nil
                                        phones.remove(device)
                                    })
                            } else {
                                HStack(spacing: 6) {
                                    LevelChoice(
                                        id: "device.level.\(device.key)",
                                        level: Binding(get: { device.level }, set: { phones.setLevel($0, of: device) })
                                    )
                                    RowMoreMenu(id: "device-\(device.key)") {
                                        [[("remove", "Remove…", "trash", { removing = device.key })]]
                                    }
                                    .padding(.trailing, -8)
                                }
                            }
                        }
                    }
                    if phones.devices.isEmpty {
                        // A row's height: the first device to arrive moves nothing.
                        Text("None yet").font(.system(size: 13)).foregroundStyle(.secondary)
                            .frame(maxWidth: .infinity, alignment: .leading).frame(height: 58)
                    }
                }
            }
            otherMacs
        }
        .zeroDialog(isPresented: $editing) { RelaySheet(address: phones.relay == Phones.hosted ? "" : phones.relay) { phones.relay = $0 } }
        .zeroDialog(isPresented: $pairing) { PairDevice() }
        .zeroDialog(isPresented: $joining) { JoinMac() }
    }

    /// Other Macs this one joined, to show and steer their tasks; whose agents the app uses.
    private var otherMacs: some View {
        SettingsSection(
            title: "Other Macs", accessory: AnyView(GhostButton(title: "Enter a code…", icon: "plus", open: joining) { joining = true })
        ) {
            Rows {
                // A choice only once there's another Mac to choose.
                if joined.isEmpty {
                    Text("None yet").font(.system(size: 13)).foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading).frame(height: 58)
                } else {
                    SettingRow(title: "Tasks from", detail: "Whose tasks this window shows, and where new ones run.") {
                        SettingChoice(
                            id: "agents", choices: [[("This Mac", "")] + joined.map { ($0.name, $0.mac) }],
                            selection: Binding(get: { agents ?? "" }, set: { use($0.isEmpty ? nil : $0) }))
                    }
                }
                ForEach(joined) { mac in
                    SettingRow(
                        picture: Nucleo.image("monitor", size: 18).map(Image.init(nsImage:)), title: mac.name, detail: state(of: mac)
                    ) {
                        if removing == "mac:" + mac.mac {
                            RowConfirm(
                                action: "Leave", tip: "Joining it again takes a new code", cancel: { removing = nil },
                                confirm: {
                                    removing = nil
                                    if agents == mac.mac { use(nil) }
                                    Joined.leave(mac.mac)
                                    joined = Joined.macs
                                })
                        } else {
                            RowMoreMenu(id: "mac-\(mac.mac)") { [[("leave", "Leave…", "circle-xmark", { removing = "mac:" + mac.mac })]] }
                                .padding(.trailing, -8)
                        }
                    }
                }
            }
        }
    }

    private func state(of mac: JoinedMac) -> String {
        guard agents == mac.mac else { return "Joined" }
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
        case .off: phones.relay.isEmpty ? "Not connected: no relay set" : "Not connected"
        case .connecting: "Connecting…"
        case .connected: "Connected: your devices can reach this Mac, with Zero open or not"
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

    /// With the Mac's own key: what zerod's relay couldn't send (it has no push key, or there's no relay).
    static func send(_ payload: [String: Any], to token: String, collapse: String?, quiet: Bool) {
        guard let body = try? JSONSerialization.data(withJSONObject: payload) else { return }
        queue.async { post(body, to: token, collapse: collapse, quiet: quiet) }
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

/// When a phone last asked something of the Mac (its app open and in use: it asks nothing in the background), as
/// zerod's tunnel heard it.
enum PhoneUse {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var at = Date.distantPast
    static func heard(_ when: Date) { lock.lock(); at = max(at, when); lock.unlock() }
    static var last: Date { lock.lock(); defer { lock.unlock() }; return at }
}

/// Your own relay's address, in a dialog: the one Settings › Devices' relay chip offers instead of Zero's.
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
            PromptField(prompt: "wss://zero-relay.you.workers.dev", text: $address, label: "Relay address", dialog: true).onSubmit(save)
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

/// Pairing with another Mac from this side: its pair link pasted (Settings › Devices › Add device there, then Copy),
/// the check code both Macs show, then Pair on both. Neither keeps the other until both have said Pair.
private struct JoinMac: View {
    @Environment(\.closeDialog) private var dismiss
    @State private var link = ""
    /// What the other Mac can do on this one.
    @State private var level = DeviceLevel.owner
    @State private var pairing: (id: String, check: String, name: String)?
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            if let pairing {
                DialogTitle(
                    text: "Pair with \(pairing.name)",
                    detail: "Check that \(pairing.name) shows the same code, then choose Pair on both Macs."
                )
                Text(Self.spaced(pairing.check)).font(.system(size: 28, weight: .medium, design: .monospaced)).frame(height: 40)
            } else {
                DialogTitle(
                    text: "Enter another Mac's code",
                    detail: "On the other Mac, open Settings › Devices, choose Add device…, then Copy its link and paste it here."
                )
                PromptField(prompt: "zero://pair?relay=…", text: $link, label: "The other Mac's link", dialog: true).onSubmit(start)
                    .firstField()
                DialogPart(title: "What it can do on this Mac") { LevelChoice(id: "join.level", level: $level) }
            }
            // Its line kept, so nothing moves when it says what went wrong.
            Text(problem ?? " ").font(.system(size: 12)).foregroundStyle(Theme.errorText).lineLimit(2).frame(height: 32, alignment: .top)
            HStack {
                Spacer()
                DialogButton(title: "Cancel") { cancel() }
                if pairing != nil {
                    DialogButton(title: busy ? "Waiting for the other Mac…" : "Pair", kind: .primary, enabled: !busy, action: confirm)
                } else {
                    DialogButton(
                        title: busy ? "Connecting…" : "Next", kind: .primary, enabled: !busy && Tunnel.Invite(link: trimmed) != nil,
                        action: start)
                }
            }
        }
        .frame(width: 420)
    }

    /// 482913 as 482 913, as both Macs show it.
    static func spaced(_ check: String) -> String { String(check.prefix(3)) + " " + String(check.dropFirst(3)) }

    private var trimmed: String { link.trimmingCharacters(in: .whitespacesAndNewlines) }

    private func start() {
        guard !busy, Tunnel.Invite(link: trimmed) != nil else { return }
        busy = true
        problem = nil
        Task {
            do { pairing = try await Phones.shared.pair(with: trimmed, level: level) } catch {
                problem = (error as? ZerodError)?.message ?? error.localizedDescription
            }
            busy = false
        }
    }

    private func confirm() {
        guard let pairing, !busy else { return }
        busy = true
        Task {
            if let why = await Phones.shared.confirm(pairing.id, true) {
                problem = why
                self.pairing = nil
            } else {
                dismiss()
            }
            busy = false
        }
    }

    private func cancel() {
        if let pairing { Task { _ = await Phones.shared.confirm(pairing.id, false) } }
        dismiss()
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
    /// The devices paired when the code was made: one more is the one that just paired.
    @State private var before: Set<String> = []
    /// Pair said for a Mac pairing with the code, waiting for it to say Pair too; and why it didn't pair.
    @State private var confirming = false
    @State private var problem: String?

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
        .onChange(of: phones.devices.map(\.key)) { _, keys in if step == 1, !Set(keys).subtracting(before).isEmpty { step = 2 } }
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
            HStack(alignment: .top, spacing: 18) {
                if let mac = phones.pairings.first { macPairing(mac) } else { scanCode }
            }
            // The same code as a link, for a device that pastes it rather than scanning (a Mac, a simulator).
            HStack(spacing: 6) {
                Text(phones.invite?.link ?? " ").lineLimit(1).truncationMode(.middle).cutTip(phones.invite?.link ?? " ")
                    .font(.system(size: 11.5, design: .monospaced)).foregroundStyle(.secondary).textSelection(.enabled)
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
                            .font(.system(size: 12)).monospacedDigit().foregroundStyle(left == 0 ? Theme.errorText : .secondary)
                    }
                    Spacer(minLength: 0)
                    GhostButton(title: "New code", icon: "arrow-rotate-clockwise:glyph") { newCode() }
                }
                .frame(height: 188, alignment: .top)
            }
        }
        .frame(height: 188, alignment: .top)
    }

    /// A Mac entered this code: its check code, and Pair or Cancel here (it says Pair there too).
    private func macPairing(_ mac: Phones.Pairing) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            DialogTitle(text: "Pair with \(mac.name)", detail: "Check that \(mac.name) shows the same code, then choose Pair on both Macs.")
            Text(JoinMac.spaced(mac.check)).font(.system(size: 28, weight: .medium, design: .monospaced)).frame(height: 40)
            Text(problem ?? " ").font(.system(size: 12)).foregroundStyle(Theme.errorText).lineLimit(2).frame(height: 32, alignment: .top)
            HStack {
                DialogButton(title: "Cancel") { decide(mac, false) }
                DialogButton(title: confirming ? "Waiting for \(mac.name)…" : "Pair", kind: .primary, enabled: !confirming) {
                    decide(mac, true)
                }
            }
        }
        .frame(height: 188, alignment: .top)
    }

    private func decide(_ mac: Phones.Pairing, _ ok: Bool) {
        confirming = ok
        problem = nil
        Task {
            let why = await phones.confirm(mac.id, ok)
            if ok { problem = why }
            confirming = false
        }
    }

    private var paired: some View {
        let phone = phones.devices.first { !before.contains($0.key) }
        return DialogTitle(
            text: "\(phone?.name ?? "Your device") is paired",
            detail:
                "It reaches this Mac through the relay, or straight on the same network, at \(level.title). Change its level or remove it on this page any time."
        )
    }

    private func newCode() { before = Set(phones.devices.map(\.key)); phones.addDevice(level: level); codeAt = .now }

    private func close() { phones.invite = nil; dismiss() }
}

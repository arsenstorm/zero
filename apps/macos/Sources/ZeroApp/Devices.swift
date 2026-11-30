import AppKit
import SwiftUI
import ZeroCore

/// Settings › Devices' one list and Add device (build-dev/mesh/devices-prd.md): this Mac's network (zerod's mesh,
/// server/machines.rs), the phones and Macs paired the old way (Phones), the Macs joined the old way (Joined), one row
/// each by tunnel Mac id (DeviceRows). Adding and removing are the user's alone, here: the network's write ops are
/// Zero.app's only. Read again on zerod's "machines" notice, and every 3 s while the page shows, as a link coming up
/// or going says nothing.
@MainActor @Observable final class Network {
    static let shared = Network()

    struct Invite: Equatable {
        let link: String
        let until: Date
    }
    /// Zero Dev's gallery and checks: members, devices, pairings and both codes shown without a network or a tunnel.
    /// Set, zerod's are left aside (its refusals still come from zerod).
    struct Seed {
        var members: [DeviceRows.Member]
        var devices: [DeviceRows.Device]?
        var joined: [JoinedMac]?
        var pairings: [DeviceRows.Waiting] = []
        var invite: Invite?
        var code: Tunnel.Invite?
    }

    private(set) var members: [DeviceRows.Member] = []
    /// Macs pairing through the network, waiting on this Mac's user.
    private(set) var pairings: [DeviceRows.Waiting] = []
    private(set) var joined = Joined.macs
    /// The joined Mac whose tasks show here, by id.
    private(set) var showing = Joined.agents
    /// Why a Remove failed, by row: its second line until the next read.
    private(set) var unremoved: [String: String] = [:]
    /// Add device's dialog. Closed, the pairing it showed is declined (unless Add was said) and its codes dropped.
    var adding = false {
        didSet { if oldValue, !adding { closed() } }
    }
    /// This Mac's network link while the dialog shows: each one made is another code on offer, for five minutes.
    private(set) var invite: Invite?
    /// When the phone's code was made: made again after five minutes, as zerod keeps it no longer.
    private(set) var codeAt: Date?
    private(set) var problem: String?
    /// Another Mac's link being taken, or Add said and waiting on the other Mac.
    enum Busy { case taking, adding }
    private(set) var busy: Busy?
    /// The pairing a row's Check… opened the dialog at, and one this Mac started from an old Mac code.
    private var picked: String?
    private var started: DeviceRows.Waiting?
    /// The devices paired when the dialog opened: one more is the one just added.
    private var before: Set<String> = []
    @ObservationIgnored var link: ZerodLink? {
        didSet { Task { await read() } }
    }
    @ObservationIgnored var devSeed: Seed? {
        didSet { if DevBuild.on { Task { await read() } } }
    }

    private var phones: Phones { .shared }

    /// Every Mac waiting on this Mac's user to check its code: through the network, or the old way with this Mac's code.
    var waiting: [DeviceRows.Waiting] {
        pairings
            + phones.pairings.map { DeviceRows.Waiting(id: $0.id, name: $0.name, machine: nil, network: false, check: $0.check) }
    }

    /// The pairing the dialog checks: the one this Mac started, the one picked, else the first waiting.
    var shown: DeviceRows.Waiting? {
        started ?? waiting.first { $0.id == picked } ?? waiting.first
    }

    /// The device that paired while the dialog showed, by its name.
    var added: String? {
        guard adding, shown == nil else { return nil }
        return phones.devices.first { !before.contains($0.key) }?.name
    }

    var rows: [DeviceRows.Row] {
        DeviceRows.rows(
            members: members, devices: devSeed?.devices ?? phones.listed, joined: devSeed?.joined ?? joined, showing: showing,
            waiting: waiting,
            thisMac: Host.current().localizedName ?? "This Mac")
    }

    func read() async {
        joined = Joined.macs
        showing = Joined.agents
        if DevBuild.on, let devSeed {
            members = devSeed.members
            pairings = devSeed.pairings
            return
        }
        guard let said = try? await link?.call("machines") as? [String: Any] else { return }
        unremoved = [:]
        members = (said["members"] as? [[String: Any]] ?? []).compactMap { m in
            guard let id = m["machine"] as? String else { return nil }
            return DeviceRows.Member(
                machine: id, name: m["name"] as? String, me: m["me"] as? Bool ?? false, linked: m["linked"] as? Bool ?? false,
                mac: m["mac"] as? String)
        }
        let shownBefore = shown
        pairings = (said["pairings"] as? [[String: Any]] ?? []).compactMap { p in
            guard let id = p["pairing"] as? String, let check = p["check"] as? String else { return nil }
            return DeviceRows.Waiting(id: id, name: nil, machine: p["machine"] as? String, network: true, check: check)
        }
        .sorted { $0.id < $1.id }
        // The network pairing the dialog showed ended without Add from here (or Add failed): its code is spent.
        if adding, busy == nil, let shownBefore, shownBefore.network, !pairings.contains(shownBefore) {
            problem = problem ?? "The other Mac cancelled or ran out of time. Start again on both Macs."
            newInvite()
        }
    }

    /// Read every 3 s until cancelled (the page's `.task`).
    func watch() async {
        while !Task.isCancelled {
            await read()
            await phones.sync()
            try? await Task.sleep(for: .seconds(3))
        }
    }

    /// Add device… : the dialog, with this Mac's codes; at the code check of `pairing`, a row's Check… .
    func open(at pairing: DeviceRows.Waiting? = nil) {
        problem = nil
        picked = pairing?.id
        before = Set(phones.devices.map(\.key))
        adding = true
        newInvite()
        newCode()
    }

    func newInvite() {
        if DevBuild.on, let devSeed {
            invite = devSeed.invite
            if invite != nil { return }
        }
        Task {
            do {
                let said = try await call("machineInvite")
                guard let link = said["link"] as? String, let until = said["until"] as? Double else { return }
                invite = Invite(link: link, until: Date(timeIntervalSince1970: until))
            } catch { problem = problem ?? Self.words(error) }
        }
    }

    /// The phone's code, at Work: a phone is Work plus its own few ops (devices.rs), whatever its code says.
    func newCode() {
        codeAt = .now
        if DevBuild.on, let code = devSeed?.code { phones.invite = code } else { phones.addDevice() }
    }

    /// What the field takes: another Mac's network link, or an old Mac code.
    static func takes(_ text: String) -> Bool { network(text) || Tunnel.Invite(link: text) != nil }
    private static func network(_ text: String) -> Bool { text.hasPrefix("zero://pair?") && text.contains("kind=machine") }

    /// Another Mac's link or code, entered here: once its zerod takes it, both Macs show the code to check.
    func take(_ text: String) {
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard busy == nil, Self.takes(text) else { return }
        busy = .taking
        problem = nil
        Task {
            do {
                if Self.network(text) {
                    _ = try await call("machineTake", ["link": text])
                } else {
                    let pairing = try await phones.pair(with: text)
                    started = DeviceRows.Waiting(id: pairing.id, name: pairing.name, machine: nil, network: false, check: pairing.check)
                }
            } catch { problem = Self.words(error) }
            busy = nil
            await read()
        }
    }

    /// Add (or Cancel) for the pairing shown: once said, zerod takes no other word for it. Added, the dialog closes.
    func decide(_ pairing: DeviceRows.Waiting, _ ok: Bool) {
        guard busy != .adding else { return }
        busy = ok ? .adding : nil
        problem = nil
        Task {
            var why: String?
            if pairing.network {
                do { _ = try await call("machineConfirm", ["pairing": pairing.id, "ok": ok]) } catch { why = Self.words(error) }
            } else {
                why = await phones.confirm(pairing.id, ok)
            }
            busy = nil
            if pairing == started { started = nil }
            if pairing.id == picked { picked = nil }
            if ok, why == nil { adding = false }
            if ok { problem = why }
            await read()
        }
    }

    /// Everything the row is, removed: from the network first (a refusal stops there, on its row), then its old
    /// pairing and the Mac joined, so it doesn't come back as a Mac not in this network yet.
    func remove(_ row: DeviceRows.Row) {
        Task {
            if let member = row.member {
                do { _ = try await call("machineRemove", ["machine": member]) } catch {
                    await read()
                    unremoved[row.id] = Self.words(error)
                    return
                }
            }
            if let key = row.device, let device = phones.devices.first(where: { $0.key == key }) { phones.remove(device) }
            if let mac = row.joined {
                if showing == mac { show(nil) }
                Joined.leave(mac)
            }
            await read()
        }
    }

    /// Whose tasks the window shows: a joined Mac's, or this Mac's (nil).
    func show(_ mac: String?) {
        (NSApp.delegate as? AppDelegate)?.useAgents(of: mac)
        showing = Joined.agents
    }

    private func closed() {
        if busy != .adding, let shown { decide(shown, false) }
        started = nil
        picked = nil
        invite = nil
        codeAt = nil
        phones.invite = nil
        problem = nil
    }

    private func call(_ op: String, _ args: [String: Any] = [:]) async throws -> [String: Any] {
        guard let link else { throw ZerodError(message: "Not connected to zerod") }
        return try await link.call(op, ["args": args]) as? [String: Any] ?? [:]
    }

    private static func words(_ error: Error) -> String { (error as? ZerodError)?.message ?? error.localizedDescription }

    /// 482913 as 482 913, as both Macs show it.
    static func spaced(_ check: String) -> String { String(check.prefix(3)) + " " + String(check.dropFirst(3)) }
}

/// Settings › Devices' list: one row a device, This Mac first, then Macs, then phones.
struct DevicesSection: View {
    @Bindable private var network = Network.shared
    @Bindable private var phones = Phones.shared
    @State private var removing: String?

    var body: some View {
        SettingsSection(
            title: "In this network",
            accessory: AnyView(
                GhostButton(title: "Add device…", icon: "plus", open: network.adding) { network.open() }
                    .disabled(phones.relay.isEmpty).tip(phones.relay.isEmpty ? "Choose a relay first" : ""))
        ) {
            Rows {
                ForEach(network.rows) { row in
                    SettingRow(
                        picture: Nucleo.image(row.kind == .mac ? "monitor" : "mobile", size: 18).map(Image.init(nsImage:)), title: row.name,
                        detail: network.unremoved[row.id] ?? row.detail
                    ) { control(row) }
                }
            }
        }
        .zeroDialog(isPresented: $network.adding) { AddDevice() }
    }

    @ViewBuilder private func control(_ row: DeviceRows.Row) -> some View {
        if let waiting = row.waiting {
            DialogButton(title: "Check…", size: .compact) { network.open(at: waiting) }
        } else if removing == row.id {
            RowConfirm(
                action: "Remove",
                tip: row.kind == .phone
                    ? "It can't reach the network until you add it again." : "It leaves the network. To add it again, use a new link.",
                cancel: { removing = nil },
                confirm: {
                    removing = nil
                    network.remove(row)
                })
        } else if !row.me {
            RowMoreMenu(id: "device-\(row.id)") {
                let tasks: [(id: String, title: String, icon: String, run: () -> Void)] =
                    row.joined.map { mac in
                        network.showing == mac
                            ? [("tasks", "Show this Mac's tasks", "monitor", { network.show(nil) })]
                            : [("tasks", "Show its tasks here", "monitor", { network.show(mac) })]
                    } ?? []
                return [tasks, [("remove", "Remove…", "trash", { removing = row.id })]].filter { !$0.isEmpty }
            }
            .padding(.trailing, -8)
        }
    }
}

/// Add device: this Mac's QR code for an iPhone and its link for a Mac, one field for another Mac's link or an old
/// Mac code; then the code both Macs show, and Add on both; or the phone that was added. One size for every step.
private struct AddDevice: View {
    @Bindable private var network = Network.shared
    @Bindable private var phones = Phones.shared
    @State private var text = ""
    @State private var copied = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Group {
                if let pairing = network.shown {
                    check(pairing)
                } else if let added = network.added {
                    DialogTitle(text: "\(added) was added.")
                } else {
                    offer
                }
            }
            .frame(height: 236, alignment: .top)
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                FormError(text: network.problem)
                Spacer(minLength: 12)
                if let pairing = network.shown {
                    DialogButton(title: "Cancel", enabled: network.busy != .adding) { network.adding = false }
                    DialogButton(
                        title: network.busy == .adding ? "Waiting for the other Mac…" : "Add", kind: .primary,
                        enabled: network.busy == nil
                    ) { network.decide(pairing, true) }
                } else {
                    DialogButton(title: "Done", kind: .primary) { network.adding = false }
                }
            }
        }
        .frame(width: FormDialog.width)
        // Each code made again in place as it ends.
        .task(id: network.invite?.until) {
            guard let until = network.invite?.until else { return }
            try? await Task.sleep(for: .seconds(max(0, until.timeIntervalSinceNow)))
            if !Task.isCancelled, network.adding { network.newInvite() }
        }
        .task(id: network.codeAt) {
            guard network.codeAt != nil else { return }
            try? await Task.sleep(for: .seconds(300))
            if !Task.isCancelled, network.adding { network.newCode() }
        }
    }

    private var trimmed: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var offer: some View {
        VStack(alignment: .leading, spacing: 14) {
            DialogTitle(text: "Add a device")
            HStack(alignment: .top, spacing: 16) {
                Group {
                    if let code = phones.invite.flatMap({ QRCode.image($0.link) }) {
                        Image(nsImage: code).interpolation(.none).resizable()
                    } else {
                        Color.clear
                    }
                }
                .frame(width: 120, height: 120).padding(8).background(.white, in: RoundedRectangle(cornerRadius: 10))
                VStack(alignment: .leading, spacing: 8) {
                    Text("On an iPhone: open Zero and scan this code.")
                    Text("On a Mac: open Zero › Settings › Devices, choose Add device…, and paste this link.")
                    Spacer(minLength: 0)
                    linkRow
                }
                .font(.system(size: 12.5)).fixedSize(horizontal: false, vertical: true)
                .frame(height: 136, alignment: .top)
            }
            DialogPart(title: "Have a link from another Mac?") {
                HStack(spacing: 8) {
                    PromptField(prompt: "Paste its link", text: $text, label: "Another Mac's link", dialog: true)
                        .onSubmit { network.take(trimmed) }
                    DialogButton(
                        // One title: a longer one while it connects would narrow the field.
                        title: "Next",
                        enabled: network.busy == nil && Network.takes(trimmed)
                    ) { network.take(trimmed) }
                }
            }
        }
    }

    /// This Mac's link, its time left and Copy.
    private var linkRow: some View {
        HStack(spacing: 6) {
            Text(network.invite?.link ?? " ").lineLimit(1).truncationMode(.middle).cutTip(network.invite?.link ?? " ")
                .font(.system(size: 11.5, design: .monospaced)).foregroundStyle(.secondary).textSelection(.enabled)
            Spacer(minLength: 0)
            if let until = network.invite?.until {
                TimelineView(.periodic(from: .zeroBeat, by: 1)) { context in
                    let left = max(0, Int(until.timeIntervalSince(context.date)))
                    Text(String(format: "%d:%02d", left / 60, left % 60)).font(.system(size: 12)).monospacedDigit()
                        .foregroundStyle(.secondary).tip("Time left on this link")
                }
            }
            GhostButton(title: copied ? "Copied" : "Copy", icon: copied ? "check" : "copy", sizedFor: "Copied") {
                guard let link = network.invite?.link else { return }
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(link, forType: .string)
                copied = true
                Task {
                    try? await Task.sleep(for: .seconds(1.5))
                    copied = false
                }
            }
            .disabled(network.invite == nil)
        }
        .frame(height: 26)
    }

    private func check(_ pairing: DeviceRows.Waiting) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            DialogTitle(text: "Check the code", detail: "Check that the other Mac shows the same code, then choose Add on both Macs.")
            Text(Network.spaced(pairing.check)).font(.system(size: 28, weight: .medium, design: .monospaced)).frame(height: 40)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }
}

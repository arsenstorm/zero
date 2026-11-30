import AppKit
import SwiftUI
import ZeroCore

/// The machines in this Mac's network (zerod's mesh, server/machines.rs), each fully trusted: added and removed by the
/// user alone, here (the four write ops are Zero.app's only). Read again on zerod's "machines" notice, and every 3 s
/// while Settings › Devices shows, as a link coming up or going says nothing.
@MainActor @Observable final class Machines {
    static let shared = Machines()

    struct Machine: Equatable, Identifiable {
        let id: String
        let name: String?
        let me: Bool
        let linked: Bool
    }
    /// A pairing waiting on this Mac's user, on both Macs: the check code both show.
    struct Pairing: Equatable, Identifiable {
        let id: String
        let check: String
    }
    struct Invite: Equatable {
        let link: String
        let until: Date
    }
    /// Zero Dev's gallery and checks: machines, pairings and an invite shown without a network. Set, zerod's are left
    /// aside (its refusals still come from zerod).
    struct Seed {
        var machines: [Machine]
        var pairings: [Pairing] = []
        var invite: Invite?
    }

    private(set) var machines: [Machine] = []
    private(set) var pairings: [Pairing] = []
    /// Why a Remove failed, by machine: its row's second line until the next read.
    private(set) var unremoved: [String: String] = [:]
    /// Add machine's dialog. Closed, the pairing it showed is declined (unless Add was said) and its link dropped.
    var adding = false {
        didSet { if oldValue, !adding { closed() } }
    }
    /// This Mac's link while the dialog shows: each one made is another code on offer, for five minutes.
    private(set) var invite: Invite?
    private(set) var problem: String?
    /// Another Mac's link being taken (until that Mac's zerod takes its code), or Add said and waiting on the other Mac.
    enum Busy { case taking, adding }
    private(set) var busy: Busy?
    @ObservationIgnored var link: ZerodLink? {
        didSet { Task { await read() } }
    }
    @ObservationIgnored var devSeed: Seed? {
        didSet { if DevBuild.on { Task { await read() } } }
    }

    func read() async {
        if DevBuild.on, let devSeed {
            machines = devSeed.machines
            pairings = devSeed.pairings
            return
        }
        guard let said = try? await link?.call("machines") as? [String: Any] else { return }
        unremoved = [:]
        let members = (said["members"] as? [[String: Any]] ?? []).compactMap { m -> Machine? in
            guard let id = m["machine"] as? String else { return nil }
            return Machine(id: id, name: m["name"] as? String, me: m["me"] as? Bool ?? false, linked: m["linked"] as? Bool ?? false)
        }
        // This Mac first, then by name: the order holds as names arrive.
        machines = members.sorted { ($0.me ? 0 : 1, $0.title) < ($1.me ? 0 : 1, $1.title) }
        let shown = pairings.first
        pairings = (said["pairings"] as? [[String: Any]] ?? []).compactMap { p in
            guard let id = p["pairing"] as? String, let check = p["check"] as? String else { return nil }
            return Pairing(id: id, check: check)
        }
        .sorted { $0.id < $1.id }
        // The pairing the dialog showed ended without Add from here (or Add failed): its code is spent, so a new link.
        if adding, busy == nil, let shown, !pairings.contains(shown) {
            problem = problem ?? "The other Mac cancelled, or the pairing took longer than five minutes"
            newInvite()
        }
    }

    /// Read every 3 s until cancelled (the page's `.task`).
    func watch() async {
        while !Task.isCancelled {
            await read()
            try? await Task.sleep(for: .seconds(3))
        }
    }

    /// Add machine… : the dialog, with a link of this Mac's.
    func open() {
        problem = nil
        adding = true
        newInvite()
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

    /// Another Mac's link, entered here: once its zerod takes the code, both Macs show the check code (`pairings`).
    func take(_ link: String) {
        guard busy == nil else { return }
        busy = .taking
        problem = nil
        Task {
            do { _ = try await call("machineTake", ["link": link.trimmingCharacters(in: .whitespacesAndNewlines)]) } catch {
                problem = Self.words(error)
            }
            busy = nil
            await read()
        }
    }

    /// Add (or Cancel) for the pairing shown: once said, zerod takes no other word for it. Added, the dialog closes.
    func decide(_ pairing: Pairing, _ ok: Bool) {
        guard busy != .adding else { return }
        busy = ok ? .adding : nil
        problem = nil
        Task {
            var why: String?
            do { _ = try await call("machineConfirm", ["pairing": pairing.id, "ok": ok]) } catch { why = Self.words(error) }
            if ok, why == nil { adding = false }
            if ok { problem = why }
            busy = nil
            await read()
        }
    }

    func remove(_ machine: Machine) {
        Task {
            var why: String?
            do { _ = try await call("machineRemove", ["machine": machine.id]) } catch { why = Self.words(error) }
            await read()
            if let why { unremoved[machine.id] = why }
        }
    }

    private func closed() {
        if busy != .adding, let pairing = pairings.first { decide(pairing, false) }
        invite = nil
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

extension Machines.Machine {
    /// Its name as its Mac says it (System Settings › Sharing), else the start of its key until it does.
    var title: String { name.flatMap { $0.isEmpty ? nil : $0 } ?? "Mac " + id.prefix(6) }
    var detail: String { me ? "This Mac" : linked ? "Linked" : "Not linked" }
}

/// Settings › Devices' Machines: this Mac's network, a pairing waiting on the user, Add machine… and Remove… .
/// Shown once the mesh has opened (it lists this Mac at least).
struct MachinesSection: View {
    @Bindable private var machines = Machines.shared
    @State private var removing: String?

    var body: some View {
        if !machines.machines.isEmpty {
            SettingsSection(
                title: "Machines",
                accessory: AnyView(GhostButton(title: "Add machine…", icon: "plus", open: machines.adding) { machines.open() })
            ) {
                Rows {
                    // One that came with the dialog closed (closing it declines the one it shows): checked and added from here.
                    ForEach(machines.pairings) { pairing in
                        SettingRow(
                            picture: Nucleo.image("monitor", size: 18).map(Image.init(nsImage:)), title: "A Mac to add",
                            detail: "Check code " + Machines.spaced(pairing.check)
                        ) {
                            DialogButton(title: "Check…", size: .compact) { machines.adding = true }
                        }
                    }
                    ForEach(machines.machines) { machine in
                        SettingRow(
                            picture: Nucleo.image("monitor", size: 18).map(Image.init(nsImage:)), title: machine.title,
                            detail: machines.unremoved[machine.id] ?? machine.detail
                        ) {
                            if removing == machine.id {
                                RowConfirm(
                                    action: "Remove", tip: "It has to be added again to come back", cancel: { removing = nil },
                                    confirm: {
                                        removing = nil
                                        machines.remove(machine)
                                    })
                            } else if !machine.me {
                                RowMoreMenu(id: "machine-\(machine.id)") {
                                    [[("remove", "Remove…", "trash", { removing = machine.id })]]
                                }
                                .padding(.trailing, -8)
                            }
                        }
                    }
                }
            }
            .zeroDialog(isPresented: $machines.adding) { AddMachine() }
        }
    }
}

/// Add machine: this Mac's link to copy to the other Mac, or the other Mac's link entered here; then the check code
/// both Macs show, and Add on both. Neither adds the other until both have said Add.
private struct AddMachine: View {
    @Bindable private var machines = Machines.shared
    @State private var link = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            // One height for both steps: nothing below moves as the code arrives.
            Group {
                if let pairing = machines.pairings.first { check(pairing) } else { offer }
            }
            .frame(height: 196, alignment: .top)
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                FormError(text: machines.problem)
                Spacer(minLength: 12)
                if let pairing = machines.pairings.first {
                    DialogButton(title: "Cancel", enabled: machines.busy != .adding) { machines.adding = false }
                    DialogButton(
                        title: machines.busy == .adding ? "Waiting for the other Mac…" : "Add", kind: .primary,
                        enabled: machines.busy == nil
                    ) { machines.decide(pairing, true) }
                } else {
                    DialogButton(title: "Cancel") { machines.adding = false }
                    DialogButton(
                        title: machines.busy == .taking ? "Connecting…" : "Next", kind: .primary,
                        enabled: machines.busy == nil && trimmed.hasPrefix("zero://pair?")
                    ) { machines.take(trimmed) }
                }
            }
        }
        .frame(width: FormDialog.width)
    }

    private var trimmed: String { link.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var offer: some View {
        VStack(alignment: .leading, spacing: 14) {
            DialogTitle(
                text: "Add a machine",
                detail: "Machines in one network trust each other fully: add only your own. Choose Add machine… on the other Mac too."
            )
            DialogPart(title: "This Mac's link, to enter on the other Mac") {
                HStack(spacing: 6) {
                    Text(machines.invite?.link ?? " ").lineLimit(1).truncationMode(.middle).cutTip(machines.invite?.link ?? " ")
                        .font(.system(size: 11.5, design: .monospaced)).foregroundStyle(.secondary).textSelection(.enabled)
                    Spacer(minLength: 0)
                    expiry
                    GhostButton(title: "Copy", icon: "copy") {
                        guard let link = machines.invite?.link else { return }
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(link, forType: .string)
                    }
                    .disabled(machines.invite == nil)
                }
                .frame(height: 26)
            }
            DialogPart(title: "Or the other Mac's link") {
                PromptField(prompt: "zero://pair?…&kind=machine", text: $link, label: "The other Mac's link", dialog: true)
                    .onSubmit { if machines.busy == nil, trimmed.hasPrefix("zero://pair?") { machines.take(trimmed) } }
            }
        }
    }

    /// Time left on this Mac's link; New link once it's spent.
    @ViewBuilder private var expiry: some View {
        if let until = machines.invite?.until {
            TimelineView(.periodic(from: .zeroBeat, by: 1)) { context in
                let left = max(0, Int(until.timeIntervalSince(context.date)))
                if left == 0 {
                    GhostButton(title: "New link", icon: "arrow-rotate-clockwise:glyph") { machines.newInvite() }
                } else {
                    Text(String(format: "%d:%02d", left / 60, left % 60)).font(.system(size: 12)).monospacedDigit()
                        .foregroundStyle(.secondary).tip("Time left on this link")
                }
            }
        }
    }

    private func check(_ pairing: Machines.Pairing) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            DialogTitle(text: "Check the code", detail: "Check that the other Mac shows the same code, then choose Add on both Macs.")
            Text(Machines.spaced(pairing.check)).font(.system(size: 28, weight: .medium, design: .monospaced)).frame(height: 40)
                .frame(maxHeight: .infinity)
        }
    }
}

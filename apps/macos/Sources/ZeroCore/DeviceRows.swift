import Foundation

/// Settings › Devices' one list (build-dev/mesh/devices-prd.md): this Mac, the network's other Macs, the phones added
/// in the network and those paired the old way, the Macs paired or joined the old way, and the Macs waiting for this
/// Mac's user to check their code. A Mac that is several of these is one row, by its tunnel Mac id; a phone, by its
/// tunnel key.
public enum DeviceRows {
    /// A network member, as zerod's `machines` says it: a Mac, or a phone (phase 8) with the tunnel key its old
    /// pairing has (`device`).
    public struct Member: Equatable, Sendable {
        public var machine: String, name: String?, me: Bool, linked: Bool, mac: String?
        public var kind: DeviceKind, device: String?
        public init(
            machine: String, name: String?, me: Bool, linked: Bool, mac: String?, kind: DeviceKind = .mac, device: String? = nil
        ) {
            self.machine = machine; self.name = name; self.me = me; self.linked = linked; self.mac = mac
            self.kind = kind; self.device = device
        }
    }

    /// A device paired the old way, as zerod's `devices` says it.
    public struct Device: Equatable, Sendable {
        public var key: String, name: String, kind: DeviceKind, mac: String?, online: Bool
        public init(key: String, name: String, kind: DeviceKind, mac: String?, online: Bool) {
            self.key = key; self.name = name; self.kind = kind; self.mac = mac; self.online = online
        }
    }

    /// A Mac pairing with this one, waiting for its user to check the code: through the network (`machines`'
    /// pairings) or the old way (the tunnel's).
    public struct Waiting: Equatable, Identifiable, Sendable {
        public var id: String, name: String?, machine: String?, network: Bool, check: String
        public init(id: String, name: String?, machine: String?, network: Bool, check: String) {
            self.id = id; self.name = name; self.machine = machine; self.network = network; self.check = check
        }
    }

    public struct Row: Equatable, Identifiable, Sendable {
        public var id: String
        public var name: String
        public var kind: DeviceKind
        public var detail = ""
        public var me = false
        /// What removing it takes: its network member (machineRemove), its old pairing (by key), the Mac joined.
        public var member: String?
        public var device: String?
        public var joined: String?
        public var waiting: Waiting?
    }

    public static let waitingDetail = "Waiting for you to check its code"

    public static func rows(
        members: [Member], devices: [Device], joined: [JoinedMac], showing: String?, waiting: [Waiting], thisMac: String
    ) -> [Row] {
        var list: [(row: Row, connected: Bool)] = []
        var at: [String: Int] = [:]
        func place(
            _ mac: String?, _ make: () -> (row: Row, connected: Bool), connected: Bool = false, _ change: (inout Row) -> Void
        ) {
            if let mac, let i = at[mac] {
                list[i].connected = list[i].connected || connected
                return change(&list[i].row)
            }
            var new = make()
            change(&new.row)
            if let mac { at[mac] = list.count }
            list.append(new)
        }
        let named = { (name: String?) in name.flatMap { $0.isEmpty ? nil : $0 } }
        for m in members where m.kind == .mac {
            let name = named(m.name) ?? (m.me ? thisMac : "Mac " + m.machine.prefix(6))
            place(m.mac, { (Row(id: "member:" + m.machine, name: name, kind: .mac, me: m.me), m.linked) }) { $0.member = m.machine }
        }
        for m in members where m.kind == .phone {
            let row = Row(id: "member:" + m.machine, name: named(m.name) ?? "A phone", kind: .phone)
            place(m.device.map { "key:" + $0 }, { (row, m.linked) }) { $0.member = m.machine }
        }
        if !list.contains(where: \.row.me) { list.insert((Row(id: "me", name: thisMac, kind: .mac, me: true), true), at: 0) }
        for d in devices {
            let id = d.kind == .mac ? d.mac.map { "mac:" + $0 } ?? "device:" + d.key : "device:" + d.key
            let at = d.kind == .mac ? d.mac : "key:" + d.key
            place(at, { (Row(id: id, name: d.name, kind: d.kind), d.online) }, connected: d.kind == .phone && d.online) {
                $0.device = d.key
            }
        }
        for j in joined {
            place(j.mac, { (Row(id: "mac:" + j.mac, name: j.name, kind: .mac), false) }) { $0.joined = j.mac }
        }
        for w in waiting {
            let name = named(w.name) ?? w.machine.map { "Mac " + $0.prefix(6) } ?? "A Mac"
            list.append((Row(id: "waiting:" + w.id, name: name, kind: .mac, waiting: w), false))
        }
        let order = { (row: Row) in (row.me ? 0 : row.kind == .mac ? 1 : 2, row.name.lowercased(), row.id) }
        return list.map { row, connected in
            var row = row
            row.detail = detail(row, connected: connected, showing: showing)
            return row
        }
        .sorted { order($0) < order($1) }
    }

    /// Its second line, the first that holds.
    private static func detail(_ row: Row, connected: Bool, showing: String?) -> String {
        if row.me { return "This Mac" }
        if row.waiting != nil { return waitingDetail }
        if row.joined != nil, row.joined == showing { return "Its tasks show here" }
        if row.member != nil || row.kind == .phone { return connected ? "Connected" : "Not connected" }
        return "Not in this network yet"
    }
}

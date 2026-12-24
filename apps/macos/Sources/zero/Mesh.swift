import ZeroCore

/// The mesh off, said so a task doesn't take it for the machines being unreachable: linked ones work without it.
let meshOff =
    "off here (settings: mesh.node). Linked machines don't need it: `zero machines` lists the ones zero spawn --on, send and move reach"

/// This Mac in the mesh (zerod's `mesh` op, read only): its signing key, its network and its members, or why its node
/// didn't open.
@MainActor func meshCommand() async {
    let mesh = await zerod { try await $0.call("mesh") } as? [String: Any] ?? [:]
    guard mesh["on"] as? Bool == true else { return print(meshOff) }
    let me = (mesh["identity"] as? [String: Any])?["signing"] as? String
    print("this Mac: \(me ?? "no keys")")
    if let error = mesh["error"] as? String { return print("not open: \(error)") }
    print("network: \(mesh["network"] as? String ?? "")")
    for member in mesh["members"] as? [String] ?? [] {
        print("  \(member)\(member == me ? "  (this Mac)" : "")")
    }
}

/// This machine and the ones linked with it zerod to zerod (zerod's `machines` op, read only): what spawn --on, send
/// and move reach, each by its name and short id, online or not. Then the mesh's members, if it's on, and the pairings
/// waiting on the user's word in Zero. Adding and removing are the app's.
@MainActor func machinesCommand() async {
    let machines = await zerod { try await $0.call("machines") } as? [String: Any] ?? [:]
    for machine in machines["linked"] as? [[String: Any]] ?? [] {
        let state =
            machine["me"] as? Bool == true ? "this machine" : machine["online"] as? Bool == true ? "linked, online" : "linked, offline"
        print("\(machine["name"] as? String ?? "")  \(machine["id"] as? String ?? "")  \(state)")
    }
    let members = machines["members"] as? [[String: Any]] ?? []
    if !members.isEmpty { print("mesh:") }
    for member in members {
        let name = member["name"] as? String ?? "(no name yet)"
        let key = (member["machine"] as? String ?? "").prefix(16)
        let state = member["me"] as? Bool == true ? "this Mac" : member["linked"] as? Bool == true ? "linked" : "not linked"
        print("  \(name)  \(key)…  \(state)")
    }
    for pairing in machines["pairings"] as? [[String: Any]] ?? [] {
        print(
            "waiting: check code \(pairing["check"] as? String ?? "") with \((pairing["machine"] as? String ?? "").prefix(16))…, confirm in Zero"
        )
    }
}

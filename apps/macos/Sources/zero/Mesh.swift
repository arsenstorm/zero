import ZeroCore

/// This Mac in the mesh (zerod's `mesh` op, read only): its signing key, its network and its members, or why its node
/// didn't open.
@MainActor func meshCommand() async {
    let mesh = await zerod { try await $0.call("mesh") } as? [String: Any] ?? [:]
    guard mesh["on"] as? Bool == true else { return print("off (settings: mesh.node)") }
    let me = (mesh["identity"] as? [String: Any])?["signing"] as? String
    print("this Mac: \(me ?? "no keys")")
    if let error = mesh["error"] as? String { return print("not open: \(error)") }
    print("network: \(mesh["network"] as? String ?? "")")
    for member in mesh["members"] as? [String] ?? [] {
        print("  \(member)\(member == me ? "  (this Mac)" : "")")
    }
}

/// The machines in this Mac's network (zerod's `machines` op, read only): each one's name and key, whether it's
/// linked now, and the pairings waiting on the user's word in Zero. Adding and removing are the app's.
@MainActor func machinesCommand() async {
    let machines = await zerod { try await $0.call("machines") } as? [String: Any] ?? [:]
    let members = machines["members"] as? [[String: Any]] ?? []
    if members.isEmpty { return print("no network: `zero mesh` says why") }
    for member in members {
        let name = member["name"] as? String ?? "(no name yet)"
        let key = (member["machine"] as? String ?? "").prefix(16)
        let state = member["me"] as? Bool == true ? "this Mac" : member["linked"] as? Bool == true ? "linked" : "not linked"
        print("\(name)  \(key)…  \(state)")
    }
    for pairing in machines["pairings"] as? [[String: Any]] ?? [] {
        print(
            "waiting: check code \(pairing["check"] as? String ?? "") with \((pairing["machine"] as? String ?? "").prefix(16))…, confirm in Zero"
        )
    }
}

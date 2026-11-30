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

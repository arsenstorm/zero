import Testing
@testable import ZeroCore

/// The pads' Trash shows this workspace's trashed pads, as the list shows its pads, and nothing once it's empty.
@MainActor @Test func theTrashShowsThisWorkspacesTrashedPads() {
    let w = Workspace()
    w.current = "zero"
    let pad = { (id: String, workspace: String) in
        PadSummary(id: id, title: "Old", folder: "Work", link: "zero://pad/\(id)", updated: 0, workspace: workspace)
    }
    w.trashed([pad("a", "zero"), pad("b", "acme")])
    #expect(w.padTrashHere.map(\.id) == ["a"])
    w.trashed([])
    #expect(w.padTrashHere.isEmpty)
}

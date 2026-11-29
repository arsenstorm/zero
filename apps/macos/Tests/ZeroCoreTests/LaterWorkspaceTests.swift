import Foundation
import Testing
@testable import ZeroCore

private func item(_ workspace: String?) throws -> ZerodLink.LaterItem {
    var fields: [String: Any] = [
        "id": "l1", "note": "n", "links": [], "files": [], "created": 0, "updated": 0, "done": false, "version": 1,
        "versions": [], "link": "zero://later/l1",
    ]
    if let workspace { fields["workspace"] = workspace }
    return try JSONDecoder().decode(ZerodLink.LaterItem.self, from: JSONSerialization.data(withJSONObject: fields))
}

/// Later's items by workspace, on the Mac and the phone alike: an item keeps its task's workspace; one with none, or
/// one since deleted, is Zero's, as tasks are.
@Test func aLaterItemIsInItsTasksWorkspaceElseZeros() throws {
    let known: Set<String> = ["zero", "work"]
    #expect(try item("work").workspace(among: known) == "work")
    #expect(try item(nil).workspace(among: known) == "zero")
    #expect(try item("gone").workspace(among: known) == "zero")
}

/// An item's page shows its note as the title: an artifact that opens with the same heading drops it, not said twice.
@Test func anArtifactDropsAHeadingThatRepeatsTheNote() {
    let note = "How to move invoices to the new ledger"
    #expect(laterBody("# Moving invoices to the new ledger\n\nThe ledger keeps…", note: note) == "The ledger keeps…")
    #expect(laterBody("\n# how to move invoices to the new ledger!\nText", note: note) == "Text")
    // Another heading, a lower one, or none: kept.
    #expect(laterBody("# Search\n\n- Index headings", note: "Ideas for the docs' search") == "# Search\n\n- Index headings")
    #expect(laterBody("## Moving invoices to the new ledger\nText", note: note) == "## Moving invoices to the new ledger\nText")
    #expect(laterBody("Text only", note: note) == "Text only")
    // A note cut from a long heading (zerod keeps under 100 characters): the heading starts with it.
    let name = "Refactor_the_PaymentProcessorAdapterFactoryProviderSingletonToUseDependencyInjectionEverywhereWithoutBreaking"
    #expect(laterBody("# " + name + "\n\nText", note: String(name.prefix(99))) == "Text")
}

/// A refused note is said once, by the form that wrote it: its error comes back, as a loop's does, and the window's
/// toast (`lastError`) stays empty.
@MainActor @Test func aRefusedNoteReturnsItsErrorAndLeavesTheToastEmpty() async {
    let w = Workspace()
    w.linkWait = 0
    let saved = await w.saveLater(note: "Rework the invoices export", artifact: "")
    #expect(saved.id == nil)
    #expect(saved.refused == "Zero's daemon isn't running")
    #expect(w.lastError == nil)
}

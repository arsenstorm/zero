import Foundation
import Testing
@testable import ZeroCore

/// A loop's name as typed becomes the one zerod keeps (loops.rs `file`): lowercase words joined by hyphens, 60 at most.
@Test func aLoopsNameIsItsSlug() {
    #expect(LoopName.slug("Ticket worker") == "ticket-worker")
    #expect(LoopName.slug("  Review: the PR's  diff! ") == "review-the-pr-s-diff")
    #expect(LoopName.slug("--a__b--") == "a-b")
    #expect(LoopName.slug("Café 2") == "caf-2", "only ASCII letters and digits are kept")
    #expect(LoopName.slug("!!!") == "")
}

@Test func aLoopsNameIsValidAsZerodHasIt() {
    #expect(LoopName.valid("ticket-worker"))
    #expect(LoopName.valid(String(repeating: "a", count: 60)))
    #expect(!LoopName.valid(String(repeating: "a", count: 61)), "zerod refuses names over 60")
    #expect(!LoopName.valid(""))
    #expect(!LoopName.valid("-a") && !LoopName.valid("a-"))
    #expect(!LoopName.valid("Ticket") && !LoopName.valid("a b") && !LoopName.valid("a_b"))
}

/// Loops list by their names as a person reads numbers in them: 2 before 10, as the pads list sorts its titles.
@Test func loopsSortAsWordsWithNumbers() throws {
    let names = ["loop-10", "loop-2", "batch", "loop-1"]
    let json = "[" + names.map { #"{"name":"\#($0)","description":"","body":"","children":[],"uses":[]}"# }.joined(separator: ",") + "]"
    let loops = try JSONDecoder().decode([ZerodLink.Loop].self, from: Data(json.utf8))
    #expect(LoopName.sorted(loops).map(\.name) == ["batch", "loop-1", "loop-2", "loop-10"])
}

import Testing
@testable import ZeroCore

/// An empty list of pads or loops means "none yet" only once zerod has listed them: before its answer, the page shows
/// nothing rather than an empty state that the first answer replaces.
@MainActor @Test func padsAndLoopsAreListedOnlyOnceZerodAnswers() {
    let w = Workspace()
    #expect(!w.padsLoaded && !w.loopsLoaded)
    w.listed(PadList(pads: [], folders: []))
    w.listed([ZerodLink.Loop]())
    #expect(w.padsLoaded && w.loopsLoaded)
    #expect(w.padsHere.isEmpty && w.loopsHere.isEmpty)
}

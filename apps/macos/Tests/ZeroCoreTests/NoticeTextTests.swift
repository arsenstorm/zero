import Foundation
import Testing
@testable import ZeroCore

@Test func aNoticesSignInLinkOpensAndOtherWordsStayAsWritten() {
    let signIn = NoticeText.attributed(
        "CVE lookup needs you to sign in on your Mac: [open its sign-in page](https://cve.example/authorize?x=1)")
    #expect(String(signIn.characters) == "CVE lookup needs you to sign in on your Mac: open its sign-in page")
    #expect(signIn.runs.compactMap(\.link) == [URL(string: "https://cve.example/authorize?x=1")!])
    #expect(String(NoticeText.attributed("Allowed without asking: rm *.tmp *.log").characters) == "Allowed without asking: rm *.tmp *.log")
}

/// Zero's word to an agent about its ask, folded in the chat: said for the user, what came of it, not "The user…".
@Test func anAsksOutcomeReadsAsWhatCameOfIt() {
    #expect(
        NoticeText.headline("The user answered your ask k3x9qa (\"Ship it?\"): Something else: not yet\nmore")
            == "Ask answered with “Something else: not yet”")
    #expect(NoticeText.headline("The user declined your ask k3x9qa (\"Ship it?\"): later") == "Ask declined")
    #expect(
        NoticeText.headline("Your ask k3x9qa (\"Ship it?\") expired without an answer from the user. Decide without it or ask again.")
            == "Ask expired")
    #expect(NoticeText.headline("The user ran your command k3x9qa (`ls`). It succeeded (exit 0).") == "Command ran")
    #expect(NoticeText.headline("The user rejected your command k3x9qa (`rm -rf x`): no") == "Command declined")
    #expect(NoticeText.headline("1 new event on what you follow:") == nil)
}

/// Zero's word to a task moved under a lead is written for the agent (its id, "you report to it"); the user reads
/// whose worker it became, the lead's name opening it.
@Test func aMoveUnderALeadReadsAsWhoseWorkerItIs() {
    let moved = NoticeText.moved(
        "The user moved this task under Redesign the docs site (v2) (01a22487bcfa000e): you're its worker now, and you report to it. You're a worker: …"
    )
    #expect(moved?.name == "Redesign the docs site (v2)")
    #expect(moved?.id == "01a22487bcfa000e")
    let took = NoticeText.moved("Docs lead (01a2): you're its worker now, and you report to it.")
    #expect(took == nil)
    #expect(NoticeText.moved("Docs lead (01a2) took this task on: you're its worker now, and you report to it.")?.id == "01a2")
    #expect(NoticeText.moved("Ask declined") == nil)
}

/// The lead's side of the same move: the worker's name and session, for "Took on …" with the name opening it.
@Test func aWorkerGivenToALeadReadsAsTookOn() {
    let given = NoticeText.adopted(
        "The user gave you a worker: Audit broken links (v2) (01a2251141c20011). Its reports come to you from now on. Where it stands, its last answer: Done."
    )
    #expect(given?.name == "Audit broken links (v2)")
    #expect(given?.id == "01a2251141c20011")
    #expect(NoticeText.adopted("Docs lead gave you a worker: Port (01a3). Its reports come to you from now on.")?.id == "01a3")
    #expect(NoticeText.adopted("Ask declined") == nil)
}

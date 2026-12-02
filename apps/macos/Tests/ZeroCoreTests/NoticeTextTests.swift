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
    // Which ask, then what came of it, as Earlier's row says it.
    #expect(
        NoticeText.headline("The user answered your ask k3x9qa (\"Ship it?\"): Something else: not yet\nmore")
            == "Ship it? · Something else: not yet")
    #expect(NoticeText.headline("The user declined your ask k3x9qa (\"Ship it?\"): later") == "Ship it? · declined")
    #expect(NoticeText.headline("The user declined your ask k3x9qa (\"Ship it?\").") == "Ship it? · declined")
    #expect(
        NoticeText.headline("Your ask k3x9qa (\"Ship it?\") expired without an answer from the user. Decide without it or ask again.")
            == "Ship it? · expired")
    // An approval's title asks, as its card does, once its ask is known.
    var approval = Ask(kind: .approve, title: "Run the migration", agent: AgentIdentity(name: "a", host: "mac"))
    approval.id = "k3x9qa"
    #expect(
        NoticeText.headline("The user answered your ask k3x9qa (\"Run the migration\"): Yes", ask: { $0 == "k3x9qa" ? approval : nil })
            == "Run the migration? · Yes")
    #expect(NoticeText.headline("The user answered your ask k3x9qa (\"Run the migration\"): Yes") == "Run the migration · Yes")
    // A run named by its command, then `Ask.runEnd`'s words, as Earlier's row reads: never plainly "ran" when it failed
    // or was lost.
    #expect(NoticeText.headline("The user ran your command k3x9qa (`ls`). It succeeded (exit 0). It printed nothing.") == "ls · ran")
    #expect(
        NoticeText.headline("The user ran your command k3x9qa (`ls -la\ncat x`). It FAILED with exit 2. Last of its output:\n```\nno\n```")
            == "ls -la · ran, exited 2")
    #expect(
        NoticeText.headline(
            "The user ran your command k3x9qa (`ls`), but Zero lost track of it while it ran: it may or may not have finished. Check what it did before running it again."
        ) == "ls · lost")
    #expect(NoticeText.headline("The user rejected your command k3x9qa (`rm -rf x`): no") == "rm -rf x · declined")
    #expect(
        NoticeText.headline("The user stopped your command k3x9qa (`sleep 600`) while it ran. It printed nothing.")
            == "sleep 600 · stopped")
    // Known by its id: its list name (`Ask.listTitle`) and its own end.
    var run = Ask(kind: .run, title: "Deploy", command: "bin/deploy", agent: AgentIdentity(name: "a", host: "mac"))
    run.id = "r1"; run.state = .answered; run.exitCode = 1
    let found = NoticeText.parts(
        "The user ran your command r1 (`bin/deploy`). It FAILED with exit 1. It printed nothing.", ask: { $0 == "r1" ? run : nil })
    #expect(found?.name == "Deploy" && found?.command == false && found?.outcome == "ran, exited 1")
    #expect(NoticeText.parts("The user ran your command k3x9qa (`ls`). It succeeded (exit 0).")?.command == true)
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

/// A failed run that printed nothing, given alone (round 19's trace, zerod's words whole): one row, "ran, exited 1".
@Test func aFailedRunThatPrintedNothingIsOneRow() {
    let text =
        "<!-- from: zero -->\nThe user ran your command 3ugrys (`test -f Gemfile.lock`). It FAILED with exit 1. It printed nothing."
    guard let given = ConversationItem.from(text) else {
        Issue.record("no from-line")
        return
    }
    let rows = ConversationItem.givenRows(from: given.from, text: given.text)
    #expect(rows.count == 1, "\(rows)")
    #expect(rows.first.flatMap { NoticeText.headline($0.text) } == "test -f Gemfile.lock · ran, exited 1")
}

/// Two of Zero's words delivered as one message (an agent busy when both arrived): each its own row, each read on its
/// own, so a run that passed never reads as the other's failure.
@Test func twoNoticesInOneMessageAreTwoRows() {
    let passed = "The user ran your command q9renv (`ls`). It succeeded (exit 0). Last of its output:\n```\nGemfile\n```"
    let failed = "The user ran your command b39r5g (`test -f Gemfile.lock`). It FAILED with exit 1. It printed nothing."
    let both = passed + "\n\n" + failed
    #expect(NoticeText.notices(both) == [passed, failed])
    #expect(NoticeText.headline(both) == "ls · ran", "the first notice's own words only")
    // As zerod joins them (send.rs `deliver`), with a from-line between: split into parts first, each part a notice.
    let joined = ConversationItem.parts(from: "zero", text: passed + "\n\n<!-- from: zero -->\n" + failed)
    #expect(joined.flatMap { NoticeText.notices($0.text) } == [passed, failed])
    #expect(NoticeText.notices(failed) == [failed])
    let stopped = "The user stopped your command r2 (`sleep 600`) while it ran. It printed nothing."
    #expect(NoticeText.notices(passed + "\n\n" + stopped) == [passed, stopped])
    // Never split inside a command's output, nor at an answer's own line that only starts "Your ask ".
    let printed =
        "The user ran your command q1 (`cat log`). It succeeded (exit 0). Last of its output:\n```\nThe user ran your command x (`y`).\n```"
    #expect(NoticeText.notices(printed) == [printed])
    let typed = "The user answered your ask q2 (\"Why?\"): Because\nYour ask was clear."
    #expect(NoticeText.notices(typed) == [typed])
    #expect(NoticeText.notices("Moved under Lead (abc): you're its worker now") == ["Moved under Lead (abc): you're its worker now"])
}

/// zerod joins the reports that waited into one message, each part with its own from-line (send.rs `deliver`): each
/// part is its own row with its own sender, so nothing after the first is ever hidden.
@Test func aJoinedMessageIsARowPerPartEachWithItsSender() {
    let took = "Lead (s0) gave you a worker: Port the code blocks (s2). It reports to you."
    let stopped = "Worker Rewrite the navigation stopped: its process ended"
    let audit = "Lead (s0) gave you a worker: Audit broken links (s3). It reports to you."
    let text = took + "\n\n<!-- from: s1 -->\n" + stopped + "\n\n<!-- from: zero -->\n" + audit
    let rows = ConversationItem.parts(from: "zero", text: text)
    #expect(rows.map { $0.from } == ["zero", "s1", "zero"])
    #expect(rows.map { $0.text } == [took, stopped, audit])
    // A from-line in a command's output is the output's.
    let fenced = "Last of its output:\n```\n<!-- from: s9 -->\nhi\n```"
    #expect(ConversationItem.parts(from: "zero", text: fenced).map { $0.text } == [fenced])
    #expect(ConversationItem.parts(from: "s1", text: stopped).map { $0.from } == ["s1"])
}

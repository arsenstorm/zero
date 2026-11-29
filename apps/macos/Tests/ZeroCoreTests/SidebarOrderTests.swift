import Foundation
import Testing
@testable import ZeroCore

private func row(_ id: String, _ task: String) -> BoardRow {
    let json =
        #"{"session":"\#(id)","task":"\#(task)","workspace":"zero","place":"p","online":true,"state":"idle","own":"idle","asks":[],"workers":0,"team":[]}"#
    return try! JSONDecoder().decode(BoardRow.self, from: Data(json.utf8))
}

@Test func sidebarOrdersAsTheMacDoes() {
    let rows = [row("a", "Zeta"), row("b", "alpha"), row("c", "Beta 10"), row("d", "Beta 9")]
    #expect(BoardRow.sorted(rows, by: .state, order: "").map(\.session) == ["a", "b", "c", "d"])
    #expect(BoardRow.sorted(rows, by: .name, order: "").map(\.session) == ["b", "d", "c", "a"])
    // Dragged: in the order kept; one never dragged goes on top.
    #expect(BoardRow.sorted(rows, by: .manual, order: "c\na\nb").map(\.session) == ["d", "c", "a", "b"])
}

@Test func manualOrderNeverFollowsState() {
    // Never dragged (none in the order): newest on top, the same whatever order the board's states put them in.
    let byState = [row("01b", "Needs you"), row("01a", "Idle"), row("01c", "Working")]
    let byOtherState = [row("01c", "Working"), row("01a", "Idle"), row("01b", "Needs you")]
    #expect(BoardRow.sorted(byState, by: .manual, order: "x\ny").map(\.session) == ["01c", "01b", "01a"])
    #expect(BoardRow.sorted(byOtherState, by: .manual, order: "x\ny").map(\.session) == ["01c", "01b", "01a"])
    // A drag in one workspace keeps the others' order.
    #expect(BoardRow.arranged(["b", "a"], in: "a\nx\nb\ny") == "b\na\nx\ny")
}

@Test func howLongSomethingTookNeverSaysZero() {
    #expect(Took.text("Thought", 0.4) == "Thought for a moment")
    #expect(Took.text("Thought", 8) == "Thought for 8s")
    #expect(Took.text("Worked", 157) == "Worked for 2m 37s")
    #expect(Took.text("Thought", nil) == "Thought")
    // Finished, a zero tail is dropped ("8m 0s" read as something broken); live, both parts stay, so the counter's
    // width holds as it ticks.
    #expect(Took.text("Worked", 480) == "Worked for 8m")
    #expect(Took.text("Worked", 7200) == "Worked for 2h")
    #expect(Took.text("Worked", 3900) == "Worked for 1h 5m")
    #expect(Took.text("Thought", 480, live: true) == "Thought for 8m 0s")
}

@Test func aZeroAskStepIsFoundByTheIdItPrinted() {
    var ask = Ask(kind: .choice, title: "Ship it?", options: ["Yes", "No"], agent: AgentIdentity(name: "zerod-s1", host: "mac"))
    ask.id = "k3x9qa"
    let step = ConversationItem(
        id: "c1", turn: "t",
        kind: .command(
            command: "zero ask \"Ship it?\" --option Yes --option No", cwd: "/", output: "ask k3x9qa waiting", exitCode: nil,
            durationMs: nil), status: .running)
    #expect(step.ask(in: [ask], session: "s1")?.id == "k3x9qa")
    let other = ConversationItem(
        id: "c2", turn: "t", kind: .command(command: "ls", cwd: "/", output: "ask k3x9qa", exitCode: 0, durationMs: 1), status: .done)
    #expect(other.ask(in: [ask], session: "s1") == nil, "not a zero ask: no card")
    #expect(step.ask(in: [ask], session: "s2") == nil, "another session's")
}

/// The task open keeps the place it had when it was opened, whatever its state does to the sort (Replied turning Read
/// as it's read sorts it lower): nothing moves under the pointer. Gone from the rows, nothing is held.
@Test func theOpenTaskKeepsItsPlace() {
    let resorted = [row("a", "A"), row("b", "B"), row("c", "C"), row("open", "Read now")]
    #expect(BoardRow.kept(resorted, open: "open", at: 1).map(\.session) == ["a", "open", "b", "c"])
    #expect(BoardRow.kept(resorted, open: "open", at: 9).map(\.session) == ["a", "b", "c", "open"])
    #expect(BoardRow.kept(resorted, open: "gone", at: 0).map(\.session) == ["a", "b", "c", "open"])
    #expect(BoardRow.kept(resorted, open: nil, at: nil).map(\.session) == ["a", "b", "c", "open"])
}

@Test func aDeepWorkerShowsInItsDirectWorkersRow() {
    // lead ← w1 ← w2 ← w3: only w1 has a row under the lead.
    let parents = ["w1": "lead", "w2": "w1", "w3": "w2", "other": "elsewhere", "a": "b", "b": "a"]
    #expect(BoardRow.sidebarRow(of: "w1", under: "lead", parents: parents) == "w1")
    #expect(BoardRow.sidebarRow(of: "w3", under: "lead", parents: parents) == "w1")
    #expect(BoardRow.sidebarRow(of: "lead", under: "lead", parents: parents) == "lead")
    // Not under this lead, or a loop: none.
    #expect(BoardRow.sidebarRow(of: "other", under: "lead", parents: parents) == nil)
    #expect(BoardRow.sidebarRow(of: "a", under: "lead", parents: parents) == nil)
}

/// zerod's `now` is the agent's note, or with none its last answer's first line of prose: the details pane, beside the
/// conversation, shows only a note, never the answer again.
@Test func theDetailsPaneShowsANoteNeverTheAnswerAgain() {
    let answer = "| a | b |\n# Plan\n---\n- Three workers are on it.\n\nMore below."
    #expect(BoardRow.note("Three workers are on it.", answer: answer) == nil)
    #expect(BoardRow.note("The spec waited on the mailer's job.", answer: answer) == "The spec waited on the mailer's job.")
    #expect(BoardRow.note("Ship it", answer: "[zero: working]\n  1. Ship it\nthen") == nil)
    #expect(BoardRow.note("Ship it", answer: nil) == "Ship it")
    #expect(BoardRow.note(nil, answer: answer) == nil)
    #expect(BoardRow.note("", answer: nil) == nil)
}

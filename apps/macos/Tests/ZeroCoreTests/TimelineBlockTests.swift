import Testing
@testable import ZeroCore

private func item(_ id: String, _ kind: ConversationItem.Kind) -> ConversationItem {
    ConversationItem(id: id, turn: "t", kind: kind, status: .done)
}

/// A turn that ends on an ask: what the agent wrote just before asking is the reasoning behind the question, shown in
/// full above it, not folded away with the commands. The rest of the turn's words fold as before.
@Test func theWordsJustBeforeAnAskShowInFull() {
    let items = [
        item("u", .user(text: "what's left?")),
        item("a1", .agent(text: "Checking main.", finalAnswer: false)),
        item("c1", .command(command: "zero ask \"Close it?\" --async", cwd: "/", output: "k3x9qa", exitCode: 0, durationMs: 1)),
        item("a2", .agent(text: "Here's how I'd decide: each item has to earn its place.", finalAnswer: false)),
        item("a3", .agent(text: "I've asked in Zero.\n\n[zero: asked k3x9qa]", finalAnswer: true)),
    ]
    let ids = TimelineBlock.of(items, working: false).map(\.id)
    #expect(ids == ["u", "work-a1", "a2", "a3"], "\(ids)")
    // Ending otherwise, the words before the last stay in the work.
    var done = items
    done[4] = item("a3", .agent(text: "Done.\n\n[zero: done]", finalAnswer: true))
    #expect(TimelineBlock.of(done, working: false).map(\.id) == ["u", "work-a1", "a3"])
}

/// Words with steps after them stay where they were as the turn ends on an ask: above those steps, not moved below.
@Test func wordsBeforeStepsStayAboveThemWhenTheTurnEndsOnAnAsk() {
    let items = [
        item("u", .user(text: "what's left?")),
        item("a1", .agent(text: "Second note", finalAnswer: false)),
        item("c1", .command(command: "git log", cwd: "/", output: "", exitCode: 0, durationMs: 1)),
        item("c2", .command(command: "zero ask \"Close it?\" --async", cwd: "/", output: "k3x9qa", exitCode: 0, durationMs: 1)),
        item("a2", .agent(text: "I've asked in Zero.\n\n[zero: asked k3x9qa]", finalAnswer: true)),
    ]
    let blocks = TimelineBlock.of(items, working: false)
    #expect(blocks.map(\.id) == ["u", "work-a1", "a2"], "\(blocks.map(\.id))")
    if case let .work(_, work, _, _, _) = blocks[1] { #expect(work.map(\.id) == ["a1", "c1", "c2"]) }
}

/// Turns a worker's report or an event started, that asked the user nothing and set no issue row, fold into one row,
/// consecutive ones together: what changed for the user stands out. The last turn, being read, never folds.
@Test func turnsZeroStartedThatChangedNothingFoldTogether() {
    let report = { (id: String) in item(id, .user(text: "<!-- from: w1 -->\nWorker ENG-1 is waiting: CI still running.")) }
    let items = [
        item("u", .user(text: "drive ENG-1")),
        item("a0", .agent(text: "On it.\n\n[zero: working]", finalAnswer: true)),
        report("r1"), item("a1", .agent(text: "Nothing new on ENG-1.\n\n[zero: waiting]", finalAnswer: true)),
        report("r2"), item("a2", .agent(text: "Nothing new on ENG-1.\n\n[zero: waiting]", finalAnswer: true)),
        report("r3"), item("c3", .command(command: "zero issue ENG-1 you \"Merge it\"", cwd: "/", output: "", exitCode: 0, durationMs: 1)),
        item("a3", .agent(text: "ENG-1 is ready for you.\n\n[zero: done]", finalAnswer: true)),
        report("r4"), item("a4", .agent(text: "Nothing new.\n\n[zero: waiting]", finalAnswer: true)),
    ]
    let rows = TimelineRow.of(TimelineBlock.of(items, working: false))
    // The agent's words to the user stay out of the fold, each where it was: a group holds the events between them. A
    // group of one notice alone shows it bare (a fold's heading said more than the line it hid).
    #expect(rows.map(\.id) == ["u", "a0", "r1", "a1", "r2", "a2", "r3", "work-c3", "a3", "r4", "a4"], "\(rows.map(\.id))")
}

/// A fold that would hide one line (one turn, its notice alone) shows that line instead, as a turn that's last does;
/// two such turns still fold together.
@Test func aFoldOfOneNoticeShowsTheNoticeBare() {
    let report = { (id: String) in item(id, .user(text: "<!-- from: w1 -->\nWorker ENG-1 is waiting: CI still running.")) }
    let one = [
        item("u", .user(text: "drive ENG-1")),
        item("a0", .agent(text: "On it.\n\n[zero: working]", finalAnswer: true)),
        report("r1"), item("a1", .agent(text: "Nothing new on ENG-1.\n\n[zero: waiting]", finalAnswer: true)),
        item("u2", .user(text: "next")), item("a2", .agent(text: "Done.\n\n[zero: done]", finalAnswer: true)),
    ]
    let bare = TimelineRow.of(TimelineBlock.of(one, working: false))
    #expect(bare.map(\.id) == ["u", "a0", "r1", "a1", "u2", "a2"], "\(bare.map(\.id))")
    if case .block = bare[2] {} else { Issue.record("folded") }
    // Two turns: one fold for both.
    let two = [
        item("u", .user(text: "drive ENG-1")),
        item("a0", .agent(text: "On it.\n\n[zero: working]", finalAnswer: true)),
        report("r1"), item("a1", .agent(text: "[zero: waiting]", finalAnswer: true)),
        report("r2"), item("a2", .agent(text: "Nothing new on ENG-1.\n\n[zero: waiting]", finalAnswer: true)),
        item("u2", .user(text: "next")), item("a3", .agent(text: "Done.\n\n[zero: done]", finalAnswer: true)),
    ]
    let rows = TimelineRow.of(TimelineBlock.of(two, working: false))
    #expect(rows.map(\.id) == ["u", "a0", "quiet-r2", "a2", "u2", "a3"], "\(rows.map(\.id))")
    if case let .quiet(_, _, turns) = rows[2] { #expect(turns == 2) } else { Issue.record("not folded") }
}

/// The gallery's lead after Resume (task-lead-joined): one message joined from two workers taken on, each with its
/// report after it, then two runs. Every worker taken on is a row of its own, the first included.
@Test func aJoinedMessageGivesARowPerWorkerTakenOn() {
    let took = { (name: String, id: String) in
        "<!-- from: zero -->\nThe user gave you a worker: \(name) (\(id)). Its reports come to you from now on. Where it stands, its last answer: it hasn't answered yet"
    }
    let text = [
        took("Rewrite the tour", "w1"), "<!-- from: w1 -->\nRewrite the tour stopped: its process ended",
        took("Redraw the empty states", "w2"), "<!-- from: w2 -->\nRedraw the empty states stopped: its process ended",
        "<!-- from: zero -->\nThe user ran your command (`ls`): exit 0",
    ].joined(separator: "\n\n")
    guard let given = ConversationItem.from(text) else {
        Issue.record("no from-line")
        return
    }
    let rows = ConversationItem.givenRows(from: given.from, text: given.text)
    let tookOn = rows.compactMap { $0.from == "zero" ? NoticeText.adopted($0.text)?.name : nil }
    #expect(tookOn == ["Rewrite the tour", "Redraw the empty states"], "\(rows)")
    #expect(rows.map(\.from) == ["zero", "w1", "zero", "w2", "zero"])
}

/// A lead's "Took on" notes never fold, whatever comes after them (round 20's gallery: the workers' "stopped" reports
/// landed after them, and the three folded into "3 notes from Zero"): a worker taken on is a row of its own, bare.
@Test func tookOnNotesStayBareWhateverComesAfter() {
    let took = { (name: String, id: String) in
        "<!-- from: zero -->\nThe user gave you a worker: \(name) (\(id)). Its reports come to you from now on."
    }
    let stopped = { (name: String, id: String) in "<!-- from: \(id) -->\nWorker \(name) stopped: its process ended" }
    let items = [
        item("u", .user(text: "Redesign the docs site.")),
        item("a0", .agent(text: "Three workers are on it.\n\n[zero: working]", finalAnswer: true)),
        item("t1", .user(text: took("Rewrite the navigation", "s1"))),
        item("t2", .user(text: took("Port the code blocks", "s2"))),
        item("t3", .user(text: took("Audit broken links", "s3"))),
        item("r1", .user(text: stopped("Audit broken links", "s3"))),
        item("r2", .user(text: stopped("Rewrite the navigation", "s1"))),
        item("r3", .user(text: stopped("Port the code blocks", "s2"))),
    ]
    let rows = TimelineRow.of(TimelineBlock.of(items, working: false))
    // Each Took on its own bare row, in order; the reports after them fold as before (the last stays out).
    #expect(Array(rows.map(\.id).prefix(5)) == ["u", "a0", "t1", "t2", "t3"], "\(rows.map(\.id))")
    let folded = rows.flatMap { row -> [String] in if case let .quiet(_, blocks, _) = row { blocks.map(\.id) } else { [] } }
    #expect(!folded.contains { ["t1", "t2", "t3"].contains($0) }, "\(folded)")
}

/// A message zerod joined counts as the rows it shows (its parts, Zero's split into its notices): three joined fold as
/// three updates, never shown bare as one notice; a part that is the user's answer to an ask keeps the turn out.
@Test func aJoinedMessageCountsAsItsRows() {
    let took = "<!-- from: s2 -->\nWorker Port the code blocks is waiting: CI still running."
    let stopped = "<!-- from: s1 -->\nWorker Rewrite the navigation stopped: its process ended"
    let audit = "<!-- from: s3 -->\nWorker Audit broken links finished: 3 links fixed."
    let items = [
        item("u", .user(text: "drive it")),
        item("a0", .agent(text: "On it.\n\n[zero: working]", finalAnswer: true)),
        item("r1", .user(text: took + "\n\n" + stopped + "\n\n" + audit)),
        item("a1", .agent(text: "Noted.\n\n[zero: waiting]", finalAnswer: true)),
        item("u2", .user(text: "next")), item("a2", .agent(text: "Done.\n\n[zero: done]", finalAnswer: true)),
    ]
    let rows = TimelineRow.of(TimelineBlock.of(items, working: false))
    #expect(rows.map(\.id) == ["u", "a0", "quiet-r1", "a1", "u2", "a2"], "\(rows.map(\.id))")
    if case let .quiet(_, _, turns) = rows[2] { #expect(turns == 3) } else { Issue.record("shown bare") }
    var answered = items
    answered[2] = item("r1", .user(text: took + "\n\n<!-- from: zero -->\nThe user answered your ask k3x9qa (\"Ship it?\"): Yes"))
    let theirs = TimelineRow.of(TimelineBlock.of(answered, working: false))
    #expect(!theirs.contains { if case .quiet = $0 { true } else { false } }, "\(theirs.map(\.id))")
}

/// Only events fold, and the steps of the turns they started: what the agent said to the user stays in the
/// conversation, in order, the group split around it. Turns that ended with nothing to read fold together.
@Test func theAgentsWordsNeverFoldIntoAGroupOfEvents() {
    let report = { (id: String) in item(id, .user(text: "<!-- from: w1 -->\nWorker ENG-1 is waiting: CI still running.")) }
    let items = [
        item("u", .user(text: "drive ENG-1")),
        item("a0", .agent(text: "On it.\n\n[zero: working]", finalAnswer: true)),
        report("r1"), item("c1", .command(command: "git log", cwd: "/", output: "", exitCode: 0, durationMs: 1)),
        item("a1", .agent(text: "[zero: waiting]", finalAnswer: true)),
        report("r2"), item("a2", .agent(text: "[zero: waiting]", finalAnswer: true)),
        report("r3"), item("c3", .command(command: "ls", cwd: "/", output: "", exitCode: 0, durationMs: 1)),
        item("a3", .agent(text: "CI passed; nothing for you yet.\n\n[zero: waiting]", finalAnswer: true)),
        report("r4"), item("a4", .agent(text: "Nothing new.\n\n[zero: waiting]", finalAnswer: true)),
    ]
    let rows = TimelineRow.of(TimelineBlock.of(items, working: false))
    #expect(rows.map(\.id) == ["u", "a0", "quiet-r3", "a3", "r4", "a4"], "\(rows.map(\.id))")
    if case let .quiet(_, blocks, turns) = rows[2] {
        #expect(turns == 3, "the events up to the words, the steps of their turns with them")
        #expect(!blocks.map(\.id).contains("a3"))
    } else {
        Issue.record("not folded")
    }
}

/// A turn started by the user's own answer to an ask (Zero passes it on, so it reads as Zero's) is the user's: it
/// stays out, not folded as an update that needed nothing from them.
@Test func aTurnTheUsersAnswerStartedDoesNotFold() {
    let items = [
        item("u", .user(text: "go")),
        item("a0", .agent(text: "Asked.\n\n[zero: asked k3x9qa]", finalAnswer: true)),
        item("r1", .user(text: "<!-- from: zero -->\nThe user answered your ask k3x9qa (\"Ship it?\"): Clears")),
        item("a1", .agent(text: "Committed.\n\n[zero: done]", finalAnswer: true)),
        item("u2", .user(text: "next thing")),
        item("a2", .agent(text: "On it.\n\n[zero: done]", finalAnswer: true)),
    ]
    let rows = TimelineRow.of(TimelineBlock.of(items, working: false))
    #expect(!rows.contains { if case .quiet = $0 { true } else { false } }, "\(rows.map(\.id))")
}

/// A command with no words for what it does reads as its line that says something, not a heredoc's interpreter.
@Test func aCommandReadsAsItsLineThatSaysSomething() {
    #expect(CommandText.line("python3 - <<'EOF'\nfrom PIL import Image\nEOF") == "python3 - · from PIL import Image")
    #expect(CommandText.line("cd /work/zero && cat <<EOF > a.txt\nhello\nEOF") == "cat > a.txt · hello")
    #expect(CommandText.line("git status\n") == "git status")
    #expect(CommandText.line("") == "")
}

/// A run of steps between two notes, folded, says what they were.
@Test func aFoldedRunOfStepsSaysWhatTheyWere() {
    let steps = [
        item("r", .reasoning(text: "Looking")),
        item("c1", .command(command: "ls", cwd: "/", output: "", exitCode: 0, durationMs: 1)),
        item("c2", .command(command: "make", cwd: "/", output: "", exitCode: 0, durationMs: 1)),
        item("f", .fileChange([FileChange(path: "/a", kind: "update", movePath: nil, diff: "")])),
    ]
    #expect(StepSummary.text(steps) == "Thought, ran 2 commands, edited a file")
    #expect(StepSummary.text([item("t", .tool(name: "Read", detail: "a.rs"))]) == "Used a tool")
}

/// Folds remembered by turn: as an answer streams, only its own turn changes, and each word ran the fold's pattern over
/// every turn on the page. Remembered or not, the rows are the same; a turn that changes is looked at again.
@Test func foldsRememberedByTurnGiveTheSameRows() {
    let report = { (id: String) in item(id, .user(text: "<!-- from: w1 -->\nWorker ENG-1 is waiting: CI still running.")) }
    var items = [
        item("u", .user(text: "drive ENG-1")),
        // Each with a step, so it folds (a notice alone shows bare).
        report("r1"), item("c1", .command(command: "gh pr checks", cwd: "/", output: "", exitCode: 0, durationMs: 1)),
        item("a1", .agent(text: "Nothing new on ENG-1.\n\n[zero: waiting]", finalAnswer: true)),
        report("r2"), item("c2", .command(command: "gh pr checks", cwd: "/", output: "", exitCode: 0, durationMs: 1)),
        item("a2", .agent(text: "Nothing new.", finalAnswer: true)),
        item("u2", .user(text: "and now?")), item("a3", .agent(text: "Still", finalAnswer: false)),
    ]
    let folds = TimelineRow.Folds()
    let rows = { TimelineRow.of(TimelineBlock.of(items, working: true), folds: folds).map(\.id) }
    #expect(rows() == TimelineRow.of(TimelineBlock.of(items, working: true)).map(\.id))
    #expect(rows() == ["u", "quiet-r1", "a1", "quiet-r2", "a2", "u2", "work-a3"], "\(rows())")
    // A folded turn that turns out to have asked the user: no longer folded.
    items[6] = item("a2", .agent(text: "Asked.\n\n[zero: asked k3x9qa]", finalAnswer: true))
    #expect(rows() == TimelineRow.of(TimelineBlock.of(items, working: true)).map(\.id))
    #expect(rows() == ["u", "quiet-r1", "a1", "r2", "work-c2", "a2", "u2", "work-a3"], "\(rows())")
}

/// Where reading has got to in an answer's source, found in its styled text by its words: Markdown's marks aren't in
/// the styled text, a list's bullets are only there, and a link shows only its words. Never ahead of what's read.
@Test func revealMarksFindTheReadPartInTheStyledText() {
    let source = "## Title\n\nSome **bold** words and a [link](https://x.dev/a) here.\n\n- one item\n- `two`"
    let styled = "Title\nSome bold words and a link here.\n• one item\n• two"
    let marks = RevealMarks(source: source, styled: styled)
    let at = { (prefix: String) in marks.styled(through: prefix.count) }
    #expect(at("## Title") == "Title".utf16.count)
    #expect(at("## Title\n\nSome **bold**") == "Title\nSome bold".utf16.count)
    // The link's address isn't shown: reading through it stays at what's shown before it, then catches up.
    #expect(
        at("## Title\n\nSome **bold** words and a [link](https://x.dev/a) here.") == "Title\nSome bold words and a link here.".utf16.count)
    #expect(at(source) == styled.utf16.count)
    #expect(at("") == 0)
}

/// The word map keeps its place past a run of styled words the source doesn't have (a link shown by its title), and
/// past words keyed differently (a script with combining marks); a code fence's language isn't matched into the code.
@Test func revealMarksKeepTheirPlace() {
    let source = "See [the pad](zero://pad/abc#notes) now. नमस्ते दुनिया and more words after it here."
    let styled = "See Release notes › Shipping and versions › Checklist now. नमस्ते दुनिया and more words after it here."
    let marks = RevealMarks(source: source, styled: styled)
    #expect(
        marks.styled(through: (source as String).count - 1)
            > ("See Release notes › Shipping and versions › Checklist now." as String).utf16.count)
    let fenced = "Code:\n```swift\nlet x = swift\n```\nDone."
    let shown = "Code:\nlet x = swift\nDone."
    let fence = RevealMarks(source: fenced, styled: shown)
    // Through the fence line only: nothing of the code yet.
    #expect(fence.styled(through: "Code:\n```swift".count) <= "Code:".utf16.count)
}

/// A table's columns sized to their content: short ones keep their width, long ones share the rest by their length,
/// never narrower than their longest word; all of them fill the table.
@Test func tableColumnsSizeToTheirContent() {
    // A short first column and a long second: the short one keeps its width, the long one takes the rest.
    let short = TableColumns.widths(natural: [80, 2000], least: [70, 120], total: 700)
    #expect(short == [80, 620], "\(short)")
    // All fit: the room left over goes to each by its length.
    let fits = TableColumns.widths(natural: [100, 300], least: [50, 50], total: 800)
    #expect(fits == [200, 600], "\(fits)")
    // Two long, one short: the long ones split what's left by length, the short one keeps its own.
    let mixed = TableColumns.widths(natural: [90, 1200, 600], least: [60, 100, 100], total: 690)
    #expect(mixed[0] == 90 && abs(mixed[1] - 400) < 0.5 && abs(mixed[2] - 200) < 0.5, "\(mixed)")
    // Never under its longest word.
    let words = TableColumns.widths(natural: [1000, 5000], least: [300, 100], total: 700)
    #expect(words[0] >= 300 - 0.5, "\(words)")
}

/// The advisor's advice is encrypted: the agent's own "Advisor: …" line after the call is folded into the call's step,
/// and the rest of its words stay where they were. A line that isn't one stays as words.
@Test func theAgentsLineOnItsAdvisorsAdviceFoldsIntoTheStep() {
    let items = [
        item("u", .user(text: "plan it")),
        item("s1", .tool(name: "advisor", detail: "")),
        item("r1", .reasoning(text: "Weighing it.")),
        item("a1", .agent(text: "Advisor: read the lock file first.\n\nReading it now.", finalAnswer: false)),
        item("c1", .command(command: "cat lock", cwd: "/", output: "", exitCode: 0, durationMs: 1)),
        item("s2", .tool(name: "advisor", detail: "")),
        item("a2", .agent(text: "Advisor: ship it as is.", finalAnswer: true)),
    ]
    let folded = Advice.folded(items)
    #expect(folded.map(\.id) == ["u", "s1", "r1", "a1", "c1", "s2"], "\(folded.map(\.id))")
    #expect(folded[1].kind == .tool(name: "advisor-took", detail: "read the lock file first."))
    #expect(folded[3].kind == .agent(text: "Reading it now.", finalAnswer: false))
    #expect(folded[5].kind == .tool(name: "advisor-took", detail: "ship it as is."))
    // Still arriving, its first letters aren't shown; words of another kind stay; plain advice stays the advisor's.
    #expect(
        Advice.folded([item("s", .tool(name: "advisor", detail: "")), item("a", .agent(text: "Advi", finalAnswer: false))]).map(\.id) == [
            "s"
        ])
    let other = Advice.folded([item("s", .tool(name: "advisor", detail: "")), item("a", .agent(text: "Done.", finalAnswer: true))])
    #expect(other[0].kind == .tool(name: "advisor", detail: "") && other[1].kind == .agent(text: "Done.", finalAnswer: true))
    let plain = Advice.folded([
        item("s", .tool(name: "advisor", detail: "Expand.")), item("a", .agent(text: "Advisor: x", finalAnswer: true)),
    ])
    #expect(plain.map(\.id) == ["s", "a"])
}

/// A paused task's held events (zerod's `held-` notices, the words whole) read as they will once delivered: a given
/// message, its sender and all. Once the message they went in is there, the held ones give way to it: each shows once.
@Test func heldEventsReadAsDeliveredAndGiveWayToTheMessageTheyWentIn() {
    let tookOn = "<!-- from: zero -->\nThe user gave you a worker: Rewrite the tour (01a2). Its reports come to you from now on."
    let stopped = "<!-- from: 01a2 -->\nI stopped: its process ended"
    let held = [
        item("u", .user(text: "lead it")),
        item("a", .agent(text: "On it.\n\n[zero: working]", finalAnswer: true)),
        item("held-q1", .notice(text: tookOn, error: false)),
        item("held-q2", .notice(text: stopped, error: false)),
        item("n", .notice(text: "Following ENG-1", error: false)),
    ]
    // Held in a row, they are one message, as deliver joins them: one turn, so none folds into a quiet row.
    let blocks = TimelineBlock.of(held, working: false)
    #expect(blocks.map(\.id) == ["u", "a", "held-q1", "n"], "\(blocks.map(\.id))")
    if case let .user(given) = blocks[2] {
        #expect(given.kind == .user(text: tookOn + "\n\n" + stopped, images: []))
    } else {
        Issue.record("\(blocks[2])")
    }
    if case .step = blocks[3] {} else { Issue.record("zerod's own notice stays a step: \(blocks[3])") }
    #expect(TimelineRow.of(blocks).map(\.id) == ["u", "a", "held-q1", "n"])

    let delivered = held + [item("d", .user(text: tookOn + "\n\n" + stopped))]
    #expect(TimelineBlock.of(delivered, working: false).map(\.id) == ["u", "a", "n", "d"])
    // Only a later message takes a held event's place: the same words given earlier don't hide it.
    let again = [item("d0", .user(text: tookOn))] + held
    #expect(TimelineBlock.of(again, working: false).map(\.id) == ["d0", "u", "a", "held-q1", "n"])
    // A held notice that isn't a given message (no from-line) stays a notice.
    let bare = [item("held-q3", .notice(text: "carry on", error: false))]
    if case .step = TimelineBlock.of(bare, working: false).first {} else { Issue.record("a bare held notice stays a step") }
}

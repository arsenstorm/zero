import Foundation
import Testing
@testable import ZeroCore

/// zerod's Delivery on a message (camelCase, times in ms); an older item, without it, still decodes.
@Test func aMessageSaysWhetherItsModelHasIt() throws {
    let json =
        #"[{"id":"u","turn":"t","status":"done","kind":{"type":"user","text":"hi","delivery":{"written":10,"received":20}}},"#
        + #"{"id":"v","turn":"t","status":"done","kind":{"type":"user","text":"hi","delivery":{"written":30,"lost":40}}},"#
        + #"{"id":"w","turn":"t","status":"done","kind":{"type":"user","text":"hi"}}]"#
    let items = try JSONDecoder().decode([ConversationItem].self, from: Data(json.utf8))
    #expect(items.map(\.delivery) == [Delivery(written: 10, received: 20), Delivery(written: 30, lost: 40), nil])
}

private func user(_ id: String, _ delivery: Delivery?, text: String = "hi") -> ConversationItem {
    ConversationItem(id: id, turn: "t", kind: .user(text: text), status: .done, at: delivery?.written, delivery: delivery)
}

private func command(_ id: String, _ line: String, at: Int, status: ItemStatus = .done) -> ConversationItem {
    ConversationItem(
        id: id, turn: "t", kind: .command(command: line, cwd: "/", output: "", exitCode: nil, durationMs: nil), status: status, at: at)
}

private let clock: (Date) -> String = { "@\(Int($0.timeIntervalSince1970))" }

@Test func aMessageWaitingBehindACommandNamesItAndOffersItsStop() {
    let items = [command("c1", "make install", at: 5_000, status: .running), user("u1", Delivery(written: 8_000))]
    let line = DeliveryLine.of(items)["u1"]
    #expect(line == .waiting(behind: "“make install”", written: 8_000, running: 5_000, command: "c1"))
    // The wait is the message's; the command's run, its own.
    #expect(
        line?.words(provider: .claude, now: Date(timeIntervalSince1970: 130), time: clock)
            == "Waiting 2m 2s in Claude Code’s queue, behind “make install” (running 2m 5s)")
}

@Test func aMessageWaitingBehindTheModelHasNoStop() {
    let thinking = ConversationItem(id: "r", turn: "t", kind: .reasoning(text: "…"), status: .running, at: 1_000)
    let line = DeliveryLine.of([thinking, user("u1", Delivery(written: 2_000))])["u1"]
    #expect(line == .waiting(behind: "the model", written: 2_000, running: nil, command: nil))
    #expect(
        line?.words(provider: .codex, now: Date(timeIntervalSince1970: 12), time: clock) == "Waiting 10s in Codex’s queue, behind the model"
    )
}

/// Since it was received, by time: the command it waited behind ended after it in the list but before, so isn't counted.
@Test func aReceivedMessageCountsWhatCameSinceByTime() {
    let items = [
        user("u1", Delivery(written: 1_000, received: 9_000)),
        command("c0", "make install", at: 500),
        command("c1", "zero note \"Building\"", at: 10_000),
        ConversationItem(id: "a1", turn: "t", kind: .agent(text: "On it", finalAnswer: false), status: .done, at: 11_000),
        ConversationItem(
            id: "p1", turn: "t", kind: .tool(name: "mcp__plugin_zero_zero__scratchpad_write", detail: #"{"pad":"ab12","content":"x"}"#),
            status: .done, at: 12_000),
        ConversationItem(id: "v1", turn: "t", kind: .tool(name: "advisor", detail: ""), status: .done, at: 12_500),
        ConversationItem(id: "p2", turn: "t", kind: .tool(name: "zero.zero_ask", detail: ""), status: .done, at: 13_000),
        command("c2", "zero issue ENG-1 over \"Ready\"", at: 14_000, status: .failed),
        ConversationItem(id: "a2", turn: "t", kind: .agent(text: "Done", finalAnswer: true), status: .done, at: 15_000),
    ]
    let line = DeliveryLine.of(items)["u1"]
    #expect(
        line?.words(provider: .claude, now: Date(), time: clock)
            == "Received @9 · since then 4 tool calls, first words @11, 1 note, 1 ask, 1 pad write")
    // Each write through Zero opens its first since: its step (an ask's card), or the pad it wrote.
    let parts = line?.parts(provider: .claude, now: Date(), time: clock) ?? []
    #expect(parts.first { $0.text == "1 note" }?.opens == .item("c1"))
    #expect(parts.first { $0.text == "1 ask" }?.opens == .item("p2"))
    #expect(parts.first { $0.text == "4 tool calls" }?.opens == nil)
    // A window jumped to, newer pages not loaded: the time alone.
    #expect(parts.first { $0.text == "1 pad write" }?.opens == .pad("zero://pad/ab12"))
    #expect(DeliveryLine.of(items, complete: false)["u1"]?.words(provider: .claude, now: Date(), time: clock) == "Received @9")
}

@Test func eachReceivedMessageHasItsOwnTrail() {
    let items = [
        user("u1", Delivery(written: 1_000, received: 1_000)), command("c1", "ls", at: 2_000),
        user("u2", Delivery(written: 3_000, received: 3_000)), command("c2", "ls", at: 4_000),
    ]
    let lines = DeliveryLine.of(items)
    #expect(lines["u1"]?.words(provider: .claude, now: Date(), time: clock) == "Received @1 · since then 2 tool calls")
    #expect(lines["u2"]?.words(provider: .claude, now: Date(), time: clock) == "Received @3 · since then 1 tool call")
}

@Test func aLostMessageSaysTheModelNeverGotIt() {
    let lines = DeliveryLine.of([user("u1", Delivery(written: 1_000, lost: 2_000)), user("u2", nil)])
    #expect(lines["u1"]?.words(provider: .claude, now: Date()) == "The model never got this message")
    #expect(lines["u2"] == nil, "nothing said of it: no line")
}

/// Zero's words and another task's aren't the user's: no line, and no "waiting message" for Stop.
@Test func stopSaysAWaitingMessageStartsTheNextTurn() {
    var conversation = Conversation(id: "t", provider: .claude, cwd: "/")
    conversation.items = [user("z", Delivery(written: 1), text: "<!-- from: zero -->\nCarry on")]
    #expect(DeliveryLine.of(conversation.items).isEmpty)
    #expect(DeliveryLine.stopTip(conversation) == "Stop")
    conversation.items.append(user("u1", Delivery(written: 2)))
    #expect(DeliveryLine.stopTip(conversation) == "Stop. Your waiting message starts the next turn")
    conversation.items[1].delivery?.received = 3
    #expect(DeliveryLine.stopTip(conversation) == "Stop")
}

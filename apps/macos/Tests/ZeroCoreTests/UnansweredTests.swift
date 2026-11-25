import Testing
@testable import ZeroCore

/// A failed turn says so on the user's own message, not on Zero's carry-on line after it.
@Test func aFailedTurnIsMarkedOnTheUsersOwnMessage() {
    var conversation = Conversation(id: "t", provider: .claude, cwd: "/")
    conversation.items = [
        ConversationItem(id: "a1", turn: "t1", kind: .agent(text: "Earlier answer", finalAnswer: true), status: .done),
        ConversationItem(id: "u1", turn: "t2", kind: .user(text: "Fix the title"), status: .done),
        ConversationItem(
            id: "z1", turn: "t3", kind: .user(text: "<!-- from: zero -->\nYour last turn ended on a server error."), status: .done),
    ]
    #expect(conversation.unanswered == nil, "not failed")
    conversation.failure = Failure(kind: .network, message: "API Error: 500", again: nil)
    #expect(conversation.unanswered == "u1")
    conversation.items.append(ConversationItem(id: "a2", turn: "t3", kind: .agent(text: "Done", finalAnswer: true), status: .done))
    #expect(conversation.unanswered == nil, "answered since")
}

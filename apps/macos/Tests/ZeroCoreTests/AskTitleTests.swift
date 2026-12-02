import Foundation
import Testing
@testable import ZeroCore

@Test func anAskHasOneNameInEveryList() {
    let agent = AgentIdentity(name: "a", host: "mac")
    #expect(Ask(kind: .approve, title: "Run the migration on staging", agent: agent).listTitle == "Run the migration on staging?")
    #expect(Ask(kind: .permission, title: "Edit main.swift?", agent: agent).asked == "Edit main.swift?")
    #expect(Ask(kind: .question, title: "Which one", agent: agent).asked == "Which one")
    let run = Ask(kind: .run, title: "Run a command", command: "gh pr checks 151\necho done", agent: agent)
    #expect(run.commandLine == "gh pr checks 151")
    #expect(run.listTitle == "gh pr checks 151")
    let named = Ask(kind: .run, title: "Deploy", command: "make deploy", agent: agent)
    #expect(named.commandLine == nil)
    #expect(named.listTitle == "Deploy")
    #expect(Ask.asking("Allow it") == "Allow it?")
}

@Test func aCardsHeadlineIsOneRule() {
    let agent = AgentIdentity(name: "a", host: "mac")
    #expect(Ask(kind: .run, title: "Deploy", command: "make deploy", agent: agent).headline == "Allow this command?")
    #expect(Ask(kind: .approve, title: "Merge it", agent: agent).headline == "Merge it?")
    #expect(Ask(kind: .question, title: "Pick", body: "Which colour?", agent: agent).headline == "Which colour?")
    #expect(Ask(kind: .question, title: "Pick", agent: agent).headline == "Pick")
    #expect(Ask(kind: .note, title: "n", body: "Done.", agent: agent).headline == "Done.")
    #expect(Ask(kind: .run, title: "Deploy", command: "make deploy", agent: agent).titleLine == "Deploy", "its own title under it")
    #expect(Ask(kind: .run, title: "Run a command", command: "make", agent: agent).titleLine == nil)
    #expect(Ask(kind: .question, title: "Pick", body: "Which colour?", agent: agent).titleLine == "Pick")
    #expect(Ask(kind: .approve, title: "Merge it", agent: agent).titleLine == nil, "its title is the headline")
}

@Test func aFinishedRunReadsOneWay() {
    var run = Ask(kind: .run, title: "Run a command", command: "make", agent: AgentIdentity(name: "a", host: "mac"))
    #expect(run.runEnd == nil, "still waiting")
    run.state = .running
    #expect(run.runEnd == nil, "still running")
    run.state = .answered; run.exitCode = 0
    #expect(run.runEnd == "ran")
    run.exitCode = 1
    #expect(run.runEnd == "ran, exited 1")
    run.exitCode = nil; run.status = "lost"
    #expect(run.runEnd == "lost", "a lost run never says ran")
    #expect(run.runEndTitle == "Lost")
    run.status = nil; run.exitCode = 2
    #expect(run.runEndTitle == "Ran, exited 2")
}

@Test func aRunTheUserStoppedReadsStopped() {
    var run = Ask(kind: .run, title: "Run a command", command: "make", agent: AgentIdentity(name: "a", host: "mac"))
    run.state = .answered; run.status = "stopped"
    #expect(run.runEnd == "stopped", "never ran, never lost")
    #expect(run.runEndTitle == "Stopped")
}

@Test func aWaitingAskOnTheBoardAsksAsItsCardDoes() throws {
    let decode = { (json: String) in try JSONDecoder().decode(BoardRow.Waiting.self, from: Data(json.utf8)) }
    #expect(try decode(#"{"id":"1","title":"Merge it","kind":"approve"}"#).asked == "Merge it?")
    #expect(try decode(#"{"id":"1","title":"Which one","kind":"question"}"#).asked == "Which one")
    #expect(try decode(#"{"id":"1","title":"Merge it"}"#).asked == "Merge it", "an older zerod sends no kind")
}

@Test func aWaitingRunOnTheBoardIsNamedAsTheInboxNamesIt() throws {
    let decode = { (json: String) in try JSONDecoder().decode(BoardRow.Waiting.self, from: Data(json.utf8)) }
    let run = try decode(#"{"id":"1","title":"Run a command","kind":"run","command":"gh pr checks 151"}"#)
    #expect(run.listTitle == "gh pr checks 151")
    #expect(run.isRun)
    #expect(try decode(#"{"id":"1","title":"Deploy","kind":"run","command":"make deploy"}"#).listTitle == "Deploy", "its own title")
    #expect(try decode(#"{"id":"1","title":"Merge it","kind":"approve"}"#).listTitle == "Merge it?")
    #expect(try decode(#"{"id":"1","title":"Run a command"}"#).listTitle == "Run a command", "an older zerod")
}

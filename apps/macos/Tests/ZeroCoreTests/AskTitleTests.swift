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

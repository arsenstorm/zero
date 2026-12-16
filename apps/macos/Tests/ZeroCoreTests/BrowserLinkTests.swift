import Foundation
import Testing
@testable import ZeroCore

/// The iPhone app's own key as a browser (option D): the machines its page hands over, and the probe's answer.
@Test func thePagesMachinesAreReadAndBadEntriesLeftOut() {
    let key = Data(repeating: 7, count: 32).base64EncodedString()
    let said: [[String: Any]] = [
        ["relay": "wss://relay.example", "mac": "abc", "key": key],
        ["relay": "https://relay.example", "mac": "abc", "key": key],
        ["relay": "wss://relay.example", "mac": "", "key": key],
        ["relay": "wss://relay.example", "mac": "abc", "key": Data(count: 8).base64EncodedString()],
        ["relay": "wss://relay.example", "mac": "abc"],
    ]
    #expect(Tunnel.Machine.list(said) == [Tunnel.Machine(relay: "wss://relay.example", mac: "abc", key: Data(repeating: 7, count: 32))])
    #expect(Tunnel.Machine.list(nil).isEmpty)
}

@Test func onlyTheProbesAnswerSaysTheMachineKnowsTheKey() {
    #expect(Tunnel.answered(Data(#"{"id":"probe","ok":true,"result":{"name":"M4"}}"#.utf8)))
    #expect(!Tunnel.answered(Data(#"{"forgotten":true}"#.utf8)))
    #expect(!Tunnel.answered(Data(#"{"id":"probe","ok":false,"error":"no"}"#.utf8)))
    #expect(!Tunnel.answered(Data(#"{"event":"board"}"#.utf8)))
    #expect(!Tunnel.answered(Data("not json".utf8)))
    #expect(Tunnel.forgotten(Data(#"{"forgotten":true}"#.utf8)))
    #expect(!Tunnel.forgotten(Data(#"{"id":"probe","ok":true}"#.utf8)))
}

@Test func aBrowsersHelloSaysItIsABrowser() throws {
    let hello = try JSONEncoder().encode(Tunnel.Hello(name: "iPhone", code: "123456", kind: .browser))
    #expect(String(decoding: hello, as: UTF8.self).contains(#""kind":"browser""#))
}

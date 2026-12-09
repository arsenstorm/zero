import Foundation
import Testing

@testable import ShellRules

@Test func portNotedOrDefault() {
    #expect(Home.port("47311\n") == 47311)
    #expect(Home.port(nil) == 47300)
    #expect(Home.port("nope") == 47300)
    #expect(Home.port("70000") == 47300)
}

@Test func onlyTheHomeOriginStaysInside() {
    let local = Home.local(port: 47300)
    #expect(place(of: URL(string: "http://zero.localhost:47300/t/abc")!, home: local) == .inside)
    #expect(place(of: URL(string: "http://zero.localhost:47301/")!, home: local) == .outside)
    #expect(place(of: URL(string: "https://zero.localhost:47300/")!, home: local) == .outside)
    #expect(place(of: URL(string: "https://github.com/x")!, home: local) == .outside)
    #expect(place(of: URL(string: "mailto:a@b.c")!, home: local) == .outside)
    #expect(place(of: URL(string: "https://console.withzero.dev/inbox")!, home: Home.console) == .inside)
    #expect(place(of: URL(string: "https://console.withzero.dev:443/")!, home: Home.console) == .inside)
    #expect(place(of: URL(string: "about:blank")!, home: local) == .inside)
}

@Test func frameOriginsMatchWithDefaultPorts() {
    #expect(Home.sameOrigin(scheme: "https", host: "console.withzero.dev", port: 0, Home.console))
    #expect(Home.sameOrigin(scheme: "http", host: "zero.localhost", port: 47300, Home.local(port: 47300)))
    #expect(!Home.sameOrigin(scheme: "http", host: "zero.localhost", port: 0, Home.local(port: 47300)))
    #expect(!Home.sameOrigin(scheme: "http", host: "evil.localhost", port: 47300, Home.local(port: 47300)))
}

@Test func zeroLinksMapToThePage() {
    let home = Home.local(port: 47300)
    #expect(place(of: URL(string: "zero://pad/p1#next-steps")!, home: home) == .page("/pads/p1#next-steps"))
    #expect(place(of: URL(string: "zero://pad/p1")!, home: home) == .page("/pads/p1"))
    #expect(
        place(of: URL(string: "zero://pair?relay=wss://relay.withzero.dev&mac=m&key=k&code=c")!, home: home)
            == .load(URL(string: "http://zero.localhost:47300/#relay=wss://relay.withzero.dev&mac=m&key=k&code=c")!))
    #expect(place(of: URL(string: "zero://later/x")!, home: home) == .page("/later/x"))
    #expect(place(of: URL(string: "zero://settings/agentBrowsers")!, home: home) == .page("/settings?row=agentBrowsers"))
    #expect(place(of: URL(string: "zero://settings")!, home: home) == .page("/settings"))
    #expect(place(of: URL(string: "zero://settings/a&b=c")!, home: home) == .drop)
    #expect(place(of: URL(string: "zero://other/x")!, home: home) == .drop)
}

@Test func badgeCountsFromTheTitle() {
    #expect(badge(title: "(3) Zero") == "3")
    #expect(badge(title: "Zero") == "")
    #expect(badge(title: "(0) Zero") == "")
    #expect(badge(title: nil) == "")
}

@Test func aCodeGoesOnlyToZerodsOwnPage() {
    #expect(Home.pairs(Home.local(port: 47300), localPort: 47300))
    #expect(!Home.pairs(Home.local(port: 47300), localPort: nil))
    #expect(!Home.pairs(Home.local(port: 47301), localPort: 47300))
    #expect(!Home.pairs(URL(string: "http://zero.localhost:9999/diag")!, localPort: nil))
    #expect(!Home.pairs(Home.console, localPort: 47300))
}

@Test func reopensTheLastPageOfTheSameHome() {
    let home = Home.local(port: 47300)
    #expect(Home.reopen("http://zero.localhost:47300/t/abc", home: home) == URL(string: "http://zero.localhost:47300/t/abc")!)
    #expect(Home.reopen("https://console.withzero.dev/t/abc", home: home) == home)
    #expect(Home.reopen("about:blank", home: home) == home)
    #expect(Home.reopen(nil, home: home) == home)
}

@Test func textSizeStepsAndEnds() {
    #expect(TextSize.next(1, by: 1) == 1.1)
    #expect(TextSize.next(1, by: -1) == 0.85)
    #expect(TextSize.next(2, by: 1) == nil)
    #expect(TextSize.next(0.75, by: -1) == nil)
    #expect(TextSize.next(1.2, by: 1) == 1.25)
    #expect(TextSize.kept(0) == 1)
    #expect(TextSize.kept(1.25) == 1.25)
}

@Test func notificationActionsAnswerTheAskOrReply() {
    let ask: [AnyHashable: Any] = ["ask": "a1", "options": ["Yes", "No"]]
    #expect(notificationAnswer("option-1", text: nil, data: ask) as NSDictionary? == ["type": "answer", "ask": "a1", "option": 1])
    #expect(notificationAnswer("reply", text: " go on ", data: ask) as NSDictionary? == ["type": "answer", "ask": "a1", "text": "go on"])
    #expect(notificationAnswer("reply", text: "  ", data: ask) == nil)
    let task: [AnyHashable: Any] = ["session": "s1"]
    #expect(notificationAnswer("reply", text: "Ship it", data: task) as NSDictionary? == ["type": "reply", "session": "s1", "text": "Ship it"])
    #expect(notificationAnswer("option-0", text: nil, data: task) == nil)
    #expect(notificationAnswer("com.apple.UNNotificationDefaultActionIdentifier", text: nil, data: ask) == nil)
}

@Test func zerodLateAtLoginKeepsThisMacsPage() {
    // Last on this Mac's page: that page again, on its pairing's port, waited for (the console was never paired).
    let (home, port) = Home.unanswered(saved: "http://zero.localhost:47311/t/abc")
    #expect(home == Home.local(port: 47311) && port == 47311)
    // Last on the console, never anywhere, or elsewhere: the console.
    for saved in ["https://console.withzero.dev/", nil, "http://evil.localhost:47300/", "https://zero.localhost:47300/", "about:blank"] {
        let (home, port) = Home.unanswered(saved: saved)
        #expect(home == Home.console && port == nil)
    }
}

@Test func theConsoleIsOfferedAfterThirtySecondsOnThisMacsPageOnly() {
    #expect(!Home.offersConsole(local: true, waited: 29))
    #expect(Home.offersConsole(local: true, waited: 30))
    #expect(!Home.offersConsole(local: false, waited: 300))
}

import Testing
@testable import ZeroCore

/// Settings' daemon row says, in one line, why the daemon can't start at login: true for each cause.
@Test func theDaemonRowSaysWhyItCantStartAtLogin() {
    #expect(ZerodAgent.whyNot(dev: true, bundle: "/Applications/Zero Dev.app") == "Not in a dev build")
    #expect(ZerodAgent.whyNot(dev: false, bundle: "/Users/a/Downloads/Zero.app") == "Move Zero to Applications to start it at login")
    #expect(
        ZerodAgent.whyNot(dev: false, bundle: "/Applications/Zero.app")
            == "Zero can't add it to Login Items, so the daemon starts when Zero opens")
}

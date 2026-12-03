import Foundation
import Testing
@testable import ZeroCore

/// An agent's `zero` keeps its files (presence, video frames) in the folder of the zerod it talks to: a zerod in a
/// folder of its own keeps its agents there, never in ~/.zero.
@Test func anAgentsZeroFolderIsItsZerods() {
    #expect(Paths.agentDir(["ZERO_DAEMON": "/tmp/x/zerod.sock"]).path == "/tmp/x")
    #expect(Paths.agentDir([:]) == Paths.dir)
    #expect(Paths.agentDir(["ZERO_DAEMON": ""]) == Paths.dir)
}

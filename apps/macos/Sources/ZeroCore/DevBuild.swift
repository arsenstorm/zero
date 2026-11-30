import Foundation

/// Zero Dev: a build for testing Zero beside the user's own (`-Xswiftc -DZERO_DEV`, never in a release). It keeps its
/// state in ~/.zero-dev, talks only to its own zerod (ZERO_DAEMON), and leaves out what is the user's Zero's alone:
/// moving to /Applications, the LaunchAgent, the login item, the updater, the hot key, the menu bar item, launching
/// zerod and taking focus at launch.
public enum DevBuild {
    #if ZERO_DEV
        public static let on = true
    #else
        public static let on = false
    #endif

    /// The home the agents' CLIs keep their files in (their model lists, Claude's config): the user's, and in Zero Dev
    /// its zerod's own (ZERO_DEV_HOME), so it reads the CLIs its agents run with, never the user's.
    public static let home: URL =
        on
        ? ProcessInfo.processInfo.environment["ZERO_DEV_HOME"].map { URL(fileURLWithPath: $0) } ?? userHome : userHome

    // An iPhone has no user's home: its own, which nothing there reads.
    private static var userHome: URL {
        #if os(macOS)
            FileManager.default.homeDirectoryForCurrentUser
        #else
            URL(fileURLWithPath: NSHomeDirectory())
        #endif
    }
}

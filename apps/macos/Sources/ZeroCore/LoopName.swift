import Foundation

/// A loop's name, as zerod keeps it (loops.rs `file`): lowercase ASCII words and digits joined by single hyphens.
public enum LoopName {
    public static let most = 60

    /// The name a typed one becomes: each run of anything else is one hyphen, none at either end.
    public static func slug(_ typed: String) -> String {
        var out = ""
        for c in typed.lowercased() {
            if c.isASCII && (c.isLetter || c.isNumber) {
                out.append(c)
            } else if !out.isEmpty && out.last != "-" {
                out.append("-")
            }
        }
        while out.last == "-" { out.removeLast() }
        return out
    }

    public static func valid(_ name: String) -> Bool {
        !name.isEmpty && name.count <= most && slug(name) == name
    }

    /// Loops by name, numbers in them read as numbers (loop-2 before loop-10), as the pads list sorts its titles.
    public static func sorted(_ loops: [ZerodLink.Loop]) -> [ZerodLink.Loop] {
        loops.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }
}

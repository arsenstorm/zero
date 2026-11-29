import Foundation

/// The line Zero has an agent end its turn with: done (nothing left it can do), waiting (on someone else, or "waiting
/// on <task>"), working, or
/// asked (with the ask's id); "completed" and "blocked", as agents said them before, are done and waiting. The app
/// shows it as the answer's state rather than as words in the answer.
public enum ZeroEnding: Equatable, Sendable {
    case done, waiting, working
    case asked(String)

    /// Compiled once: in place, it was compiled again for every message drawn.
    nonisolated(unsafe) private static let line =
        #/\[zero: (done|completed|waiting(?: on [^\]]+)?|blocked|working|asked ([^\]\s]+)|asked)\]/#

    /// The answer without its ending, and the ending, when its last line is one.
    public static func split(_ text: String) -> (String, ZeroEnding?) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        // Its last line alone: a pattern run over a long answer for a line at its end cost the rail and the timeline
        // tens of milliseconds on the main thread.
        let last = trimmed[(trimmed.lastIndex(of: "\n").map(trimmed.index(after:)) ?? trimmed.startIndex)...]
        guard last.hasPrefix("[zero: "),
            let match = last.wholeMatch(of: Self.line)
        else { return (text, nil) }
        let answer = trimmed[..<last.startIndex].trimmingCharacters(in: .whitespacesAndNewlines)
        // No ask's id: no ask to wait on, so no state of its own, but not words to show either.
        if match.output.1 == "asked" { return (answer, nil) }
        let ending: ZeroEnding =
            switch match.output.1 {
            case "done", "completed": .done
            case "blocked": .waiting
            case "working": .working
            // "waiting on <task>": that task's turn ending wakes it.
            case let kind where kind.hasPrefix("waiting"): .waiting
            default: .asked(String(match.output.2 ?? ""))
            }
        return (answer, ending)
    }
}

/// How long ago something happened, as short as a list's corner: "now", "5m", "8h", "1d", "2w".
public enum Ago {
    public static func short(_ at: Int, now: Int = Int(Date().timeIntervalSince1970 * 1000)) -> String {
        let minutes = max(0, now - at) / 60_000
        switch minutes {
        case ..<1: return "now"
        case ..<60: return "\(minutes)m"
        case ..<(60 * 24): return "\(minutes / 60)h"
        case ..<(60 * 24 * 7): return "\(minutes / (60 * 24))d"
        default: return "\(minutes / (60 * 24 * 7))w"
        }
    }
}

/// When something happened (or will), one way everywhere: "5:39 PM" today, "Oct 7 at 5:39 PM" before, with the year once
/// it isn't this one; in the user's own clock and words. A list's corner, short of room, takes `Ago.short` instead.
public enum When {
    public static func stamp(_ date: Date, now: Date = Date(), calendar: Calendar = .current, locale: Locale = .current) -> String {
        var style = Date.FormatStyle(locale: locale, calendar: calendar, timeZone: calendar.timeZone)
        if calendar.isDate(date, inSameDayAs: now) { return date.formatted(style.hour().minute()) }
        style = style.month(.abbreviated).day()
        if !calendar.isDate(date, equalTo: now, toGranularity: .year) { style = style.year() }
        return date.formatted(style.hour().minute())
    }
}

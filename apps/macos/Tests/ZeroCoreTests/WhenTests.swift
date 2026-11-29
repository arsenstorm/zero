import Foundation
import Testing
@testable import ZeroCore

/// When something happened, one way everywhere: the time today, the day and time before, the year once it isn't this one.
@Test func whenSaysTheTimeTodayAndTheDayBefore() {
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = TimeZone(identifier: "Europe/London")!
    let locale = Locale(identifier: "en_US")
    func at(_ y: Int, _ m: Int, _ d: Int, _ h: Int, _ min: Int) -> Date {
        calendar.date(from: DateComponents(year: y, month: m, day: d, hour: h, minute: min))!
    }
    let now = at(2026, 11, 29, 18, 0)
    func stamp(_ date: Date) -> String {
        When.stamp(date, now: now, calendar: calendar, locale: locale).replacingOccurrences(of: "\u{202F}", with: " ")
    }
    // The parts, not the system's joiners between them ("Nov 26 at 9:12 AM" here), which a macOS may change.
    #expect(stamp(at(2026, 11, 29, 9, 5)) == "9:05 AM", "today: the time alone")
    let before = stamp(at(2026, 11, 26, 9, 12))
    #expect(before.hasPrefix("Nov 26") && before.hasSuffix("9:12 AM") && !before.contains("2026"))
    let lastYear = stamp(at(2025, 10, 7, 17, 39))
    #expect(lastYear.hasPrefix("Oct 7, 2025") && lastYear.hasSuffix("5:39 PM"))
    let coming = stamp(at(2026, 12, 1, 10, 0))
    #expect(coming.hasPrefix("Dec 1") && coming.hasSuffix("10:00 AM"), "a time to come reads the same way")
    let h24 = When.stamp(at(2026, 11, 29, 17, 39), now: now, calendar: calendar, locale: Locale(identifier: "en_GB"))
    #expect(h24 == "17:39", "the user's own clock, 24-hour where theirs is")
}

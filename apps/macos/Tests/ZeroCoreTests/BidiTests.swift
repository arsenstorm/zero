import Testing
@testable import ZeroCore

/// A paragraph runs the way its first strong letter does (Unicode's P2): digits, marks and Markdown's own characters
/// don't count.
@Test func aParagraphRunsAsItsFirstLetter() {
    #expect(Bidi.rightToLeft("هل نحذف الإعداد القديم؟"))
    #expect(Bidi.rightToLeft("**1.** שלום world"))
    #expect(!Bidi.rightToLeft("Fix the 💳 checkout: هل"))
    #expect(!Bidi.rightToLeft("要删除旧的设置吗？"))
    #expect(!Bidi.rightToLeft("123 — !"))
    #expect(!Bidi.rightToLeft(""))
}

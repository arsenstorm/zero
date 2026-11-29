import Foundation

/// Which way text runs, by its first strong letter (Unicode's rule P2): Hebrew, Arabic and the scripts beside them run
/// right to left; any other letter left to right; digits, punctuation, symbols and emoji decide nothing.
public enum Bidi {
    public static func rightToLeft(_ text: some StringProtocol) -> Bool {
        for scalar in text.unicodeScalars {
            if rtl.contains(where: { $0.contains(scalar.value) }) { return true }
            if scalar.properties.isAlphabetic { return false }
        }
        return false
    }

    /// Hebrew, Arabic, Syriac, Thaana, N'Ko and their supplements, and their presentation forms.
    private static let rtl: [ClosedRange<UInt32>] = [0x0590...0x08FF, 0xFB1D...0xFDFF, 0xFE70...0xFEFF, 0x1E800...0x1EFFF]
}

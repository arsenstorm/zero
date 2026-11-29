import Foundation

/// The words a task starts from to pick up an item saved for later.
public func laterPickUp(_ item: ZerodLink.LaterItem) -> String {
    "Pick up \(item.link): \(item.note)\n\nRead it in full first with `zero later view \(item.id)`, and mark it done with `zero later done \(item.id)` once it is."
}

/// The artifact as an item's page shows it, under the note: a first `#` heading that says the note again (most of
/// the same words) left out.
public func laterBody(_ artifact: String, note: String) -> String {
    let lines = artifact.split(separator: "\n", omittingEmptySubsequences: false).drop { $0.allSatisfy(\.isWhitespace) }
    guard let first = lines.first, first.hasPrefix("# ") else { return artifact }
    let words = { (text: Substring) in
        Set(text.lowercased().split { !$0.isLetter && !$0.isNumber }.map(String.init))
    }
    let heading = words(first.dropFirst(2)), said = words(Substring(note))
    let union = heading.union(said).count
    guard union > 0, Double(heading.intersection(said).count) / Double(union) >= 0.6 else { return artifact }
    return lines.dropFirst().drop { $0.allSatisfy(\.isWhitespace) }.joined(separator: "\n")
}

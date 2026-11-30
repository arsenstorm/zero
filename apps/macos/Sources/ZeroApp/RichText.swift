import AppKit
import SwiftUI
import ZeroCore

// An answer laid out as one native text view, so a selection runs across its paragraphs, lists and code, with room
// between lines as Codex's answers have: Markdown's blocks become paragraph styles, and what Text can't draw (the
// rounded pill behind inline code, a code block's panel, a quote's bar, a rule) is drawn behind the text.

extension NSAttributedString.Key {
    static let zeroCode = NSAttributedString.Key("zeroCode")
    static let zeroCodeBlock = NSAttributedString.Key("zeroCodeBlock")
    static let zeroQuote = NSAttributedString.Key("zeroQuote")
    static let zeroRule = NSAttributedString.Key("zeroRule")
    /// A table row with a hairline under it (the header, every row but the last): its index, so rows stay apart.
    static let zeroTableRule = NSAttributedString.Key("zeroTableRule")
    /// A token of the composer's in the words (@loop, /skill): its yellow pill, in the token's own colour.
    static let zeroToken = NSAttributedString.Key("zeroToken")
    /// What a token opens when clicked (a loop); not a link, which the view would colour as one.
    static let zeroOpens = NSAttributedString.Key("zeroOpens")
    /// An image an agent shows (`![…](/path)`), by its file: a click opens it in the image viewer.
    static let zeroPicture = NSAttributedString.Key("zeroPicture")
}

enum RichMarkdown {
    private static let rendered: NSCache<NSString, NSAttributedString> = {
        // Every task's latest messages, styled ahead at launch (WorkspaceView): at 500, tasks past 20 or so evicted
        // each other.
        let cache = NSCache<NSString, NSAttributedString>(); cache.countLimit = 2000; return cache
    }()

    /// The text as rendered before, or rendered now and kept: a message that hasn't changed isn't parsed and styled
    /// again each time its view is drawn. The same rendering is the same object, which the view checks for.
    /// `links`: what its links depend on (MarkdownText.Links.key).
    /// `page`: a document shown as a page (Later's), in a pad's type scale.
    static func cached(
        _ text: String, size: CGFloat, compact: Bool, page: Bool = false, links: String, render: () -> NSAttributedString
    ) -> NSAttributedString {
        let key = "\(size)|\(compact)|\(page)|\(links)|\(text)" as NSString
        if let kept = rendered.object(forKey: key) { return kept }
        let made = render()
        rendered.setObject(made, forKey: key)
        return made
    }

    /// The text as rendered before, if it has been.
    /// A code block as its monospaced lines alone, at the text's own indent: for a bubble, which is already its
    /// background. Its lines still copy as lines.
    static func flat(_ text: NSAttributedString) -> NSAttributedString {
        let out = NSMutableAttributedString(attributedString: text)
        out.enumerateAttribute(.zeroCodeBlock, in: NSRange(location: 0, length: out.length)) { value, range, _ in
            guard value != nil else { return }
            out.removeAttribute(.zeroCodeBlock, range: range)
            guard
                let style = (out.attribute(.paragraphStyle, at: range.location, effectiveRange: nil) as? NSParagraphStyle)?.mutableCopy()
                    as? NSMutableParagraphStyle
            else { return }
            style.headIndent = max(0, style.headIndent - 12)
            style.firstLineHeadIndent = max(0, style.firstLineHeadIndent - 12)
            style.tailIndent = 0
            style.paragraphSpacingBefore = 0
            out.addAttribute(.paragraphStyle, value: style, range: range)
        }
        return out
    }

    static func kept(_ text: String, size: CGFloat, compact: Bool, page: Bool = false, links: String) -> NSAttributedString? {
        rendered.object(forKey: "\(size)|\(compact)|\(page)|\(links)|\(text)" as NSString)
    }

    private static let renderedBlocks: NSCache<NSString, NSAttributedString> = {
        let cache = NSCache<NSString, NSAttributedString>(); cache.countLimit = 4000; return cache
    }()

    /// The blocks as one attributed text; `inline` reads what's inside a line (bold, code, links), and a table cell's row
    /// (its cells), where a commit in it finds its pull request. With a `key` (what
    /// the inline links depend on), each top-level block is kept once rendered: an answer still streaming grows by
    /// its last block, and only that one is parsed and styled again.
    /// `growing`: the text is still arriving, and its last block isn't kept (it's different next frame; kept, every
    /// frame's would push out blocks the page needs).
    static func render(
        _ blocks: [MarkdownBlock], size: CGFloat, inline: (_ text: String, _ row: String?) -> AttributedString, key: String? = nil,
        growing: Bool = false,
        trimmed: Bool = true,
        page: Bool = false
    ) -> NSAttributedString {
        let out = NSMutableAttributedString()
        if let key {
            for (index, block) in blocks.enumerated() {
                if growing && index == blocks.count - 1 {
                    let piece = NSMutableAttributedString()
                    append([block], depth: 0, into: piece, size: size, page: page, inline: inline)
                    out.append(piece)
                    continue
                }
                let name = "\(key)|\(size)|\(page)|\(String(describing: block))" as NSString
                if let kept = renderedBlocks.object(forKey: name) { out.append(kept); continue }
                let piece = NSMutableAttributedString()
                append([block], depth: 0, into: piece, size: size, page: page, inline: inline)
                renderedBlocks.setObject(piece, forKey: name)
                out.append(piece)
            }
        } else {
            append(blocks, depth: 0, into: out, size: size, page: page, inline: inline)
        }
        // No space after the last paragraph: the view ends where the text does.
        if trimmed, out.length > 0, out.string.hasSuffix("\n") { out.deleteCharacters(in: NSRange(location: out.length - 1, length: 1)) }
        directed(out)
        return out
    }

    /// Each paragraph set the way it runs, by its first strong letter: natural alignment goes by the app's language,
    /// so an Arabic answer started at the left with its full stop there.
    private static func directed(_ out: NSMutableAttributedString) {
        let string = out.string as NSString
        var at = 0
        while at < string.length {
            let paragraph = string.paragraphRange(for: NSRange(location: at, length: 0))
            at = NSMaxRange(paragraph)
            // Prose only: a code block keeps its lines as written, and a table's cells their columns' order.
            guard Bidi.rightToLeft(string.substring(with: paragraph)),
                out.attribute(.zeroCodeBlock, at: paragraph.location, effectiveRange: nil) == nil
            else { continue }
            out.enumerateAttribute(.paragraphStyle, in: paragraph) { value, range, _ in
                if let blocks = (value as? NSParagraphStyle)?.textBlocks, !blocks.isEmpty { return }
                let turned = (value as? NSParagraphStyle)?.mutableCopy() as? NSMutableParagraphStyle ?? NSMutableParagraphStyle()
                turned.alignment = .right
                turned.baseWritingDirection = .rightToLeft
                out.addAttribute(.paragraphStyle, value: turned, range: range)
            }
        }
    }

    /// The same text quieter, for a preview beside the page: headings at the text's own size, code without its pill,
    /// less room between lines and paragraphs.
    static func compact(_ text: NSAttributedString, size: CGFloat) -> NSAttributedString {
        let out = NSMutableAttributedString(attributedString: text)
        let whole = NSRange(location: 0, length: out.length)
        out.enumerateAttribute(.font, in: whole) { value, range, _ in
            guard let font = value as? NSFont, font.pointSize > size + 0.1, !font.fontDescriptor.symbolicTraits.contains(.monoSpace) else {
                return
            }
            out.addAttribute(.font, value: NSFont.systemFont(ofSize: size, weight: .semibold), range: range)
        }
        out.removeAttribute(.zeroCode, range: whole)
        out.removeAttribute(.kern, range: whole)
        out.enumerateAttribute(.paragraphStyle, in: whole) { value, range, _ in
            guard let style = (value as? NSParagraphStyle)?.mutableCopy() as? NSMutableParagraphStyle else { return }
            style.lineSpacing = round(size * 0.28)
            style.paragraphSpacing = min(style.paragraphSpacing, round(size * 0.5))
            style.paragraphSpacingBefore = 0
            out.addAttribute(.paragraphStyle, value: style, range: range)
        }
        return out
    }

    private static let indentStep: CGFloat = 20

    private static func style(size: CGFloat, indent: CGFloat = 0, first: CGFloat? = nil, after: CGFloat, before: CGFloat = 0)
        -> NSMutableParagraphStyle
    {
        let style = NSMutableParagraphStyle()
        // About 1.5 lines from baseline to baseline, as the web's text has.
        style.lineSpacing = round(size * 0.42)
        style.headIndent = indent
        style.firstLineHeadIndent = first ?? indent
        style.paragraphSpacing = after
        style.paragraphSpacingBefore = before
        return style
    }

    private static func append(
        _ blocks: [MarkdownBlock], depth: Int, into out: NSMutableAttributedString, size: CGFloat, page: Bool = false,
        inline: (_ text: String, _ row: String?) -> AttributedString,
        tight: Bool = false
    ) {
        let indent = CGFloat(depth) * indentStep
        let gap = tight ? round(size * 0.35) : round(size * 0.8)
        for block in blocks {
            switch block {
            case let .heading(level, text):
                let step = min(level, 6) - 1
                // A page's headings are a pad's (MarkdownStyle): 22 / 18 / 16 / 15, semibold.
                let sizes: [CGFloat] = page ? [22, 18, 16, 15, size, size] : [size + 5, size + 3, size + 1.5, size + 0.5, size, size]
                let font = NSFont.systemFont(ofSize: sizes[step], weight: .semibold)
                out.append(
                    line(
                        inline(text, nil), font: font,
                        style: style(size: size, indent: indent, after: round(size * 0.4), before: level <= 2 ? round(size * 0.6) : 0)))
            case let .paragraph(text):
                out.append(line(inline(text, nil), font: .systemFont(ofSize: size), style: style(size: size, indent: indent, after: gap)))
            case let .list(ordered, start, items):
                for (index, item) in items.enumerated() {
                    let marker = ordered ? "\(start + index)." : "•"
                    let text = NSMutableAttributedString(
                        string: marker + "\t",
                        attributes: [.font: NSFont.systemFont(ofSize: size), .foregroundColor: NSColor.secondaryLabelColor])
                    // A bullet larger than the text's own "•" (a speck beside it): the heavy weight's, as large as one at
                    // 1.4 times the size and centred on the letters' middle, at the text's own size, so the item's first
                    // line is as tall as the lines under it (a larger font made it taller, its gap below wider).
                    if !ordered {
                        text.addAttribute(
                            .font, value: NSFont.systemFont(ofSize: size, weight: .heavy), range: NSRange(location: 0, length: 1))
                    }
                    text.append(styled(inline(item.text, nil), font: .systemFont(ofSize: size)))
                    // A page's lists are a pad's (MarkdownStyle, PadTextField): the bullet at the text's edge, the
                    // words 24 pt in, items 24 pt apart (5 pt between lines, 2 after), so a note reads alike as it's
                    // written and saved.
                    let hang = indent + (page ? 24 : indentStep)
                    let paragraph = style(
                        size: size, indent: hang, first: indent + (ordered || page ? 0 : 4),
                        after: index == items.count - 1 && item.children.isEmpty ? gap : round(size * 0.3))
                    if page {
                        paragraph.lineSpacing = 5
                        if index < items.count - 1 || !item.children.isEmpty { paragraph.paragraphSpacing = 2 }
                    }
                    paragraph.tabStops = [NSTextTab(textAlignment: .left, location: hang)]
                    paragraph.defaultTabInterval = indentStep
                    text.addAttribute(.paragraphStyle, value: paragraph, range: NSRange(location: 0, length: text.length))
                    text.append(NSAttributedString(string: "\n"))
                    out.append(text)
                    if !item.children.isEmpty {
                        append(
                            item.children, depth: depth + 1, into: out, size: size, page: page, inline: inline,
                            tight: index < items.count - 1)
                    }
                }
            case let .code(code):
                // One paragraph however many lines (line separators within), so its panel is one shape.
                let text = NSMutableAttributedString(
                    string: code.replacingOccurrences(of: "\n", with: "\u{2028}"),
                    attributes: [
                        .font: NSFont.monospacedSystemFont(ofSize: size - 1.5, weight: .regular), .foregroundColor: NSColor.labelColor,
                    ])
                let paragraph = style(size: size - 1.5, indent: indent + 12, after: gap + 8, before: 8)
                paragraph.tailIndent = -12
                text.addAttributes([.paragraphStyle: paragraph, .zeroCodeBlock: true], range: NSRange(location: 0, length: text.length))
                text.append(NSAttributedString(string: "\n"))
                out.append(text)
            case let .quote(text):
                let quoted = line(
                    inline(text, nil), font: .systemFont(ofSize: size), style: style(size: size, indent: indent + 14, after: gap),
                    color: .secondaryLabelColor)
                quoted.addAttribute(.zeroQuote, value: true, range: NSRange(location: 0, length: quoted.length - 1))
                out.append(quoted)
            case let .table(rows):
                out.append(table(rows, size: size, indent: indent, after: gap, inline: inline))
            case let .image(path, alt):
                out.append(picture(path, alt: alt, size: size, indent: indent, after: gap))
            case .rule:
                let rule = NSMutableAttributedString(
                    string: " \n",
                    attributes: [.font: NSFont.systemFont(ofSize: size), .paragraphStyle: style(size: size, indent: indent, after: gap)])
                rule.addAttribute(.zeroRule, value: true, range: NSRange(location: 0, length: 1))
                out.append(rule)
            }
        }
    }

    /// An image an agent shows: the file itself, no wider than an answer's column reads, kept to its proportions; its
    /// words when it can't be read.
    private static func picture(_ path: String, alt: String, size: CGFloat, indent: CGFloat, after: CGFloat) -> NSAttributedString {
        let paragraph = style(size: size, indent: indent, after: after)
        // Another Mac's file (Joined): its words until it's in from there (HostPictures styles the answers again then).
        let image = HostImages.remote(path) ? HostPictures.image(path) : NSImage(contentsOfFile: path)
        guard let image, image.size.width > 0, image.size.height > 0 else {
            return line(
                AttributedString(alt.isEmpty ? path : alt), font: .systemFont(ofSize: size), style: paragraph, color: .secondaryLabelColor)
        }
        let scale = min(1, 560 / image.size.width, 420 / image.size.height)
        image.size = NSSize(width: round(image.size.width * scale), height: round(image.size.height * scale))
        // Drawn through a cell of its own, as the image pills are: answers are laid out by TextKit 1, which keeps an
        // attachment's `image` but draws nothing for it.
        let attachment = NSTextAttachment()
        attachment.attachmentCell = PictureCell(imageCell: image)
        let out = NSMutableAttributedString(attachment: attachment)
        out.append(NSAttributedString(string: "\n"))
        out.addAttributes([.paragraphStyle: paragraph], range: NSRange(location: 0, length: out.length))
        out.addAttributes([.zeroPicture: path, .cursor: NSCursor.pointingHand], range: NSRange(location: 0, length: 1))
        return out
    }

    private static func line(_ text: AttributedString, font: NSFont, style: NSParagraphStyle, color: NSColor = .labelColor)
        -> NSMutableAttributedString
    {
        let out = styled(text, font: font, color: color)
        out.addAttribute(.paragraphStyle, value: style, range: NSRange(location: 0, length: out.length))
        out.append(NSAttributedString(string: "\n", attributes: [.paragraphStyle: style, .font: font]))
        return out
    }

    /// What Markdown says inside a line, as AppKit attributes: bold and italic in the font, code in a pill, links.
    private static func styled(_ text: AttributedString, font: NSFont, color: NSColor = .labelColor) -> NSMutableAttributedString {
        let out = NSMutableAttributedString()
        for run in text.runs {
            let piece = String(text[run.range].characters)
            var attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color]
            let intent = run.inlinePresentationIntent ?? []
            var traits: NSFontDescriptor.SymbolicTraits = []
            if intent.contains(.stronglyEmphasized) { traits.insert(.bold) }
            if intent.contains(.emphasized) { traits.insert(.italic) }
            if !traits.isEmpty {
                attributes[.font] = NSFont(descriptor: font.fontDescriptor.withSymbolicTraits(traits), size: font.pointSize) ?? font
            }
            if intent.contains(.strikethrough) { attributes[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
            if intent.contains(.code) {
                attributes[.font] = NSFont.monospacedSystemFont(ofSize: font.pointSize * 0.88, weight: .regular)
                attributes[.zeroCode] = true
            }
            // A link into a task's conversation ("#bench-plan" within it, zero://task/<id>#…): opened by Zero, at the passage.
            if let link = run.link,
                link.scheme == "zero" && link.host == "task" || link.scheme == nil && link.host == nil && link.fragment != nil,
                let opens = link.scheme == nil ? URL(string: "zero://task/#" + (link.fragment ?? "")) : link
            {
                attributes[.zeroOpens] = opens; attributes[.cursor] = NSCursor.pointingHand
                linkLook(&attributes, font: font, traits: traits)
                out.append(NSAttributedString(string: piece, attributes: attributes))
                continue
            }
            if let link = run.link, link.scheme == "zero", link.host == "loop" || link.host == "skill" || link.host == "pad" {
                attributes[.font] = NSFont.systemFont(ofSize: font.pointSize, weight: .medium)
                attributes[.foregroundColor] = Theme.tokenText
                attributes[.zeroToken] = true
                if link.host == "loop" || link.host == "pad" { attributes[.zeroOpens] = link; attributes[.cursor] = NSCursor.pointingHand }
                let added = NSMutableAttributedString(string: piece, attributes: attributes)
                if out.length > 0 { out.addAttribute(.kern, value: 6, range: NSRange(location: out.length - 1, length: 1)) }
                if added.length > 0 { added.addAttribute(.kern, value: 6, range: NSRange(location: added.length - 1, length: 1)) }
                out.append(added)
                continue
            }
            // A path that's there (SlashWord): opened by Zero, a file shown in Finder, a folder where "Open in" opens it.
            if let link = run.link, link.isFileURL, ImageToken.number(inLabel: piece) == nil {
                attributes[.zeroOpens] = link; attributes[.cursor] = NSCursor.pointingHand
                linkLook(&attributes, font: font, traits: traits)
                out.append(NSAttributedString(string: piece, attributes: attributes))
                continue
            }
            // A link's colour is its own, in the text (not the view's link style): so it fades in with the words around
            // it as they stream, rather than showing at full strength ahead of them.
            if let link = run.link { attributes[.link] = link; linkLook(&attributes, font: font, traits: traits) }
            // An image's token (ImageToken.linked): its pill, which opens the image.
            if let link = run.link, link.isFileURL, let named = ImageToken.number(inLabel: piece) {
                let token = NSMutableAttributedString(attributedString: ImageToken.attachment(named.number, font: font, video: named.video))
                token.addAttribute(.link, value: link, range: NSRange(location: 0, length: 1))
                out.append(token)
                continue
            }
            let added = NSMutableAttributedString(string: piece, attributes: attributes)
            // Room for the pill on either side of code: a little space after what comes before it, and after its last letter.
            if intent.contains(.code), added.length > 0 {
                if out.length > 0 { out.addAttribute(.kern, value: 6, range: NSRange(location: out.length - 1, length: 1)) }
                added.addAttribute(.kern, value: 6, range: NSRange(location: added.length - 1, length: 1))
            }
            out.append(added)
        }
        // Punctuation after code sits at its pill (kern 4, not 6): "`users`," with no gap before the comma.
        let string = out.string as NSString
        out.enumerateAttribute(.zeroCode, in: NSRange(location: 0, length: out.length)) { value, range, _ in
            let next = NSMaxRange(range)
            guard value != nil, next < string.length, ",.;:)!?".utf16.contains(string.character(at: next)) else { return }
            out.addAttribute(.kern, value: 4, range: NSRange(location: next - 1, length: 1))
        }
        return out
    }

    /// A link in prose: the primary colour, medium, a solid underline; no blue (a property's link is dashed instead).
    private static func linkLook(_ attributes: inout [NSAttributedString.Key: Any], font: NSFont, traits: NSFontDescriptor.SymbolicTraits) {
        attributes[.foregroundColor] = NSColor.labelColor
        // In the words' own colour, so it fades in with them as they stream.
        attributes[.underlineStyle] = NSUnderlineStyle.single.rawValue
        // Bold or italic keep their own font; plain words take medium.
        if traits.isEmpty, !(attributes[.zeroCode] as? Bool ?? false) {
            attributes[.font] = NSFont.systemFont(ofSize: font.pointSize, weight: .medium)
        }
    }

    private static func table(
        _ rows: [[String]], size: CGFloat, indent: CGFloat, after: CGFloat, inline: (_ text: String, _ row: String?) -> AttributedString
    )
        -> NSAttributedString
    {
        let out = NSMutableAttributedString()
        let columns = rows.map(\.count).max() ?? 0
        let table = NSTextTable()
        table.numberOfColumns = columns
        // Columns as wide as their content asks (TableColumns), as shares of the table, so it fits any width.
        table.layoutAlgorithm = .fixedLayoutAlgorithm
        table.setValue(100, type: .percentageValueType, for: .width)
        table.collapsesBorders = true
        table.setWidth(indent, type: .absoluteValueType, for: .margin, edge: .minX)
        // The header as a list's column headings are: 12 medium secondary.
        let font = { (r: Int) in r == 0 ? NSFont.systemFont(ofSize: 12, weight: .medium) : NSFont.systemFont(ofSize: size) }
        let cells = rows.enumerated().map { r, row in
            (0..<columns).map { c in
                styled(
                    inline(c < row.count ? row[c] : "", row.joined(separator: " | ")), font: font(r),
                    color: r == 0 ? .secondaryLabelColor : .labelColor)
            }
        }
        let padding = { (c: Int) -> CGFloat in (c == 0 ? 0 : 6) + (c == columns - 1 ? 0 : 14) }
        var natural = [CGFloat](repeating: 0, count: columns), least = natural
        for (r, row) in cells.enumerated() {
            for (c, cell) in row.enumerated() {
                natural[c] = max(natural[c], ceil(cell.size().width) + padding(c))
                let word =
                    cell.string.split(whereSeparator: \.isWhitespace).map {
                        NSAttributedString(string: String($0), attributes: [.font: font(r)]).size().width
                    }.max() ?? 0
                least[c] = max(least[c], ceil(word) + padding(c))
            }
        }
        // ponytail: shares worked out for a 700 pt table, about a conversation's column; a much narrower one keeps them.
        let widths = TableColumns.widths(natural: natural, least: least, total: 700)
        for r in rows.indices {
            for c in 0..<columns {
                let block = NSTextTableBlock(table: table, startingRow: r, rowSpan: 1, startingColumn: c, columnSpan: 1)
                block.setWidth(6, type: .absoluteValueType, for: .padding)
                // Room between columns, none at the table's outer edges: the first column's words start where the
                // paragraphs around the table do (6 pt in, they read as out of line).
                block.setWidth(c == 0 ? 0 : 6, type: .absoluteValueType, for: .padding, edge: .minX)
                block.setWidth(c == columns - 1 ? 0 : 14, type: .absoluteValueType, for: .padding, edge: .maxX)
                // A hairline under the header and between rows, so it reads as a table, not loose text.
                block.setWidth(r == rows.count - 1 ? 0 : 1, type: .absoluteValueType, for: .border, edge: .maxY)
                block.setBorderColor(Theme.strokeColor)
                block.setValue(widths[c] / 700 * 100, type: .percentageValueType, for: .width)
                let paragraph = style(size: size, after: 0)
                paragraph.textBlocks = [block]
                let cell = NSMutableAttributedString(attributedString: cells[r][c])
                cell.append(NSAttributedString(string: "\n"))
                cell.addAttributes([.paragraphStyle: paragraph], range: NSRange(location: 0, length: cell.length))
                // The row's rule, drawn by RichLayoutManager: the block's own border never showed.
                if r < rows.count - 1 { cell.addAttribute(.zeroTableRule, value: r, range: NSRange(location: 0, length: cell.length)) }
                out.append(cell)
            }
        }
        // Room after the table, on an empty paragraph of its own.
        out.append(
            NSAttributedString(
                string: "\n", attributes: [.font: NSFont.systemFont(ofSize: 4), .paragraphStyle: style(size: 4, after: after)]))
        return out
    }
}

/// Draws what the attributes ask for behind the text: rounded pills for inline code, a panel for a code block, a bar for
/// a quote, a hairline for a rule.
final class RichLayoutManager: NSLayoutManager {
    /// How far a code block's panel reaches above and below its text.
    static let reach: CGFloat = 8
    /// A link's underline this much lower than AppKit puts it, clear of the letters' descenders.
    static let underlineGap: CGFloat = 2

    override func drawUnderline(
        forGlyphRange glyphRange: NSRange, underlineType: NSUnderlineStyle, baselineOffset: CGFloat, lineFragmentRect: NSRect,
        lineFragmentGlyphRange: NSRange, containerOrigin: NSPoint
    ) {
        super.drawUnderline(
            forGlyphRange: glyphRange, underlineType: underlineType, baselineOffset: baselineOffset + Self.underlineGap,
            lineFragmentRect: lineFragmentRect, lineFragmentGlyphRange: lineFragmentGlyphRange, containerOrigin: containerOrigin)
    }

    /// A code block's panel: 12 pt either side of its text, `reach` above and below; where the copy button goes too.
    static func panel(for range: NSRange, storage: NSTextStorage, manager: NSLayoutManager, container: NSTextContainer, origin: NSPoint)
        -> NSRect
    {
        let rect = manager.boundingRect(
            forGlyphRange: manager.glyphRange(forCharacterRange: range, actualCharacterRange: nil), in: container)
        let style = storage.attribute(.paragraphStyle, at: range.location, effectiveRange: nil) as? NSParagraphStyle
        let left = (style?.headIndent ?? 12) - 12 + container.lineFragmentPadding
        return NSRect(
            x: origin.x + left, y: origin.y + rect.minY - reach, width: container.size.width - left - container.lineFragmentPadding,
            height: rect.height + 2 * reach)
    }

    /// The selection's highlight on each line as wide as what's selected on it, and as tall as the line (not the room
    /// after a paragraph): AppKit's ran to the text's right edge on lines that wrap and through the gap between items,
    /// whitespace that isn't there.
    override func fillBackgroundRectArray(
        _ rectArray: UnsafePointer<NSRect>, count rectCount: Int, forCharacterRange charRange: NSRange, color: NSColor
    ) {
        guard let container = textContainers.first else {
            return super.fillBackgroundRectArray(rectArray, count: rectCount, forCharacterRange: charRange, color: color)
        }
        // A selection carried across messages is one: each shows it as the active one does, not greyed.
        // (Known by what's filled, its own selection, not by colour: the inactive one AppKit hands over isn't the
        // system's named one.)
        // One colour, Codex's: a neutral grey, whether the window is active or the selection is carried across
        // messages (AppKit greys an inactive one, and its accent blue read heavy over a whole answer).
        let color = Theme.selection
        // Set to fill with: AppKit sets its own before asking, and fills with what's set, not with what it's given.
        color.setFill()
        // Each of AppKit's rects on its own (it draws a selection in pieces), and each line it covers (one rect can span
        // the lines selected whole): a band per line, over the selected words alone (not the line's end after its
        // last word, not a newline's room to the edge) and a body line tall, so a line with a bullet (its glyph
        // larger) is no taller, and the room after a paragraph gets none.
        let selected = glyphRange(forCharacterRange: charRange, actualCharacterRange: nil)
        let text = textStorage?.string as NSString?
        var placed: [NSRect] = []
        for i in 0..<rectCount {
            let rect = rectArray[i]
            let local = rect.offsetBy(dx: -drawnAt.x, dy: -drawnAt.y)
            let covered = glyphRange(forBoundingRect: local, in: container)
            enumerateLineFragments(forGlyphRange: covered) { fragment, used, _, lineGlyphs, _ in
                var picked = NSIntersectionRange(lineGlyphs, selected)
                // Its trailing spaces and newline off: they're no words, and a newline's box runs to the edge.
                while picked.length > 0, let text, case let c = text.character(at: self.characterIndexForGlyph(at: NSMaxRange(picked) - 1)),
                    let scalar = Unicode.Scalar(c), CharacterSet.whitespacesAndNewlines.contains(scalar)
                { picked.length -= 1 }
                guard picked.length > 0, used.minY < local.maxY, used.maxY > local.minY else { return }
                let words = self.boundingRect(forGlyphRange: picked, in: container)
                let style =
                    self.textStorage?.attribute(.paragraphStyle, at: self.characterIndexForGlyph(at: picked.location), effectiveRange: nil)
                    as? NSParagraphStyle
                // Around its words, from their baseline: their tallest ascender above and deepest descender below (a
                // bullet, larger and raised, left out), and half the line spacing either side, so one line's band meets
                // the next's, and a paragraph's last line, or the text's, is as tall as any other. Laid on each line's
                // room instead, AppKit's room after a paragraph (there, but not at the text's end) and code's taller
                // font put bands low or high.
                let lineChars = self.characterRange(forGlyphRange: lineGlyphs, actualGlyphRange: nil)
                var ascent: CGFloat = 0, descent: CGFloat = 0
                self.textStorage?.enumerateAttributes(in: lineChars) { attributes, _, _ in
                    guard let face = attributes[.font] as? NSFont, (attributes[.baselineOffset] as? CGFloat ?? 0) == 0 else { return }
                    ascent = max(ascent, face.ascender); descent = max(descent, -face.descender)
                }
                let spacing = style?.lineSpacing ?? 0
                let baseline = fragment.minY + self.location(forGlyphAt: NSMaxRange(picked) - 1).y
                let minY = ascent > 0 ? baseline - ascent - spacing / 2 : used.minY
                let maxY = ascent > 0 ? baseline + descent + spacing / 2 : used.maxY
                let minX = words.minX, maxX = words.maxX
                guard maxX - minX > 0.5, maxY > minY else { return }
                placed.append(
                    NSRect(x: minX, y: minY, width: maxX - minX, height: maxY - minY).offsetBy(dx: self.drawnAt.x, dy: self.drawnAt.y))
            }
        }
        guard !placed.isEmpty else { return }
        placed.withUnsafeBufferPointer {
            super.fillBackgroundRectArray($0.baseAddress!, count: $0.count, forCharacterRange: charRange, color: color)
        }
    }

    /// Where the text is being drawn (drawBackground's origin): AppKit's rects are in the view, the layout's in the
    /// container.
    private var drawnAt = NSPoint.zero

    override func drawBackground(forGlyphRange glyphsToShow: NSRange, at origin: NSPoint) {
        drawnAt = origin
        super.drawBackground(forGlyphRange: glyphsToShow, at: origin)
        guard let storage = textStorage, let container = textContainers.first else { return }
        let characters = characterRange(forGlyphRange: glyphsToShow, actualGlyphRange: nil)
        storage.enumerateAttribute(.zeroCodeBlock, in: characters) { value, range, _ in
            guard value != nil else { return }
            let panel = Self.panel(for: range, storage: storage, manager: self, container: container, origin: origin)
            Theme.codeColor.setFill()
            NSBezierPath(roundedRect: panel, xRadius: 8, yRadius: 8).fill()
        }
        for (key, fill) in [(NSAttributedString.Key.zeroCode, Theme.inlineCode), (.zeroToken, Theme.tokenFill)] {
            storage.enumerateAttribute(key, in: characters) { value, range, _ in
                guard value != nil, let font = storage.attribute(.font, at: range.location, effectiveRange: nil) as? NSFont else { return }
                let glyphs = glyphRange(forCharacterRange: range, actualCharacterRange: nil)
                var glyph = glyphs.location
                // A pill per line the code runs over, hugging its glyphs: from above their tops to below their descenders.
                while glyph < NSMaxRange(glyphs) {
                    var line = NSRange()
                    let fragment = lineFragmentRect(forGlyphAt: glyph, effectiveRange: &line)
                    let segment = NSIntersectionRange(glyphs, line)
                    guard segment.length > 0 else { break }
                    let bounds = boundingRect(forGlyphRange: segment, in: container)
                    let baseline = fragment.minY + location(forGlyphAt: segment.location).y
                    let top = baseline - font.ascender - 2, bottom = baseline - font.descender + 2
                    // The run's last letter's kerning is in the bounds: of 6, 4 inside the pill and 2 clear of what follows;
                    // of 4 (before punctuation), all inside, so the pill ends at the comma.
                    let ends = NSMaxRange(segment) == NSMaxRange(glyphs)
                    let last = ends ? storage.attribute(.kern, at: NSMaxRange(range) - 1, effectiveRange: nil) as? NSNumber : nil
                    let kern = CGFloat(last?.doubleValue ?? 6)
                    let pill = NSRect(
                        x: origin.x + bounds.minX - 4, y: origin.y + top, width: bounds.width + 8 - kern, height: bottom - top)
                    fill.setFill()
                    NSBezierPath(roundedRect: pill, xRadius: 5, yRadius: 5).fill()
                    glyph = NSMaxRange(segment)
                }
            }
        }
        // A table's rules, at the foot of each row's cells, in the 1 pt their blocks keep for a border.
        let whole = NSRange(location: 0, length: storage.length)
        storage.enumerateAttribute(.zeroTableRule, in: characters) { value, range, _ in
            guard value != nil else { return }
            var rowRange = NSRange()
            _ = storage.attribute(.zeroTableRule, at: range.location, longestEffectiveRange: &rowRange, in: whole)
            var row = NSRect.null
            storage.enumerateAttribute(.paragraphStyle, in: rowRange) { style, cell, _ in
                guard let block = (style as? NSParagraphStyle)?.textBlocks.first else { return }
                // A cell not laid out yet has no rect; unioned, it would reach the container's origin.
                let bounds = boundsRect(for: block, glyphRange: glyphRange(forCharacterRange: cell, actualCharacterRange: nil))
                if !bounds.isEmpty { row = row.union(bounds) }
            }
            guard !row.isNull else { return }
            Theme.strokeColor.setFill()
            NSRect(x: origin.x + row.minX, y: origin.y + row.maxY - 1, width: row.width, height: 1).fill()
        }
        storage.enumerateAttribute(.zeroQuote, in: characters) { value, range, _ in
            guard value != nil else { return }
            let rect = boundingRect(forGlyphRange: glyphRange(forCharacterRange: range, actualCharacterRange: nil), in: container)
            let style = storage.attribute(.paragraphStyle, at: range.location, effectiveRange: nil) as? NSParagraphStyle
            Theme.quoteBar.setFill()
            NSBezierPath(
                roundedRect: NSRect(
                    x: origin.x + container.lineFragmentPadding + (style?.headIndent ?? 14) - 14, y: origin.y + rect.minY, width: 3,
                    height: rect.height), xRadius: 1.5, yRadius: 1.5
            ).fill()
        }
        storage.enumerateAttribute(.zeroRule, in: characters) { value, range, _ in
            guard value != nil else { return }
            let rect = boundingRect(forGlyphRange: glyphRange(forCharacterRange: range, actualCharacterRange: nil), in: container)
            Theme.strokeColor.setFill()
            NSRect(
                x: origin.x + container.lineFragmentPadding, y: origin.y + rect.midY,
                width: container.size.width - 2 * container.lineFragmentPadding, height: 1
            ).fill()
        }
    }
}

/// The text view: selectable, not editable, as tall as its text at the width it's given.
final class RichTextView: NSTextView {
    /// Its layout manager's delegate, kept here (a layout manager doesn't keep its delegate).
    private var breaks: TokenBreaks?
    /// Seen as far up as the page's glide shows it: a text view's drawing (its content layer) covers only its visible
    /// rect, and the glide (ConversationView.slide) shows the clip view from above its bounds, so the lines just above
    /// came out blank until it caught up. preparedContentRect doesn't move that layer (TextKit 1); this does. Nothing
    /// extra while no glide runs.
    override var visibleRect: NSRect {
        let shown = super.visibleRect
        guard let clip = enclosingScrollView?.contentView else { return shown }
        let reach = ConversationView.glideReach(clip)
        guard reach > 0 else { return shown }
        var above = clip.bounds
        above.origin.y = clip.isFlipped ? above.minY - reach : above.maxY
        above.size.height = reach
        let strip = convert(above, from: clip).intersection(bounds)
        return strip.isEmpty ? shown : shown.isEmpty ? strip : shown.union(strip)
    }
    convenience init() {
        let storage = NSTextStorage()
        let layout = RichLayoutManager()
        storage.addLayoutManager(layout)
        let container = NSTextContainer(size: NSSize(width: 600, height: CGFloat.greatestFiniteMagnitude))
        // The room either side for what's drawn past the text (below) is the lines' own padding, inside the text's
        // area: AppKit draws backgrounds only within it, and an inset outside cut off a pill that starts a line.
        container.lineFragmentPadding = Self.bleed
        container.widthTracksTextView = false
        layout.addTextContainer(container)
        self.init(frame: .zero, textContainer: container)
        // A token of yours ("/skill") on one line, whole, as the composer keeps it.
        breaks = TokenBreaks { [weak storage] index in
            guard let storage, index > 0, index < storage.length else { return false }
            return storage.attribute(.zeroToken, at: index - 1, effectiveRange: nil) != nil
                && storage.attribute(.zeroToken, at: index, effectiveRange: nil) != nil
        }
        layout.delegate = breaks
        isEditable = false
        isSelectable = true
        drawsBackground = false
        // Room either side for what's drawn past the text: an inline code's pill reaches 4 pt before its first letter,
        // and a pill that starts a line would otherwise lose its left edge to the view's. RichText takes the room back.
        textContainerInset = .zero
        isVerticallyResizable = false
        isHorizontallyResizable = false
        // Only the cursor: a link's colour is set with its words (`attributes[.foregroundColor]`), so it fades with them.
        linkTextAttributes = [.cursor: NSCursor.pointingHand]
    }

    /// How far the view reaches past its text on each side.
    static let bleed: CGFloat = 6

    /// A selection made: a Reply chip just above where it starts, its words quoted into the composer.
    var onReply: ((String) -> Void)?
    /// Its SwiftUI text's key, and the conversation row it is in: the Reply chip is drawn by that text (ReplySpot).
    var replyKey: UUID?
    var replyRow: String?

    /// The message a selection was started in (its anchor), and the others a drag (or Select All) took in with it:
    /// a conversation's messages are each a view of their own, and a selection is one view's, so Zero carries it
    /// across them. One selection at a time: started in one message, any other's goes.
    private static weak var selecting: RichTextView?
    private static var extended: [Weak] = []
    private struct Weak { weak var view: RichTextView? }
    /// Every text view in a window: a conversation's are those under the same scroll view (RichTextView.peers).
    private static let all = NSHashTable<RichTextView>.weakObjects()
    /// Set while Zero sets this view's selection itself (carrying one across), so it isn't taken as the user's.
    private var carried = false

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window != nil { Self.all.add(self) } else { Self.all.remove(self); if Self.selecting === self { Self.selecting = nil } }
        // Its chip is its SwiftUI text's: it goes with the text.
        if window == nil { hideReply() }
        if window != nil { drawIfBlank() }
    }

    override func viewDidUnhide() {
        super.viewDidUnhide()
        drawIfBlank()
    }

    /// Near the page (two screens of it), as SwiftUI places it (RichText's onGeometryChange): far, its drawing is let go,
    /// as a conversation lays out all its messages and each kept its whole drawing, a long one megabytes of it. SwiftUI's
    /// geometry, not the clip view's scrolls: a message moves with its rows (a page kept behind getting new messages, steps
    /// folding, a resize, a task switch, a remembered place put back) without a scroll or a frame of its own changing, and
    /// one let go then stayed blank on the page.
    var near = true {
        didSet {
            if !near { letGo = true; layer?.contents = nil } else { drawIfBlank() }
        }
    }
    /// Let go, and not asked since to draw again whole: a draw far off the page draws nothing (draw), so the layer may
    /// hold an empty drawing until it's let go after.
    private var letGo = false

    /// Drawn again, whole, when it may show and was let go or holds no drawing: looked at again as it joins a window or
    /// shows, as well as when it comes near, as a request made off a window or hidden may not be acted on.
    private func drawIfBlank() {
        guard near, letGo || layer?.contents == nil, !bounds.isEmpty else { return }
        letGo = false
        needsDisplay = true
    }
    #if ZERO_DEV
        /// For DevE2E's evidence: why a view on the page holds no drawing.
        var devDrawn: String {
            "near \(near), letGo \(letGo), needsDisplay \(needsDisplay), in \(superview.map { "\(type(of: $0))".prefix(30) } ?? "nothing")"
        }
    #endif

    /// This conversation's messages, top to bottom.
    private func peers() -> [RichTextView] {
        let scroll = enclosingScrollView
        // On screen: a page kept behind the one shown has its messages in the window too, not to be taken in unseen.
        return Self.all.allObjects.filter {
            $0.window === window && $0.enclosingScrollView === scroll && $0.superview != nil
                && ($0 === self || (!$0.isHiddenOrHasHiddenAncestor && !$0.visibleRect.isEmpty))
        }
        .sorted { $0.convert($0.bounds, to: nil).maxY > $1.convert($1.bounds, to: nil).maxY }
    }

    /// A click anywhere in the app but a message's words (the composer, the sidebar, the page around them): what's
    /// selected goes, as in one page of text, rather than staying highlighted.
    private static var clickWatch: Any?
    private static func watchClicks() {
        guard clickWatch == nil else { return }
        clickWatch = NSEvent.addLocalMonitorForEvents(matching: .leftMouseDown) { event in
            var view = event.window?.contentView?.hitTest(event.locationInWindow)
            while let found = view, !(found is RichTextView) { view = found.superview }
            // The Reply chip is SwiftUI's, over its text: no view of its own to find, so known by where it is. Its click is
            // taken here, before the text under it (hit first, by AppKit) moves the selection and the chip goes (6cc42871).
            let onChip = MainActor.assumeIsolated { ReplySpot.shared.holds(event) }
            if onChip {
                MainActor.assumeIsolated { ReplySpot.shared.reply?() }
                return nil
            }
            if view == nil {
                MainActor.assumeIsolated {
                    selecting?.deselect()
                    clearExtended(except: nil)
                    selecting = nil
                }
            }
            return event
        }
    }

    override func setSelectedRanges(_ ranges: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool) {
        let had = selectedRanges.contains { $0.rangeValue.length > 0 }
        super.setSelectedRanges(ranges, affinity: affinity, stillSelecting: stillSelecting)
        // All of it drawn again, when there's a selection to draw or one that went: AppKit redraws only the pieces it
        // would have filled, and the bands go a little past them. Not for the empty one a new text sets (every frame
        // of a reply fading in), which made each frame lay the whole text out again.
        if had || ranges.contains(where: { $0.rangeValue.length > 0 }) { needsDisplay = true }
        guard !carried else { return }
        if ranges.contains(where: { $0.rangeValue.length > 0 }) { Self.watchClicks() }
        // Being made, the chip goes (it would answer what was selected before), and the selection is carried into
        // the messages the pointer has gone to; made, the chip is placed above where it starts.
        if stillSelecting { Self.hideReplies(); extend() } else { Self.placeReplies() }
    }

    /// A link clicked in a message: where Zero's links go (LinearLinks.open), not straight to the default browser.
    override func clicked(onLink link: Any, at charIndex: Int) {
        guard let url = link as? URL ?? (link as? String).flatMap(URL.init(string:)), !url.isFileURL else {
            return super.clicked(onLink: link, at: charIndex)
        }
        // "3 PRs": Zero's menu of them, at the pointer, each opening its page.
        if url.scheme == "zero", url.host == "pulls" {
            let titles = LinkInputs.shared.titles
            return ZeroContextMenu.open("pulls") {
                [
                    References.listed(url).map { pull in
                        let key = pull.url.path.dropFirst().replacingOccurrences(of: "/pull/", with: "/").lowercased()
                        let title = titles[key].map { $0.isEmpty ? pull.name : pull.name + "  " + $0 } ?? pull.name
                        return MenuItem(title, "arrow-up-right") { LinearLinks.open(pull.url) }
                    }
                ]
            }
        }
        LinearLinks.open(url)
    }

    override func mouseDown(with event: NSEvent) {
        // Option-click on a link opens it in the other place (LinearLinks.open); a text view would start a selection.
        if event.modifierFlags.contains(.option), let index = characterIndex(under: event),
            let link = textStorage?.attribute(.link, at: index, effectiveRange: nil),
            let url = link as? URL ?? (link as? String).flatMap(URL.init(string:)), !url.isFileURL
        {
            LinearLinks.open(url, other: true)
            return
        }
        // A click in another message: the selection that was elsewhere goes.
        if Self.selecting !== self { Self.selecting?.deselect() }
        Self.clearExtended(except: self)
        Self.selecting = self
        clickedRest(event)
    }

    /// Select All: the whole conversation.
    override func selectAll(_ sender: Any?) {
        Self.selecting?.deselect()
        Self.clearExtended(except: nil)
        Self.selecting = self
        super.selectAll(sender)
        for view in peers() where view !== self {
            view.carry(NSRange(location: 0, length: view.textStorage?.length ?? 0))
            Self.extended.append(Weak(view: view))
        }
        Self.placeReplies()
    }

    /// Copied, every message's selected words, in order.
    @objc override func copy(_ sender: Any?) {
        let words = Self.selectedWords()
        guard Self.selecting === self, !Self.extended.isEmpty, !words.isEmpty else { return super.copy(sender) }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(words, forType: .string)
    }

    private func carry(_ range: NSRange) {
        carried = true
        setSelectedRange(range)
        carried = false
    }

    private func deselect() {
        carry(NSRange(location: selectedRange().location, length: 0))
        hideReply()
    }

    private static func clearExtended(except keep: RichTextView?) {
        for view in extended.compactMap(\.view) where view !== keep { view.deselect() }
        extended = []
    }

    /// Dragged past this message: the messages between taken in whole, the one under the pointer to the pointer.
    private func extend() {
        guard Self.selecting === self, let window else { return }
        // Where the drag is: the event's own place when it's this window's mouse event (a drag posted, as the gallery's,
        // never moves the hardware pointer); the pointer only when there's no such event.
        let mouse: Set<NSEvent.EventType> = [.leftMouseDown, .leftMouseDragged, .leftMouseUp]
        var point = window.mouseLocationOutsideOfEventStream
        if let event = NSApp.currentEvent, event.window === window, mouse.contains(event.type) { point = event.locationInWindow }
        let views = peers()
        guard let mine = views.firstIndex(where: { $0 === self }) else { return }
        // The message under the pointer, or the last above it (between two, the one it has passed).
        let target =
            views.firstIndex {
                let f = $0.convert($0.bounds, to: nil); return point.y >= f.minY && point.y <= f.maxY
            }
            ?? views.lastIndex { $0.convert($0.bounds, to: nil).minY >= point.y } ?? mine
        var taken: [Weak] = []
        for (index, view) in views.enumerated() where view !== self {
            let length = view.textStorage?.length ?? 0
            var range: NSRange?
            if target > mine, index > mine, index <= target {
                range =
                    index < target
                    ? NSRange(location: 0, length: length)
                    : NSRange(location: 0, length: view.characterIndexForInsertion(at: view.convert(point, from: nil)))
            } else if target < mine, index < mine, index >= target {
                let from = index > target ? 0 : view.characterIndexForInsertion(at: view.convert(point, from: nil))
                range = NSRange(location: from, length: length - from)
            }
            if let range, range.length > 0 {
                view.carry(range)
                taken.append(Weak(view: view))
            } else if view.selectedRange().length > 0 {
                view.carry(NSRange(location: 0, length: 0))
            }
        }
        Self.extended = taken
    }

    /// The selected words of the selection's messages, top to bottom.
    private static func selectedWords() -> String {
        guard let anchor = selecting else { return "" }
        let views = ([anchor] + extended.compactMap(\.view)).sorted {
            $0.convert($0.bounds, to: nil).maxY > $1.convert($1.bounds, to: nil).maxY
        }
        return views.compactMap { view -> String? in
            guard let storage = view.textStorage, view.selectedRange().length > 0 else { return nil }
            return storage.attributedSubstring(from: view.selectedRange()).string.replacingOccurrences(of: "\u{2028}", with: "\n")
        }.joined(separator: "\n\n").trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private static func hideReplies() {
        selecting?.hideReply()
        for view in extended.compactMap(\.view) { view.hideReply() }
    }

    /// The chip above where the selection starts, in its topmost message, for all of it.
    private static func placeReplies() {
        hideReplies()
        guard let anchor = selecting else { return }
        let views = ([anchor] + extended.compactMap(\.view)).filter { $0.selectedRange().length > 0 }
        guard let top = views.max(by: { $0.convert($0.bounds, to: nil).maxY < $1.convert($1.bounds, to: nil).maxY }) else { return }
        top.placeReply(words: selectedWords())
    }

    private func hideReply() { ReplySpot.shared.hide(from: self) }

    /// The Reply chip, drawn by this text's SwiftUI view over its first selected line's right end (ReplySpot): it
    /// scrolls with the row, over the rows after it, and covers none of the selected words.
    private func placeReply(words: String) {
        hideReply()
        guard let onReply, let key = replyKey, let layout = layoutManager, let container = textContainer else { return }
        let range = selectedRange()
        guard !words.isEmpty, range.length > 0 else { return }
        // Where it starts: its first line's part.
        var firstLine = NSRange()
        let start = layout.glyphIndexForCharacter(at: range.location)
        layout.lineFragmentRect(forGlyphAt: start, effectiveRange: &firstLine)
        let onFirst = NSIntersectionRange(firstLine, layout.glyphRange(forCharacterRange: range, actualCharacterRange: nil))
        let rect = layout.boundingRect(forGlyphRange: onFirst, in: container).offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
        ReplySpot.shared.show(key: key, row: replyRow, line: rect, in: self) { [weak self] in
            onReply(words); self?.hideReply()
        }
    }

    /// Set: a click anywhere but on a link is this.
    var onClick: (() -> Void)?
    /// The text it shows (the rendering's own object), and its height at the width last asked.
    var shown: NSAttributedString?
    private var measured: (width: CGFloat, height: CGFloat, used: CGFloat)?
    /// While `size(at:)` lays it out: the container's new width makes AppKit set the view's frame again, at its old
    /// width, and that frame put the container back before the layout (round 14's log: measured at 664 with the details
    /// pane closed, laid out at 232, so a bubble kept the pane's narrow wrap for good).
    private var measuring = false

    /// `fading`: the text's last stretch may be recoloured as it fades in (MarkdownText.faded); a reveal's never is
    /// (RevealText), so only what changed is set again, not that whole stretch, which redrew most of the answer shown.
    func show(_ text: NSAttributedString, fading: Bool = true) {
        guard text !== shown else { return }
        let before = shown
        shown = text
        measured = nil
        if let storage = textStorage, let before, storage.length == before.length,
            let from = Self.changedFrom(before, text, reach: fading ? MarkdownText.fadeReach : 0)
        {
            // Only what changed, from the start of its paragraph: a reply fading in grows at its end and changes its
            // last few hundred letters' colour, and setting it whole laid all of it out again, 30 times a second.
            storage.beginEditing()
            storage.replaceCharacters(
                in: NSRange(location: from, length: storage.length - from),
                with: text.attributedSubstring(from: NSRange(location: from, length: text.length - from)))
            storage.endEditing()
            // A table lays out all its cells from all of them (its columns' widths, its rows' heights): one cell
            // changed moves the others, which AppKit doesn't redraw, and they showed blank or stale until hovered.
            // From the table's top down only: the whole answer, redrawn each tick of a read-out, cost more than it showed.
            if let table = Self.table(in: storage, from: from), let layout = layoutManager {
                let top =
                    layout.lineFragmentRect(forGlyphAt: layout.glyphIndexForCharacter(at: table), effectiveRange: nil).minY
                    + textContainerOrigin.y
                setNeedsDisplay(NSRect(x: 0, y: top, width: bounds.width, height: max(0, bounds.height - top)))
            }
        } else {
            textStorage?.setAttributedString(text)
        }
        hovered = nil
        hideReply()
    }

    /// Where the first table at or after `from` starts, or the table `from` is in: a cell changed moves the others.
    static func table(in text: NSAttributedString, from: Int) -> Int? {
        var found: Int?
        text.enumerateAttribute(.paragraphStyle, in: NSRange(location: from, length: text.length - from)) { value, run, stop in
            if let style = value as? NSParagraphStyle, !style.textBlocks.isEmpty { found = run.location; stop.pointee = true }
        }
        // In a table from its first row: back to where its blocks begin.
        if let start = found,
            let table = (text.attribute(.paragraphStyle, at: start, effectiveRange: nil) as? NSParagraphStyle)?
                .textBlocks.first.flatMap({ ($0 as? NSTextTableBlock)?.table })
        {
            var at = start
            while at > 0, let style = text.attribute(.paragraphStyle, at: at - 1, effectiveRange: nil) as? NSParagraphStyle,
                (style.textBlocks.first as? NSTextTableBlock)?.table === table
            {
                at = (text.string as NSString).paragraphRange(for: NSRange(location: at - 1, length: 0)).location
            }
            found = at
        }
        return found
    }

    /// Where `after` stops being `before` with more on its end: the start of the paragraph of the first letter that
    /// differs, or of the last stretch a fade can recolour (`reach` from the end, MarkdownText.faded), whichever is
    /// earlier. Nil when it's barely shorter to change part than all.
    static func changedFrom(_ before: NSAttributedString, _ after: NSAttributedString, reach: Int = MarkdownText.fadeReach) -> Int? {
        let (old, new) = (before.string as NSString, after.string as NSString)
        let shared = min(old.length, new.length)
        guard shared > 1000 else { return nil }
        var same = 0
        // Words come in whole, so the texts agree far into them: compared in chunks, a letter at a time only at the end.
        while same + 256 <= shared,
            old.substring(with: NSRange(location: same, length: 256)) == new.substring(with: NSRange(location: same, length: 256))
        { same += 256 }
        while same < shared, old.character(at: same) == new.character(at: same) { same += 1 }
        let from = min(same, max(0, new.length - reach))
        let paragraph = min(new.paragraphRange(for: NSRange(location: min(from, max(0, new.length - 1)), length: 0)).location, old.length)
        guard paragraph > 200 else { return nil }
        // The stretch before it styled as it was too (a block still being written, a list or code, can be styled anew
        // as it grows): otherwise all of it.
        let check = NSRange(location: max(0, paragraph - 2000), length: paragraph - max(0, paragraph - 2000))
        return before.attributedSubstring(from: check).isEqual(to: after.attributedSubstring(from: check)) ? paragraph : nil
    }

    // Copying: a code block's lines are joined by line separators (one paragraph, one panel); copied, they're newlines.

    override func writeSelection(to pboard: NSPasteboard, types: [NSPasteboard.PasteboardType]) -> Bool {
        guard let storage = textStorage else { return false }
        let picked = NSMutableAttributedString()
        for range in selectedRanges.map(\.rangeValue) where range.length > 0 { picked.append(storage.attributedSubstring(from: range)) }
        guard picked.length > 0 else { return false }
        picked.mutableString.replaceOccurrences(of: "\u{2028}", with: "\n", options: [], range: NSRange(location: 0, length: picked.length))
        pboard.clearContents()
        if let rtf = try? picked.data(
            from: NSRange(location: 0, length: picked.length), documentAttributes: [.documentType: NSAttributedString.DocumentType.rtf])
        {
            pboard.setData(rtf, forType: .rtf)
        }
        return pboard.setString(picked.string, forType: .string)
    }

    /// The code block under the pointer, and the button on its corner that copies it whole.
    private var hovered: NSRange? { didSet { if hovered != oldValue { placeCopy() } } }
    /// The conversation's CopyButton (its hover fill, tip and tick), on the code's fill so code under it doesn't show.
    private lazy var copyButton: NSHostingView<AnyView> = {
        let button = NSHostingView(rootView: AnyView(EmptyView()))
        button.frame.size = NSSize(width: 26, height: 26)
        button.isHidden = true
        addSubview(button)
        return button
    }()

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.filter { $0.owner === self && $0.userInfo?["code"] != nil }.forEach(removeTrackingArea)
        addTrackingArea(
            NSTrackingArea(
                rect: bounds, options: [.mouseMoved, .mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect], owner: self,
                userInfo: ["code": true]))
    }

    override func mouseMoved(with event: NSEvent) {
        super.mouseMoved(with: event)
        let point = convert(event.locationInWindow, from: nil)
        hovered = codePanels().first { $0.panel.contains(point) }?.range
    }

    override func mouseExited(with event: NSEvent) {
        super.mouseExited(with: event)
        hovered = nil
    }

    /// Each code block's range and its panel in the view, as RichLayoutManager draws it.
    private func codePanels() -> [(range: NSRange, panel: NSRect)] {
        // Worked out once per text and width: the pointer moving over a message asked for them on every move.
        if let kept = panelsKept, kept.text === shown, kept.width == bounds.width { return kept.panels }
        let panels = findPanels()
        panelsKept = (shown, bounds.width, panels)
        return panels
    }
    private var panelsKept: (text: NSAttributedString?, width: CGFloat, panels: [(range: NSRange, panel: NSRect)])?

    private func findPanels() -> [(range: NSRange, panel: NSRect)] {
        guard let storage = textStorage, let manager = layoutManager, let container = textContainer, storage.length > 0 else { return [] }
        var panels: [(NSRange, NSRect)] = []
        storage.enumerateAttribute(.zeroCodeBlock, in: NSRange(location: 0, length: storage.length)) { value, range, _ in
            guard value != nil else { return }
            panels.append(
                (
                    range,
                    RichLayoutManager.panel(
                        for: range, storage: storage, manager: manager, container: container, origin: textContainerOrigin)
                ))
        }
        return panels
    }

    private func placeCopy() {
        guard let hovered, let panel = codePanels().first(where: { $0.range == hovered })?.panel else { copyButton.isHidden = true; return }
        let code = textStorage?.attributedSubstring(from: hovered).string.replacingOccurrences(of: "\u{2028}", with: "\n") ?? ""
        copyButton.rootView = AnyView(
            CopyButton(text: code.hasSuffix("\n") ? String(code.dropLast()) : code, size: 26)
                .background(Theme.code, in: RoundedRectangle(cornerRadius: 6)))
        // Its top-right corner, inside it (the view is flipped: y grows down).
        copyButton.frame.origin = NSPoint(x: panel.maxX - copyButton.frame.width - 6, y: panel.minY + 6)
        copyButton.isHidden = false
    }

    /// Its height at `width`, laid out once per text and width: SwiftUI asks several times a layout.
    func height(at width: CGFloat) -> CGFloat { size(at: width).height }

    /// Its size laid out at `width`: that tall, and as wide as its widest line (a short message's bubble hugs it).
    func size(at width: CGFloat) -> CGSize {
        guard let container = textContainer, let layout = layoutManager else { return .zero }
        // Only while the container is still at that width: something else can move it (a frame change, a measure at
        // another width), and the cache then said "laid out" while the words were wrapped for the width before, drawn so
        // in the new frame (the details pane opening: a line 24 pt past its column, or 37 pt short of it).
        if let measured, measured.width == width, container.size.width == width {
            return CGSize(width: measured.used, height: measured.height)
        }
        measuring = true
        defer { measuring = false }
        if container.size.width != width {
            container.size = NSSize(width: width, height: .greatestFiniteMagnitude)
            // Laid out again at it, all of it. Round 9's log (measured at 737, laid out at 617, the frame's width) was
            // the frame put back while measuring (`measuring`, round 14's log), not a stale layout: likely not needed
            // now, kept until a gallery shows so.
            let all = NSRange(location: 0, length: textStorage?.length ?? 0)
            layout.invalidateLayout(forCharacterRange: all, actualCharacterRange: nil)
        }
        layout.ensureLayout(for: container)
        let used = layout.usedRect(for: container)
        // As wide as its widest line of text: the used rect as a whole can come to the container's whole width once
        // the view has been laid out (its extra line, for an insertion point), which made a short message's bubble
        // stretch across the page.
        // A right-aligned line (right-to-left text) ends at the container's edge whatever its length: its own width,
        // not where it ends, or a right-to-left message's bubble filled the column.
        var widest: CGFloat = 0
        layout.enumerateLineFragments(forGlyphRange: layout.glyphRange(for: container)) { _, line, _, glyphs, _ in
            let at = layout.characterIndexForGlyph(at: glyphs.location)
            let paragraph = self.textStorage.flatMap { at < $0.length ? $0.attribute(.paragraphStyle, at: at, effectiveRange: nil) : nil }
            widest = max(widest, (paragraph as? NSParagraphStyle)?.alignment == .right ? line.width : line.maxX)
        }
        // A code block last: its panel reaches 8 pt under the text (RichLayoutManager), so the view does too.
        let below: CGFloat =
            (textStorage.map { $0.length > 0 && $0.attribute(.zeroCodeBlock, at: $0.length - 1, effectiveRange: nil) != nil } ?? false)
            ? 8 : 0
        // To its foot, not its height: a code block first starts its text 8 pt down (TokenBreaks), and the used rect
        // starts there too.
        measured = (width, ceil(used.maxY) + below, min(width, ceil(widest)))
        return CGSize(width: min(width, ceil(widest)), height: ceil(used.maxY) + below)
    }

    /// At its inset, always: AppKit moves the container up to centre a used rect that doesn't start at its top (a code
    /// block first, TokenBreaks), by up to that much, which cut the panel's top off again.
    override var textContainerOrigin: NSPoint { NSPoint(x: super.textContainerOrigin.x, y: textContainerInset.height) }

    override func draw(_ dirtyRect: NSRect) {
        // Far off the page (a page built, its first drawing of every message), nothing drawn and the layer let go after:
        // drawn whole when it comes near.
        guard near else {
            letGo = true
            DispatchQueue.main.async { [weak self] in if self?.near == false { self?.layer?.contents = nil } }
            return
        }
        NSGraphicsContext.current?.cgContext.setShouldSmoothFonts(false)
        // Measured at another width since it was laid out at its own (SwiftUI asks a text its size at several, a
        // table's narrowest among them) with no change of frame after: laid out at its width again before it's drawn,
        // or it drew as laid out for the measure, a table's cells missing or misplaced until something redrew it.
        if let container = textContainer, bounds.width > 0, container.size.width != bounds.width {
            remeasure(at: bounds.width, was: bounds.height)
            if !dirtyRect.contains(bounds) { needsDisplay = true }
        }
        super.draw(dirtyRect)
    }

    /// Laid out at the width it's given, whatever it was last measured at: SwiftUI measures a cell at its narrowest
    /// too (a table's), and that measure left as the layout drew the words a letter a line, over the rows below.
    override func setFrameSize(_ size: NSSize) {
        super.setFrameSize(size)
        if !measuring, let container = textContainer, size.width > 0, container.size.width != size.width {
            remeasure(at: size.width, was: size.height)
            // Laid out anew at this width: drawn anew, all of it (a table's cells move, and what AppKit kept of
            // them showed until hovered).
            needsDisplay = true
        }
    }

    /// Laid out again at `width` outside SwiftUI's measure (a frame or a draw at a width it wasn't measured at): a
    /// height other than the frame's is SwiftUI's to give it, so it's told to measure again (`sizeThatFits`). Kept at
    /// the old height, a line more drew over the time under it, and a line less left a blank line.
    /// The frame the text was last found another height in, so SwiftUI is told once for it.
    private var toldAt = CGSize.zero

    /// Its new height told SwiftUI after this pass, once per frame: told within a draw or a frame change, SwiftUI
    /// measured it at another width, it was laid out again, and the window's layout looped until AppKit threw
    /// ("more Update Constraints in Window passes than there are views", round 16's gallery, twice).
    private func remeasure(at width: CGFloat, was height: CGFloat) {
        let now = size(at: width).height
        guard abs(now - height) > 0.5, toldAt != CGSize(width: width, height: height) else { return }
        toldAt = CGSize(width: width, height: height)
        DispatchQueue.main.async { [weak self] in self?.invalidateIntrinsicContentSize() }
    }

    /// On whole pixels: text drawn at a fractional position is resampled, and blurs.
    override func setFrameOrigin(_ origin: NSPoint) {
        let scale = window?.backingScaleFactor ?? 2
        super.setFrameOrigin(NSPoint(x: (origin.x * scale).rounded() / scale, y: (origin.y * scale).rounded() / scale))
    }

    /// Scrolling goes to the conversation around it, not to a text view with nothing to scroll.
    override func scrollWheel(with event: NSEvent) { nextResponder?.scrollWheel(with: event) }

    /// A click on an image's pill opens the image; on a loop's pill, the loop.
    private func clickedRest(_ event: NSEvent) {
        if let hit = ImageToken.hit(event, in: self), let link = textStorage?.attribute(.link, at: hit.index, effectiveRange: nil) as? URL {
            if hit.cell.video { HostFiles.open(link.path); return }
            ImageViewer.shared.show(link.path, among: imagePaths)
            return
        }
        // An image an agent shows: opened in the viewer, with the message's other images to go through.
        if let index = characterIndex(under: event),
            let path = textStorage?.attribute(.zeroPicture, at: index, effectiveRange: nil) as? String
        {
            ImageViewer.shared.show(path, among: imagePaths)
            return
        }
        if let index = characterIndex(under: event), let url = textStorage?.attribute(.zeroOpens, at: index, effectiveRange: nil) as? URL {
            NSApp.sendAction(#selector(AppDelegate.openZeroURL(_:)), to: nil, from: url)
            return
        }
        if let onClick, characterIndex(under: event).flatMap({ textStorage?.attribute(.link, at: $0, effectiveRange: nil) }) == nil {
            onClick()
            return
        }
        super.mouseDown(with: event)
    }

    /// The scroll wheel's button opens what's under it too: a link, a loop's pill, an image's.
    override func otherMouseDown(with event: NSEvent) {
        guard event.buttonNumber == 2, let index = characterIndex(under: event) else { return super.otherMouseDown(with: event) }
        if let url = textStorage?.attribute(.zeroOpens, at: index, effectiveRange: nil) as? URL {
            NSApp.sendAction(#selector(AppDelegate.openZeroURL(_:)), to: nil, from: url); return
        }
        guard let link = textStorage?.attribute(.link, at: index, effectiveRange: nil) else { return super.otherMouseDown(with: event) }
        let url = link as? URL ?? (link as? String).flatMap(URL.init(string:))
        guard let url else { return }
        if url.isFileURL, textStorage?.attribute(.attachment, at: index, effectiveRange: nil) != nil {
            ImageViewer.shared.show(url.path, among: imagePaths)
        } else {
            LinearLinks.open(url)
        }
    }

    /// Every image the message's pills open, in order: what the viewer moves between.
    private var imagePaths: [String] {
        guard let storage = textStorage else { return [] }
        var paths: [String] = []
        storage.enumerateAttribute(.attachment, in: NSRange(location: 0, length: storage.length)) { value, range, _ in
            if let picture = storage.attribute(.zeroPicture, at: range.location, effectiveRange: nil) as? String {
                if !paths.contains(picture) { paths.append(picture) }
                return
            }
            guard (value as? NSTextAttachment)?.attachmentCell is ImageToken.Cell,
                let link = storage.attribute(.link, at: range.location, effectiveRange: nil) as? URL, link.isFileURL
            else { return }
            if !paths.contains(link.path) { paths.append(link.path) }
        }
        return paths
    }

    /// The character under the pointer, when it is on one's glyph.
    private func characterIndex(under event: NSEvent) -> Int? {
        guard let manager = layoutManager, let container = textContainer else { return nil }
        let point = convert(event.locationInWindow, from: nil)
        let inText = NSPoint(x: point.x - textContainerOrigin.x, y: point.y - textContainerOrigin.y)
        let glyph = manager.glyphIndex(for: inText, in: container)
        guard glyph < manager.numberOfGlyphs,
            manager.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container).contains(inText)
        else { return nil }
        return manager.characterIndexForGlyph(at: glyph)
    }
}

/// Markdown in a RichTextView, for SwiftUI: its text where the words around it are, the view's bleed past them on
/// each side.
struct RichText: View {
    let text: NSAttributedString
    var hugs = false
    /// A click that isn't on a link (a scratchpad's block, to edit it): the click is this, not a selection.
    var onClick: (() -> Void)? = nil
    /// Which text this is to ReplySpot, and the conversation row it's in.
    @State private var key = UUID()
    /// Whether it's near the page, kept for its text view (told without a SwiftUI update: no measure for it).
    @State private var near = Near()
    @Environment(\.replyRow) private var row
    var body: some View {
        // The chip over the text view's own frame: the line's place is in its coordinates (both flipped, y down).
        RichTextBox(text: text, hugs: hugs, onClick: onClick, key: key, row: row, near: near)
            .onGeometryChange(for: Bool.self) { proxy in
                // Near outside a scroll view (no page to be far from) and on one not laid out yet (built hidden).
                guard let page = proxy.bounds(of: .scrollView), page.height > 0 else { return true }
                return page.insetBy(dx: 0, dy: -2 * page.height).intersects(CGRect(origin: .zero, size: proxy.size))
            } action: {
                near.at = $0; near.view?.near = $0
            }
            .overlay(alignment: .topLeading) { ReplyOverlay(key: key) }
            .padding(.horizontal, -RichTextView.bleed)
    }
}

/// Where a message's text view is, as SwiftUI last placed it: near the page or not (RichTextView.near).
@MainActor private final class Near {
    var at = true
    weak var view: RichTextView?
}

private struct RichTextBox: NSViewRepresentable {
    let text: NSAttributedString
    var hugs = false
    var onClick: (() -> Void)?
    var key: UUID?
    var row: String?
    let near: Near

    /// Views that left the page, kept for the next page: one that showed this very text comes back with its layout
    /// already measured, so a task switched back to draws without laying its words out again. A text view is the
    /// dear part of a message row to make; the words are cached already (RichMarkdown).
    @MainActor enum Pool {
        private static var free: [RichTextView] = []
        private static let limit = 400

        static func take(_ text: NSAttributedString) -> RichTextView {
            if let index = free.lastIndex(where: { $0.shown === text }) { return free.remove(at: index) }
            return free.popLast() ?? RichTextView()
        }

        static func give(_ view: RichTextView) {
            view.removeFromSuperview()
            free.append(view)
            if free.count > limit { free.removeFirst(free.count - limit) }
        }
    }

    func makeNSView(context: Context) -> RichTextView { Pool.take(text) }

    static func dismantleNSView(_ view: RichTextView, coordinator: ()) { Pool.give(view) }

    func updateNSView(_ view: RichTextView, context: Context) {
        view.show(text)
        view.onClick = onClick
        view.onReply = context.environment.replyToSelection.map { box in { box.quote($0) } }
        view.replyKey = key
        view.replyRow = row
        // A view from the pool, let go on the page it came from, takes this place's.
        near.view = view
        view.near = near.at
    }

    func sizeThatFits(_ proposal: ProposedViewSize, nsView view: RichTextView, context: Context) -> CGSize? {
        // The width given includes the bleed either side; the text is laid out in what's between.
        let bleed = RichTextView.bleed * 2
        let width = proposal.width.map { min($0, 10_000) } ?? 560 + bleed
        view.show(text)
        let text = view.size(at: max(1, width))
        // As wide as its text, when it hugs (a message of yours); else the width it's given.
        return CGSize(width: hugs ? min(width, text.width) : width, height: text.height)
    }
}

/// The one Reply chip: which text shows it (its SwiftUI view's key), the row it's in (drawn over the rows after it),
/// and its first selected line's place in that text. Set after the selection's change, never inside SwiftUI's update or
/// layout (no size changes there: rounds 15-16's layout loop); in order, so a hide then a show leave the show.
@MainActor @Observable final class ReplySpot {
    static let shared = ReplySpot()
    private(set) var key: UUID?
    private(set) var row: String?
    private(set) var line: CGRect = .zero
    @ObservationIgnored private(set) var reply: (() -> Void)?
    /// The chip's size as drawn: where a click on it lands (the click watch).
    @ObservationIgnored var size = CGSize(width: 76, height: 26)
    @ObservationIgnored private weak var view: RichTextView?

    func show(key: UUID, row: String?, line: CGRect, in view: RichTextView, reply: @escaping () -> Void) {
        DispatchQueue.main.async { [self] in
            self.view = view; self.reply = reply
            // Only what changed: every row reads `row`.
            if self.key != key { self.key = key }
            if self.row != row { self.row = row }
            if self.line != line { self.line = line }
        }
    }

    func hide(from view: RichTextView) {
        DispatchQueue.main.async { [self] in
            guard key != nil, self.view == nil || self.view === view else { return }
            self.view = nil; reply = nil; veiled = false
            key = nil; row = nil
        }
    }

    /// The chip's place in its text: over the line's right end, just above it.
    static func chip(over line: CGRect, size: CGSize) -> CGRect {
        CGRect(x: max(line.maxX, size.width) - size.width, y: line.minY - 4 - size.height, width: size.width, height: size.height)
    }

    /// The text showing the chip and the chip's rect in it, for the gallery's checks.
    var placed: (text: RichTextView, rect: CGRect)? {
        guard key != nil, let view else { return nil }
        return (view, Self.chip(over: line, size: size))
    }

    /// Not drawn for a moment, its place kept: the gallery reads what's under it.
    var veiled = false

    /// Whether a click lands on the chip.
    func holds(_ event: NSEvent) -> Bool {
        guard let placed, event.window === placed.text.window else { return false }
        return placed.rect.insetBy(dx: -2, dy: -2).contains(placed.text.convert(event.locationInWindow, from: nil))
    }
}

/// The chip, over its text when it's the one showing it: its bottom right 4 pt above the first selected line's right
/// end, so it covers no selected word.
private struct ReplyOverlay: View {
    let key: UUID
    var body: some View {
        let spot = ReplySpot.shared
        if spot.key == key {
            let line = spot.line
            Button {
                spot.reply?()
            } label: {
                ReplyChip()
            }
            .buttonStyle(.plain)
            .pointerStyle(.link)
            .tip("Reply to what's selected")
            .onGeometryChange(for: CGSize.self, of: { $0.size }) { spot.size = $0 }
            // Its right edge at the line's end (or at the chip's own width, for a line too short), its bottom 4 pt above
            // the line, as `ReplySpot.chip` says for a click. A frame and an offset: the overlay drew alignment guides
            // at its top leading corner (gallery 26).
            .fixedSize()
            .frame(minWidth: line.maxX, alignment: .trailing)
            .offset(y: line.minY - 4 - ReplyChip.height)
            .opacity(spot.veiled ? 0 : 1)
        }
    }
}

extension EnvironmentValues {
    /// The conversation row a text is in: the row showing the Reply chip is drawn over the rows after it.
    @Entry var replyRow: String? = nil
}

private struct ReplyChip: View {
    static let height: CGFloat = 26
    var body: some View {
        HStack(spacing: 5) {
            NucleoIcon("arrow-turn-up-2", size: 12).scaleEffect(x: -1, y: 1)
            Text("Reply").font(.system(size: 12, weight: .medium))
        }
        .padding(.horizontal, 10).frame(height: Self.height)
        .background(Theme.card, in: Capsule(style: .circular))
        .overlay(Capsule(style: .circular).strokeBorder(Theme.stroke))
        .compositingGroup()
        .floatingShadow()
        .contentShape(Capsule())
    }
}

extension EnvironmentValues {
    /// In a conversation: what's selected in its words, quoted into its composer.
    @Entry var replyToSelection: DraftBox? = nil
}

/// An image an agent shows, drawn at `alpha`: as an answer reads out, it fades in with the words around it
/// (MarkdownText.faded) rather than showing whole before the words that bring it.
final class PictureCell: NSTextAttachmentCell {
    var alpha: CGFloat = 1

    override func draw(withFrame cellFrame: NSRect, in controlView: NSView?) {
        image?.draw(in: cellFrame, from: .zero, operation: .sourceOver, fraction: alpha, respectFlipped: true, hints: nil)
    }
}

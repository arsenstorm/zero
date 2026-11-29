import AppKit
import Observation
import SwiftUI
import ZeroCore

/// Chat-bubble width: the content is offered up to `max` points and the view takes exactly what it uses, so a
/// short line gets a short bubble. (A `maxWidth` frame claims the whole cap whenever the column offers it.)
struct BubbleWidth: ViewModifier {
    let hug: Bool
    let max: CGFloat
    func body(content: Content) -> some View {
        if hug { HuggingWidth(max: max) { content } } else { content.frame(maxWidth: .infinity, alignment: .leading) }
    }
}

struct HuggingWidth: Layout {
    let max: CGFloat
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = min(proposal.width ?? max, max)
        let size = subviews.first?.sizeThatFits(ProposedViewSize(width: width, height: nil)) ?? .zero
        return CGSize(width: min(size.width, width), height: size.height)
    }
    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(
            at: bounds.origin, anchor: .topLeading, proposal: ProposedViewSize(width: bounds.width, height: bounds.height))
    }
}

/// The "/" and "@" suggestions: commands and skills with what they do, files by name with their folder.
struct MentionList: View {
    let state: InboxController.MentionState
    let pick: (Int) -> Void
    let hover: (Int) -> Void

    var body: some View {
        VStack(spacing: 1) {
            ForEach(Array(state.items.enumerated()), id: \.element.id) { index, item in
                Button {
                    pick(index)
                } label: {
                    HStack(spacing: 8) {
                        NucleoIcon(item.kind == .file ? "file" : item.kind == .loop ? "animation-repeat" : "command", size: 13)
                            .foregroundStyle(.secondary).frame(width: 14)
                        Text(title(item)).font(SelectorView.menuFont).lineLimit(1)
                        if let detail = detail(item) {
                            Text(detail).font(.system(size: 12)).foregroundStyle(.secondary).lineLimit(1)
                                .truncationMode(item.kind == .file ? .head : .tail)
                        }
                        Spacer(minLength: 0)
                    }
                    .padding(.horizontal, 10).frame(height: 32)
                    .background(index == state.selected ? Theme.menuHover : .clear, in: RoundedRectangle(cornerRadius: 8))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .onHover { if $0 { hover(index) } }
            }
        }
        .padding(6)
        .modifier(MenuCard(radius: 12, linear: true))
    }

    private func title(_ item: Mention) -> String {
        item.kind == .file ? "@" + (item.insert.dropFirst() as Substring).split(separator: "/").last.map(String.init)! : item.insert
    }

    private func detail(_ item: Mention) -> String? {
        guard item.kind == .file else { return item.detail }
        let dir = (String(item.insert.dropFirst()) as NSString).deletingLastPathComponent
        return dir.isEmpty ? nil : dir
    }
}

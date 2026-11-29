import SwiftUI

// Zero's own dialog, in place of a sheet: drawn over the workspace window in a short fade (no slide, no native chrome), a
// card on a dimmed backdrop, closed with Escape, a click outside or its own buttons. Its controls are Zero's too:
// fields on the row grey, a choice track, checkboxes and capsule buttons.

/// The dialog shown, if any, and what closing it does to whoever opened it.
@MainActor @Observable final class Dialogs {
    static let shared = Dialogs()
    private(set) var content: AnyView?
    @ObservationIgnored private var closed: (() -> Void)?
    @ObservationIgnored private var owner: String?
    /// Where its card is, in the window (top-left origin): while it's open, only what's on the card shows tips.
    @ObservationIgnored var card: CGRect = .zero

    /// Whether a tip at `point` (in the window, top-left origin) may show: always without a dialog, else on its card.
    func allowsTip(at point: CGPoint) -> Bool { content == nil || card.contains(point) }

    func show(_ view: AnyView, owner: String, closed: @escaping () -> Void) {
        Floating.shared.closeAll() // no menu, tip or card left over it
        content = view
        self.owner = owner
        self.closed = closed
    }

    /// Closed from inside (Cancel, Escape, a click outside): its opener hears of it.
    func close() {
        let closed = closed
        content = nil; owner = nil; self.closed = nil
        closed?()
    }

    /// Its opener let it go: nothing to tell.
    func dismiss(owner: String) {
        guard self.owner == owner else { return }
        content = nil; self.owner = nil; closed = nil
    }
}

/// Where dialogs are drawn: over the whole window, the workspace view's root. Shown and gone at once, as Zero's
/// popovers and cards are.
struct DialogHost: View {
    /// The card's height, for where its top goes.
    @State private var height: CGFloat = 0

    var body: some View {
        GeometryReader { window in
            ZStack(alignment: .top) {
                if let content = Dialogs.shared.content {
                    Color.black.opacity(0.18).contentShape(Rectangle()).onTapGesture { Dialogs.shared.close() }
                    // Escape closes it, whatever its buttons are called.
                    Button("") { Dialogs.shared.close() }.keyboardShortcut(.cancelAction).hidden()
                    content
                        .padding(22)
                        // Raised as Zero's menus are: the page's own card fill, under the scrim, read as a hole in dark.
                        .background(Theme.menu, in: RoundedRectangle(cornerRadius: 18))
                        .overlay(RoundedRectangle(cornerRadius: 18).strokeBorder(Theme.menuStroke))
                        .compositingGroup()
                        .shadow(color: .black.opacity(0.16), radius: 28, y: 10)
                        .onGeometryChange(for: CGRect.self) {
                            $0.frame(in: .global)
                        } action: {
                            Dialogs.shared.card = $0
                            height = $0.height
                        }
                        .environment(\.closeDialog, CloseDialog { Dialogs.shared.close() })
                        .padding(.top, Self.top(window: window.size.height, card: height))
                }
            }
            .frame(width: window.size.width, height: window.size.height)
        }
        // A closed dialog's height goes with it: a short one opened after a tall one would open at its top, then drop.
        .onChange(of: Dialogs.shared.content == nil) { _, closed in
            if closed { height = 0 }
        }
        // The reader fills the window: with no dialog, clicks go through to it.
        .allowsHitTesting(Dialogs.shared.content != nil)
        .ignoresSafeArea()
    }

    /// Anchored at its top, a fifth down the window, so a dialog opens at one place and grows down only (a note that
    /// wraps moved it up). One too tall for that is centred, so it still fits.
    static func top(window: CGFloat, card: CGFloat) -> CGFloat {
        max(24, min(window * 0.2, (window - card) / 2))
    }
}

/// How a form in a dialog closes it (the sheet's `dismiss`, for Zero's dialog).
struct CloseDialog { let close: () -> Void; func callAsFunction() { close() } }
extension EnvironmentValues { @Entry var closeDialog = CloseDialog {} }

extension View {
    /// Shows `content` in Zero's dialog while `item` is set; closing it clears `item`.
    func zeroDialog<Item: Identifiable, Content: View>(item: Binding<Item?>, @ViewBuilder content: @escaping (Item) -> Content) -> some View
    {
        modifier(
            DialogOpener(shown: item.wrappedValue.map { "\($0.id)" }, content: { item.wrappedValue.map { AnyView(content($0)) } }) {
                item.wrappedValue = nil
            })
    }

    func zeroDialog<Content: View>(isPresented: Binding<Bool>, @ViewBuilder content: @escaping () -> Content) -> some View {
        modifier(
            DialogOpener(shown: isPresented.wrappedValue ? "shown" : nil, content: { isPresented.wrappedValue ? AnyView(content()) : nil })
            { isPresented.wrappedValue = false })
    }
}

private struct DialogOpener: ViewModifier {
    let shown: String?
    let content: () -> AnyView?
    let closed: () -> Void
    @State private var owner = UUID().uuidString

    func body(content view: Content) -> some View {
        view.onChange(of: shown, initial: true) { _, shown in
            if shown != nil, let content = content() {
                Dialogs.shared.show(content, owner: owner, closed: closed)
            } else {
                Dialogs.shared.dismiss(owner: owner)
            }
        }
        .onDisappear { Dialogs.shared.dismiss(owner: owner) }
    }
}

/// A dialog's title, and what the dialog is for 4 pt under it.
struct DialogTitle: View {
    let text: String
    var detail: String?
    /// A confirm that names its item (a pad, a loop, a note): at most 2 lines, cut at the end, the whole in its tip,
    /// so a long name never grows the dialog.
    var lines: Int? = nil
    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(lines == nil ? text : Self.breakable(text)).lineLimit(lines).truncationMode(.tail).cutTip(text)
                .font(.system(size: 15, weight: .semibold))
                .fixedSize(horizontal: false, vertical: true)
            if let detail {
                Text(detail).font(.system(size: 12.5)).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    /// A zero-width space after each `_`, `/`, `.` and `-`: an unbroken name breaks inside itself and fills both lines,
    /// rather than leaving the verb alone on the first ("Delete" over "“Refactor_the_Pay…").
    static func breakable(_ text: String) -> String {
        var shown = ""
        for character in text {
            shown.append(character)
            if "_/.-".contains(character) { shown.append("\u{200B}") }
        }
        return shown
    }
}

/// A labelled part of a dialog: a small grey heading, then its controls.
struct DialogPart<Content: View>: View {
    let title: String
    @ViewBuilder let content: () -> Content
    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(.system(size: 12, weight: .semibold)).foregroundStyle(.secondary)
            content()
        }
    }
}

/// Zero's one button. `primary` (black in light, white in dark) only for a view's or a dialog's one main action;
/// `secondary` on the row grey for the rest; `destructive` in red (Remove, Leave, Delete). `compact` is a row's own
/// action, in a settings card or a list: 12.5 medium, 26 pt. A dialog's primary takes Return; `returnKey: false` on a
/// page, where Return belongs to what's being typed.
struct DialogButton: View {
    enum Kind { case primary, secondary, destructive }
    enum Size { case regular, compact }
    let title: String
    var kind = Kind.secondary
    var size = Size.regular
    var enabled = true
    var returnKey = true
    let action: () -> Void

    var body: some View {
        let compact = size == .compact
        let ink: AnyShapeStyle =
            kind == .primary ? AnyShapeStyle(Theme.onKnob) : kind == .destructive ? AnyShapeStyle(Theme.errorText) : AnyShapeStyle(.primary)
        let button = Button(action: action) {
            Text(title).font(.system(size: compact ? 12.5 : 13, weight: .medium))
                .fixedSize(horizontal: compact, vertical: false)
                .foregroundStyle(ink)
                .padding(.horizontal, compact ? 12 : 14).frame(height: compact ? 26 : 30)
                .background(kind == .primary ? Theme.knob : Theme.row, in: Capsule())
                .opacity(enabled ? 1 : 0.4)
        }
        .buttonStyle(PressableStyle()).disabled(!enabled)
        if kind == .primary, !compact, returnKey { button.keyboardShortcut(.defaultAction) } else { button }
    }
}

/// A dialog's first field, focused as it opens with its words selected (an edit's are replaced by typing): typing goes
/// to the dialog, not to what's behind it.
private struct FirstField: ViewModifier {
    @FocusState private var focused: Bool
    func body(content: Content) -> some View {
        content.focused($focused).onAppear {
            focused = true
            DispatchQueue.main.async { NSApp.sendAction(#selector(NSText.selectAll(_:)), to: nil, from: nil) }
        }
    }
}

extension View { func firstField() -> some View { modifier(FirstField()) } }

/// Text fields on the row grey, as Zero's composer and forms have them.
struct DialogFieldStyle: TextFieldStyle {
    func _body(configuration: TextField<Self._Label>) -> some View {
        // Clipped 2 pt outside the text, inside its padding: a long name stops short of the field's edge, and the caret
        // and the first glyph's stem, drawn at the text's own edge, still show. The text stays 10 pt in. 7 pt above and
        // below: one 16 pt line is still 30 pt high, and more lines keep the same inset.
        configuration.textFieldStyle(.plain).font(.system(size: 13)).padding(.horizontal, 2).clipped()
            .padding(.horizontal, 8).padding(.vertical, 7).frame(minHeight: 30)
            .background(Theme.row, in: RoundedRectangle(cornerRadius: 8))
    }
}

extension TextFieldStyle where Self == DialogFieldStyle { static var dialog: DialogFieldStyle { DialogFieldStyle() } }

/// One of a few, on a track: the chosen one raised on the dialog's colour. `unavailable`: why an option can't be picked
/// (faded, said on hover), nil when it can.
struct DialogChoice<Value: Hashable>: View {
    let options: [(title: String, value: Value)]
    @Binding var selection: Value
    var unavailable: (Value) -> String? = { _ in nil }
    var body: some View {
        HStack(spacing: 2) {
            ForEach(options, id: \.value) { option in
                let on = option.value == selection
                Button {
                    selection = option.value
                } label: {
                    Text(option.title).font(.system(size: 12.5, weight: .medium)).foregroundStyle(on ? .primary : .secondary)
                        .padding(.horizontal, 12).frame(height: 26)
                        .background(on ? Theme.menu : .clear, in: RoundedRectangle(cornerRadius: 6))
                        .shadow(color: .black.opacity(on ? 0.08 : 0), radius: 1, y: 0.5)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(unavailable(option.value) != nil)
                .opacity(unavailable(option.value) == nil ? 1 : 0.4)
                .tip(unavailable(option.value) ?? "")
            }
        }
        .padding(2).background(Theme.row, in: RoundedRectangle(cornerRadius: 8)).fixedSize()
    }
}

/// A checkbox in Zero's colours: black when on (a soft grey in dark); faded when it can't be changed.
struct DialogCheckbox: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View { Box(configuration: configuration) }

    private struct Box: View {
        let configuration: Configuration
        @Environment(\.isEnabled) private var enabled
        var body: some View {
            Button {
                configuration.isOn.toggle()
            } label: {
                HStack(spacing: 8) {
                    RoundedRectangle(cornerRadius: 4)
                        // Off, the field's white (in dark, its grey) inside an edge that reads on a tray's grey: the
                        // stroke's hairline alone left it plain text in dark.
                        .fill(configuration.isOn ? Theme.checkOn : Theme.field)
                        .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(configuration.isOn ? .clear : Theme.checkEdge))
                        .overlay { if configuration.isOn { NucleoIcon("check", size: 10).foregroundStyle(Theme.checkMark) } }
                        .frame(width: 16, height: 16)
                    configuration.label.font(.system(size: 13))
                }
                .opacity(enabled ? 1 : 0.4)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
        }
    }
}

extension ToggleStyle where Self == DialogCheckbox { static var dialogCheckbox: DialogCheckbox { DialogCheckbox() } }

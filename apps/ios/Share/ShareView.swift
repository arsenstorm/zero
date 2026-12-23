import AVFoundation
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// Zero in the share sheet: the images (or a video) shared, sent to a task (or a new one in a project) with a line to go
/// with them, through the tunnel as the app does. A video goes as Record's do: frames through it, said what they are.
/// The Mac keeps each image where zerod reads it (its "upload"), and the message carries their paths.
final class ShareViewController: UIViewController {
    override func viewDidLoad() {
        super.viewDidLoad()
        let providers = (extensionContext?.inputItems as? [NSExtensionItem] ?? []).flatMap { $0.attachments ?? [] }
            .filter {
                $0.hasItemConformingToTypeIdentifier(UTType.image.identifier)
                    || $0.hasItemConformingToTypeIdentifier(UTType.movie.identifier)
            }
        // Handed to the app, for the page (the console is the phone's device: a standalone zerod takes no phone pairing,
        // so an old one here no longer reaches a Mac). The old way below only without the shared folder. (The
        // Simulator keeps its sample tasks, below.)
        #if !(DEBUG && targetEnvironment(simulator))
            if let root = Shares.root {
                return show(HandoffController(providers: providers, root: root))
            }
        #endif
        let view = ShareView(providers: providers) { [weak self] in self?.extensionContext?.completeRequest(returningItems: nil) }
        let host = UIHostingController(rootView: view.tint(Theme.knob))
        // Zero's ink for the caret and selection too, as the app's (its AccentColor), not the system blue.
        host.view.tintColor = UIColor(Theme.knob)
        show(host)
    }

    private func show(_ child: UIViewController) {
        addChild(child)
        child.view.frame = view.bounds
        child.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(child.view)
        child.didMove(toParent: self)
    }
}

struct ShareView: View {
    let providers: [NSItemProvider]
    let done: () -> Void
    @State private var link: ZerodLink?
    @State private var rows: [BoardRow] = []
    @State private var projects: [String] = []
    /// What it goes to: a task ("task:" and its session) or a new task in a place ("new:" and its folder).
    @State private var picked: String?
    @State private var text = ""
    @State private var problem: String?
    @State private var sending = false
    @State private var thumbnails: [UIImage] = []
    @State private var choosingPlace = false
    @FocusState private var writing: Bool
    /// The video shared, if one was: it goes as its frames.
    private var video: NSItemProvider? { providers.first { $0.hasItemConformingToTypeIdentifier(UTType.movie.identifier) } }

    /// The new task's place, when one is picked.
    private var place: String? { picked.flatMap { $0.hasPrefix("new:") ? String($0.dropFirst(4)) : nil } }

    var body: some View {
        VStack(spacing: 0) {
            top
            // The tasks as the app lists them, in the same order, ticked when picked; then a new task's folder.
            List {
                box.listRowInsets(EdgeInsets(top: 4, leading: 16, bottom: 12, trailing: 16)).plainRow()
                if let problem {
                    Text(problem).font(.system(size: 14)).foregroundStyle(Look.danger)
                        .listRowInsets(EdgeInsets(top: 0, leading: 20, bottom: 8, trailing: 20)).plainRow()
                }
                if !rows.isEmpty {
                    heading("Send to a task")
                    ForEach(rows) { row in
                        ShareRow(row: row, picked: picked == "task:" + row.session) {
                            picked = "task:" + row.session
                            writing = false
                        }
                        .listRowInsets(EdgeInsets(top: 10, leading: 16, bottom: 10, trailing: 16)).plainRow()
                    }
                }
                if !projects.isEmpty {
                    heading("Or start one in")
                    placePill.listRowInsets(EdgeInsets(top: 6, leading: 16, bottom: 16, trailing: 16)).plainRow()
                    if choosingPlace {
                        places.listRowInsets(EdgeInsets(top: 0, leading: 16, bottom: 16, trailing: 16)).plainRow()
                    }
                }
            }
            .listStyle(.plain)
            .environment(\.defaultMinListRowHeight, 0)
            .scrollContentBackground(.hidden)
            .scrollDismissesKeyboard(.interactively)
        }
        .background(Look.page)
        .task { await connect() }
        .task { await loadThumbnails() }
    }

    /// Close on the left, what's shared in the middle, send on the right (the ink's once it can go).
    private var top: some View {
        let ready = picked != nil
        return HStack {
            Button(action: done) {
                Image("xmark-outline").resizable().frame(width: 20, height: 20).foregroundStyle(Look.ink)
                    .frame(width: 44, height: 44).background(Look.hover, in: Circle()).contentShape(Circle())
            }
            .buttonStyle(.plain).accessibilityLabel("Close")
            Spacer(minLength: 12)
            Text(video != nil ? "1 video" : providers.count == 1 ? "1 image" : "\(providers.count) images")
                .font(.system(size: 16, weight: .semibold)).foregroundStyle(Look.ink)
            Spacer(minLength: 12)
            Button {
                Task { await send() }
            } label: {
                Group {
                    if sending {
                        Spinner(color: Theme.onKnob).frame(width: 18, height: 18)
                    } else {
                        Image("arrow-up-outline").resizable().frame(width: 20, height: 20)
                            .foregroundStyle(ready ? Theme.onKnob : Look.ink3)
                    }
                }
                .frame(width: 44, height: 44).background(ready ? Theme.knob : Look.chip, in: Circle()).contentShape(Circle())
            }
            .buttonStyle(.plain).disabled(!ready || sending).accessibilityLabel("Send")
        }
        .padding(.horizontal, 16).padding(.top, 16).padding(.bottom, 8)
    }

    /// The composer's box: what's shared above the words.
    private var box: some View {
        VStack(alignment: .leading, spacing: 10) {
            if !thumbnails.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(Array(thumbnails.enumerated()), id: \.offset) { _, image in
                            Image(uiImage: image).resizable().scaledToFill().frame(width: 56, height: 56)
                                .clipShape(RoundedRectangle(cornerRadius: 12))
                                .overlay { RoundedRectangle(cornerRadius: 12).strokeBorder(Look.border) }
                                .overlay {
                                    if video != nil {
                                        Image("media-play-glyph").resizable().frame(width: 10, height: 10).foregroundStyle(.white)
                                            .frame(width: 22, height: 22).background(.black.opacity(0.55), in: Circle())
                                    }
                                }
                        }
                    }
                }
                .scrollClipDisabled()
            }
            TextField("", text: $text, prompt: Text("What should it look at?").foregroundStyle(Look.ink3), axis: .vertical)
                .font(.system(size: 16)).lineSpacing(6).foregroundStyle(Look.ink).lineLimit(1...6).focused($writing)
                .accessibilityLabel("What should it look at?")
        }
        .padding(.horizontal, 18).padding(.vertical, 14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .clipShape(RoundedRectangle(cornerRadius: 26))
        .raised(26)
    }

    /// A new task's folder, picked from Zero's own list.
    private var placePill: some View {
        Button {
            choosingPlace.toggle()
        } label: {
            HStack(spacing: 8) {
                Image("folder-glyph").resizable().frame(width: 18, height: 18).foregroundStyle(Look.accent)
                Text(place.map { ($0 as NSString).lastPathComponent } ?? "Folder")
                    .font(.system(size: 16, weight: .medium)).foregroundStyle(Look.ink).lineLimit(1)
                if place != nil {
                    Image("circle-check-glyph").resizable().frame(width: 18, height: 18).foregroundStyle(Look.ink)
                }
            }
            .padding(.horizontal, 16).frame(height: 44).background(Look.hover, in: Capsule()).contentShape(Capsule())
        }
        .buttonStyle(.plain)
    }

    /// The folders, under the pill: drawn in place (a popover from a list's row didn't open in the share sheet).
    private var places: some View {
        VStack(spacing: 0) {
            ForEach(projects, id: \.self) { project in
                Button {
                    picked = "new:" + project
                    choosingPlace = false
                } label: {
                    HStack {
                        Text((project as NSString).lastPathComponent).font(.system(size: 16)).foregroundStyle(Look.ink).lineLimit(1)
                        Spacer(minLength: 16)
                        if project == place {
                            Image("check-outline").resizable().frame(width: 18, height: 18).foregroundStyle(Look.ink)
                        }
                    }
                    .padding(.horizontal, 16).frame(height: 44).contentShape(Rectangle())
                }
                .buttonStyle(.plain).accessibilityAddTraits(project == place ? .isSelected : [])
            }
        }
        .padding(4)
        .raised(20)
    }

    private func heading(_ title: String) -> some View {
        Text(title).font(.system(size: 14, weight: .semibold)).foregroundStyle(Look.ink2).accessibilityAddTraits(.isHeader)
            .listRowInsets(EdgeInsets(top: 12, leading: 20, bottom: 4, trailing: 20)).plainRow()
    }

    /// What's shared, small: each image, or the video's first frame.
    private func loadThumbnails() async {
        if let video {
            guard let file = await movie(video) else { return }
            let generator = AVAssetImageGenerator(asset: AVURLAsset(url: file))
            generator.appliesPreferredTrackTransform = true
            generator.maximumSize = CGSize(width: 168, height: 168)
            if let frame = try? await generator.image(at: .zero).image { thumbnails = [UIImage(cgImage: frame)] }
            return
        }
        for provider in providers.prefix(8) {
            if let data = await imageData(provider),
                let image = UIImage(data: data)?.preparingThumbnail(of: CGSize(width: 168, height: 168))
            {
                thumbnails.append(image)
            }
        }
    }

    private func imageData(_ provider: NSItemProvider) async -> Data? {
        await withCheckedContinuation { done in
            provider.loadDataRepresentation(forTypeIdentifier: UTType.image.identifier) { data, _ in done.resume(returning: data) }
        }
    }

    private func connect() async {
        guard let pairing = Pairing.load(), let lines = try? TunnelLines(pairing: pairing) else {
            #if DEBUG && targetEnvironment(simulator)
                // Unpaired in the Simulator: a few tasks as the Mac lists them, to see the sheet with.
                let now = Int(Date().timeIntervalSince1970 * 1000)
                let sample: [[String: Any]] = [
                    [
                        "session": "a", "task": "Server status dashboard", "state": "working", "provider": "claude",
                        "now": "Wiring the uptime checks into the page", "at": now - 60_000,
                    ],
                    [
                        "session": "b", "task": "Zero", "state": "answered", "provider": "claude",
                        "now": "The fade above the composer now shows only while text runs under it.", "at": now - 300_000,
                    ],
                    [
                        "session": "c", "task": "HaloPSA (U-9378)", "state": "handed", "provider": "codex", "now": "Ready for your review",
                        "at": now - 3_600_000,
                    ],
                    ["session": "d", "task": "Website and docs for Zero", "state": "idle", "provider": "claude", "at": now - 86_400_000],
                ].map { $0.merging(["place": "/work", "online": true, "asks": [], "workers": 0, "workspace": "zero"]) { a, _ in a } }
                rows = sample.compactMap { try? JSONDecoder().decode(BoardRow.self, from: JSONSerialization.data(withJSONObject: $0)) }
                projects = ["/Users/me/zero", "/Users/me/site", "/Users/me/hallow"]
            #else
                problem = "Pair Zero with your Mac first."
            #endif
            return
        }
        let link = ZerodLink(connection: lines)
        self.link = link
        do {
            // The Tasks list's: the app's workspace, the Mac's sidebar arrangement.
            let workspace = Keychain.read("workspace").map { String(decoding: $0, as: UTF8.self) } ?? "zero"
            let sidebar = (try? await link.call("sidebar", [:])) as? [String: String] ?? [:]
            rows = BoardRow.sorted(
                try await link.board().filter { $0.workspace == workspace },
                by: BoardRow.Sort(rawValue: sidebar["sort"] ?? "") ?? .state, order: sidebar["order"] ?? "")
            projects = (try? await link.call("projects")) as? [String] ?? []
        } catch {
            problem = "Can't reach \(Pairing.load()?.name ?? "your Mac"). Zero needs to be open there."
        }
    }

    private func send() async {
        guard let link, let picked else { return }
        sending = true
        defer { sending = false }
        do {
            var images: [Data] = []
            var about: String?
            if let video {
                guard let file = await movie(video), let recording = await Recording.read(file, transcribe: false) else {
                    problem = "Couldn't read that video."
                    return
                }
                images = recording.frames
                about = recording.text
            } else {
                for provider in providers { if let image = await jpeg(provider) { images.append(image) } }
            }
            var paths: [String] = []
            for (index, image) in images.enumerated() {
                if let path = try await link.call("upload", ["name": "shared-\(index + 1).jpg", "data": image.base64EncodedString()])
                    as? String
                {
                    paths.append(path)
                }
            }
            let asked =
                text.isEmpty ? (about == nil ? "Have a look at \(paths.count == 1 ? "this" : "these")." : "Have a look at this.") : text
            let words = [asked, about].compactMap { $0 }.joined(separator: "\n\n")
            if picked.hasPrefix("task:") {
                try await link.send(session: String(picked.dropFirst(5)), text: words, images: paths)
            } else {
                // With the agent New task last started one with, as the app would.
                let provider =
                    Keychain.read("newTaskProvider").flatMap { Provider(rawValue: String(decoding: $0, as: UTF8.self)) } ?? .claude
                _ = try await link.start(provider: provider, cwd: String(picked.dropFirst(4)), prompt: words, images: paths)
            }
            done()
        } catch {
            problem = "Couldn't send: \(error.localizedDescription)"
        }
    }

    /// The video as a file of the extension's own, to read its frames from (the one handed over goes when this returns).
    private func movie(_ provider: NSItemProvider) async -> URL? {
        await withCheckedContinuation { done in
            provider.loadFileRepresentation(forTypeIdentifier: UTType.movie.identifier) { url, _ in
                guard let url else { done.resume(returning: nil); return }
                let copy = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString).appendingPathExtension(
                    url.pathExtension)
                done.resume(returning: (try? FileManager.default.copyItem(at: url, to: copy)) != nil ? copy : nil)
            }
        }
    }

    /// The image as a JPEG, whatever it was (a screenshot's PNG, a photo's HEIC): what every agent reads.
    private func jpeg(_ provider: NSItemProvider) async -> Data? {
        await withCheckedContinuation { done in
            provider.loadDataRepresentation(forTypeIdentifier: UTType.image.identifier) { data, _ in
                done.resume(returning: data.flatMap(UIImage.init(data:))?.jpegData(compressionQuality: 0.9))
            }
        }
    }
}

/// A task to send to: a robot in a circle (never a provider's logo) with the task's state at its corner, its name and
/// when it moved, what it says in up to two lines, and the tick once picked.
private struct ShareRow: View {
    let row: BoardRow
    let picked: Bool
    let pick: () -> Void

    var body: some View {
        Button(action: pick) {
            HStack(spacing: 12) {
                Image("robot-outline").resizable().frame(width: 20, height: 20).foregroundStyle(Look.ink2)
                    .frame(width: 40, height: 40)
                    .background(Look.tertiary, in: Circle())
                    .overlay { Circle().strokeBorder(Look.borderSubtle) }
                    .overlay(alignment: .bottomTrailing) {
                        state.frame(width: 20, height: 20).background(Look.page, in: Circle()).offset(x: 3, y: 3)
                            .accessibilityLabel(StateGlyph.look(row.ownState).name)
                    }
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 8) {
                        Text(row.task).font(.system(size: 16, weight: .semibold)).foregroundStyle(Look.ink).lineLimit(1)
                            .frame(maxWidth: .infinity, alignment: .leading)
                        if let at = row.at { Text(Ago.short(at)).font(.system(size: 14)).foregroundStyle(Look.ink3).monospacedDigit() }
                    }
                    if let said = row.needs ?? row.now, !said.isEmpty {
                        Text(said).font(.system(size: 14)).foregroundStyle(Look.ink2).lineLimit(2).multilineTextAlignment(.leading)
                    }
                }
                Image("circle-check-glyph").resizable().frame(width: 20, height: 20).foregroundStyle(Look.ink).opacity(picked ? 1 : 0)
                    .accessibilityHidden(true)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain).accessibilityAddTraits(picked ? .isSelected : [])
    }

    /// The state's own colour where it asks something of the user; what only goes on is grey.
    @ViewBuilder private var state: some View {
        let look = StateGlyph.look(row.ownState)
        switch row.ownState {
        case .working: Spinner(color: Look.ink3).frame(width: 14, height: 14)
        case .answered: Image(look.icon).resizable().frame(width: 16, height: 16).foregroundStyle(Look.ink)
        case .inTerminal: Image(look.icon).resizable().frame(width: 16, height: 16).foregroundStyle(Look.ink3)
        default: StateGlyph(state: row.ownState)
        }
    }
}

/// The console's colours (web/src/styles.css), in both appearances.
private enum Look {
    static let page = pair(0xFCFCFC, 0x000000)
    static let elevated = pair(0xFFFFFF, 0x1B1B1B)
    static let tertiary = pair(0xF9F9F9, 0x212121)
    static let ink = pair(0x0D0D0D, 0xEDEDED)
    static let ink2 = pair(0x5D5D5D, 0xCDCDCD)
    static let ink3 = pair(0x8F8F8F, 0xAFAFAF)
    static let danger = pair(0xCC0022, 0xFF6764)
    static let accent = pair(0x0285FF, 0x0285FF)
    static let hover = tint(0.05, 0.10)
    static let chip = tint(0.10, 0.10)
    static let border = tint(0.10, 0.15)
    static let borderSubtle = tint(0.05, 0.05)
    /// A raised box's edge: a shadow's hairline in light, a light ring in dark.
    static let ring = tint(0.04, 0.10)

    private static func pair(_ light: Int, _ dark: Int) -> Color { Theme.dynamic(dark: solid(dark), light: solid(light)) }
    private static func tint(_ light: CGFloat, _ dark: CGFloat) -> Color {
        Theme.dynamic(dark: UIColor(white: 1, alpha: dark), light: UIColor(white: 0, alpha: light))
    }
    private static func solid(_ hex: Int) -> UIColor {
        UIColor(red: CGFloat(hex >> 16) / 255, green: CGFloat(hex >> 8 & 0xFF) / 255, blue: CGFloat(hex & 0xFF) / 255, alpha: 1)
    }
}

extension View {
    /// The composer's surface: the elevated fill, a hairline and a soft shadow (none to see in dark).
    fileprivate func raised(_ radius: CGFloat) -> some View {
        background {
            RoundedRectangle(cornerRadius: radius).fill(Look.elevated)
                .shadow(color: .black.opacity(0.04), radius: 4, y: 2)
                .shadow(color: .black.opacity(0.03), radius: 20, y: 4)
        }
        .overlay { RoundedRectangle(cornerRadius: radius).strokeBorder(Look.ring).allowsHitTesting(false) }
    }

    fileprivate func plainRow() -> some View { listRowSeparator(.hidden).listRowBackground(Color.clear) }
}

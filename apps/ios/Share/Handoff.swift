import UIKit
import UniformTypeIdentifiers

/// The share sheet where the phone has no pairing of its own (the console is its device): what's shared is copied into
/// the App Group for the app (`Shares`), and the app is opened to give it to the page. If it can't be opened from here,
/// the sheet says so; the app finds the share anyway when it next comes to the front.
final class HandoffController: UIViewController {
    private let providers: [NSItemProvider]
    private let root: URL
    private let spinner = SpinnerView()
    private let label = UILabel()
    private let close = UIButton(configuration: .glass())

    init(providers: [NSItemProvider], root: URL) {
        self.providers = providers
        self.root = root
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = UIColor(named: "page")
        spinner.color = UIColor(Theme.knob)
        label.text = "Opening Zero"
        label.font = .preferredFont(forTextStyle: .body)
        label.textAlignment = .center
        label.numberOfLines = 0
        close.configuration?.title = "Done"
        close.isHidden = true
        close.addAction(
            UIAction { [weak self] _ in self?.extensionContext?.completeRequest(returningItems: nil) }, for: .primaryActionTriggered)
        let stack = UIStackView(arrangedSubviews: [spinner, label, close])
        stack.axis = .vertical
        stack.alignment = .center
        stack.spacing = 16
        stack.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(stack)
        NSLayoutConstraint.activate([
            spinner.widthAnchor.constraint(equalToConstant: 24), spinner.heightAnchor.constraint(equalToConstant: 24),
            stack.centerYAnchor.constraint(equalTo: view.centerYAnchor),
            stack.leadingAnchor.constraint(equalTo: view.layoutMarginsGuide.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: view.layoutMarginsGuide.trailingAnchor),
        ])
        Task { await handOff() }
    }

    private func handOff() async {
        let id = UUID().uuidString.lowercased()
        let folder = root.appendingPathComponent(id, isDirectory: true)
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            var items: [Shares.Item] = []
            for (index, provider) in providers.enumerated() {
                if let item = await Self.copy(provider, into: folder, number: index + 1) { items.append(item) }
            }
            guard !items.isEmpty else { throw CocoaError(.fileReadUnknown) }
            // Written last: a folder without its list isn't a share yet, for the app.
            try JSONEncoder().encode(Shares.Manifest(items: items)).write(
                to: folder.appendingPathComponent("share.json"), options: .atomic)
        } catch {
            try? FileManager.default.removeItem(at: folder)
            return stop("Couldn't read what was shared.")
        }
        // An extension has no `UIApplication.shared`, but its responder chain ends in its application.
        var next: UIResponder? = self
        while let responder = next {
            if let app = responder as? UIApplication {
                if await app.open(URL(string: "zero://share/\(id)")!) { extensionContext?.completeRequest(returningItems: nil); return }
                break
            }
            next = responder.next
        }
        stop("Open Zero to finish")
    }

    private func stop(_ words: String) {
        spinner.isHidden = true
        label.text = words
        close.isHidden = false
    }

    /// An image as a JPEG (what every agent reads, as the paired path sends), a video as it is.
    private static func copy(_ provider: NSItemProvider, into folder: URL, number: Int) async -> Shares.Item? {
        if provider.hasItemConformingToTypeIdentifier(UTType.movie.identifier) {
            return await withCheckedContinuation { done in
                provider.loadFileRepresentation(forTypeIdentifier: UTType.movie.identifier) { url, _ in
                    guard let url else { return done.resume(returning: nil) }
                    let ext = url.pathExtension.isEmpty ? "mov" : url.pathExtension.lowercased()
                    let name = "\(number).\(ext)"
                    let target = folder.appendingPathComponent(name)
                    guard (try? FileManager.default.copyItem(at: url, to: target)) != nil,
                        let size = try? target.resourceValues(forKeys: [.fileSizeKey]).fileSize
                    else { return done.resume(returning: nil) }
                    let type = UTType(filenameExtension: ext)?.preferredMIMEType ?? "video/quicktime"
                    done.resume(returning: Shares.Item(name: name, type: type, size: size))
                }
            }
        }
        return await withCheckedContinuation { done in
            provider.loadDataRepresentation(forTypeIdentifier: UTType.image.identifier) { data, _ in
                let name = "\(number).jpg"
                guard let jpeg = data.flatMap(UIImage.init(data:))?.jpegData(compressionQuality: 0.9),
                    (try? jpeg.write(to: folder.appendingPathComponent(name))) != nil
                else { return done.resume(returning: nil) }
                done.resume(returning: Shares.Item(name: name, type: "image/jpeg", size: jpeg.count))
            }
        }
    }
}

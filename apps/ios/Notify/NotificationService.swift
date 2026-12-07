import AppIntents
import CryptoKit
import UserNotifications

/// A push's real words, opened here: the Mac seals them for this phone (Tunnel.seal), so Apple carries only "A task
/// has news".
final class NotificationService: UNNotificationServiceExtension {
    override func didReceive(_ request: UNNotificationRequest, withContentHandler done: @escaping (UNNotificationContent) -> Void) {
        guard let content = request.content.mutableCopy() as? UNMutableNotificationContent else { return done(request.content) }
        let sealed = (content.userInfo["zero"] as? String).flatMap { Data(base64Encoded: $0) }
        // Sealed for the app's page (a Mac the page links to, named in the push) with the note key, or for the phone's own
        // pairing with its key.
        let from = (content.userInfo["from"] as? String).flatMap { Data(base64Encoded: $0) }
        let shown: Tunnel.Shown
        let viaPage: Bool
        if let from, NoteKey.macs.contains(from), let key = NoteKey.existing() {
            (shown, viaPage) = (Tunnel.shown(sealed, with: key, from: from, claimed: false), true)
        } else if let pairing = Pairing.load(), let key = try? Curve25519.KeyAgreement.PrivateKey(rawRepresentation: pairing.key) {
            (shown, viaPage) = (Tunnel.shown(sealed, with: key, from: pairing.macKey, claimed: pairing.claimed == true), false)
        } else {
            return done(content)
        }
        // From a Mac the network removed: its one fixed line, nothing it wrote (the app opens no task for it either).
        guard shown.opens else {
            let fixed = UNMutableNotificationContent()
            fixed.title = shown.title ?? ""
            fixed.sound = content.sound
            return done(fixed)
        }
        // The app's page answers it (AppDelegate): the app comes to the front for its buttons.
        if viaPage { content.userInfo["page"] = true }
        content.title = shown.title ?? content.title
        content.body = shown.body ?? content.body
        // The task's latest word, as the message this notification is (its identifier is the task's session): "reply…"
        // to it with Siri, from AirPods or the lock screen, goes to the task. The app resolves it (Siri.swift).
        content.appEntityIdentifiers = [EntityIdentifier(for: ZeroMessage.self, identifier: request.identifier + "/latest")]
        // An ask waiting on the user (its own notification, or its task's): answered from the notification, its options
        // as buttons (AskActions). Else a task's: Reply, a text field going to the task (the app's AppDelegate).
        if let ask = shown.ask {
            let category = AskActions.category(kind: ask.kind, options: ask.options, opening: viaPage)
            content.categoryIdentifier = category.identifier
            content.userInfo["ask"] = ask.id
            Task {
                await AskActions.register(category)
                done(content)
            }
            return
        }
        if !request.identifier.hasPrefix("ask-") { content.categoryIdentifier = viaPage ? "task.open" : "task" }
        done(content)
    }
}

/// The app's message entity, by name only: what a notification's identifier names. Its query is the app's.
struct ZeroMessage: AppEntity {
    static let typeDisplayRepresentation: TypeDisplayRepresentation = "Message"
    static let defaultQuery = Query()
    var id: String
    var displayRepresentation: DisplayRepresentation { "Message" }
    struct Query: EntityQuery { func entities(for identifiers: [String]) async throws -> [ZeroMessage] { [] } }
}

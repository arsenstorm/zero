import AppKit
import ShellRules
import UserNotifications

/// The page's notifications (lib/notify.ts, the Web Notifications API, which a web view lacks) as the Mac's own: a
/// stand-in `Notification` in the page posts each one here, its tag the notification's id (the next with the same tag
/// replaces it), and a click comes back to the page's own handler.
@MainActor enum Notes {
    private static var center: UNUserNotificationCenter { .current() }

    /// As the page's `Notification.permission` says it.
    static func permission() async -> String {
        switch await center.notificationSettings().authorizationStatus {
        case .authorized, .provisional: "granted"
        case .denied: "denied"
        default: "default"
        }
    }

    /// The system's question, once (Settings › Inbox's Allow on the page).
    static func ask() async -> String {
        _ = try? await center.requestAuthorization(options: [.alert, .sound])
        return await permission()
    }

    /// `data` is the page's `Notification` options' `data`: `{ask, options}` for an ask (its options as buttons, and
    /// Reply), `{session}` for a task (Reply). Answered there, the page sends it (`answer`, `reply`), the window left
    /// where it is.
    static func show(id: String, title: String, body: String, data: [String: Any]?) {
        guard !id.isEmpty else { return }
        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        content.sound = .default
        if let category = category(id, data) {
            categories[id] = category
            center.setNotificationCategories(Set(categories.values))
            content.categoryIdentifier = category.identifier
            content.userInfo = data ?? [:]
        }
        center.add(UNNotificationRequest(identifier: id, content: content, trigger: nil))
    }

    static func remove(id: String) {
        center.removeDeliveredNotifications(withIdentifiers: [id])
        center.removePendingNotificationRequests(withIdentifiers: [id])
        if categories.removeValue(forKey: id) != nil { center.setNotificationCategories(Set(categories.values)) }
    }

    /// Each shown notification's actions, by its id: an ask's buttons are its own.
    private static var categories: [String: UNNotificationCategory] = [:]
    private static let reply = UNTextInputNotificationAction(
        identifier: "reply", title: "Reply", options: [], textInputButtonTitle: "Send", textInputPlaceholder: "")

    private static func category(_ id: String, _ data: [String: Any]?) -> UNNotificationCategory? {
        if data?["ask"] is String {
            let options = (data?["options"] as? [String] ?? []).prefix(9).enumerated().map { i, label in
                UNNotificationAction(identifier: "option-\(i)", title: label, options: [])
            }
            return UNNotificationCategory(identifier: "ask-" + id, actions: options + [reply], intentIdentifiers: [])
        }
        if data?["session"] is String {
            return UNNotificationCategory(identifier: "task-" + id, actions: [reply], intentIdentifiers: [])
        }
        return nil
    }


    /// The page's side: `Notification` as lib/notify.ts uses it (permission, requestPermission, the constructor with
    /// title, body and tag, close, onclick, onclose), and `__zeroNotes` for the app's answers.
    static func script(_ permission: String) -> String {
        """
        (() => {
          const post = (m) => window.webkit.messageHandlers.zero.postMessage(m);
          const shown = new Map();
          let permission = "\(permission)";
          let asking = [];
          let made = 0;
          class Notification extends EventTarget {
            static get permission() { return permission; }
            static requestPermission(done) {
              return new Promise((resolve) => {
                asking.push((p) => { done?.(p); resolve(p); });
                post({ type: "notifyPermission" });
              });
            }
            constructor(title, options = {}) {
              super();
              this.title = String(title);
              this.body = String(options.body ?? "");
              this.tag = String(options.tag ?? "");
              this.data = options.data ?? null;
              this.onclick = this.onclose = this.onshow = this.onerror = null;
              this.id = this.tag || `note-${++made}`;
              shown.set(this.id, this);
              if (permission === "granted") post({ type: "notify", id: this.id, title: this.title, body: this.body, data: this.data });
            }
            close() {
              if (shown.get(this.id) !== this) return;
              shown.delete(this.id);
              post({ type: "unnotify", id: this.id });
              const e = new Event("close");
              this.onclose?.(e);
              this.dispatchEvent(e);
            }
          }
          Object.defineProperty(window, "Notification", { value: Notification, configurable: true, writable: true });
          window.__zeroNotes = {
            permission(p) { permission = p; const waiting = asking; asking = []; waiting.forEach((f) => f(p)); },
            click(id) {
              const note = shown.get(id);
              if (!note) return false;
              const e = new Event("click", { cancelable: true });
              note.onclick?.(e);
              note.dispatchEvent(e);
              return true;
            },
          };
        })();
        """
    }
}

extension Notes {
    /// The delegate: banners even while the app is in front (the page shows one only while the user isn't looking at
    /// it), and a click brings the window and opens what it's about.
    final class Delegate: NSObject, UNUserNotificationCenterDelegate {
        func userNotificationCenter(
            _ center: UNUserNotificationCenter, willPresent notification: UNNotification
        ) async -> UNNotificationPresentationOptions { [.banner, .list, .sound] }

        @MainActor
        func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse) async {
            let action = response.actionIdentifier
            let text = (response as? UNTextInputNotificationResponse)?.userText
            if let answer = notificationAnswer(action, text: text, data: response.notification.request.content.userInfo) {
                return Shell.shared.tell(answer)
            }
            guard action == UNNotificationDefaultActionIdentifier else { return }
            (NSApp.delegate as? App)?.show()
            Shell.shared.clicked(response.notification.request.identifier)
        }
    }
    static let delegate = Delegate()
}

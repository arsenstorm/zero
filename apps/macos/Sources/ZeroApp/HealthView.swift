import AppKit
import SwiftUI
import ZeroCore

/// The foot of Settings › General: the version and its update, Zero's own checks, and what's there to look into: the
/// daemon when it doesn't start at login, which icons this build draws, the log, the welcome. About and Health are
/// ids links scroll to.
struct AboutSections: View {
    let settings: Settings
    let showOnboarding: () -> Void

    var body: some View {
        Sections {
            SettingsSection(title: "About") {
                Rows {
                    UpdateRow()
                    // The one difference between an official build and one from source, shown so no one wonders.
                    SettingRow(
                        setting: .icons, title: Nucleo.set == "Nucleo" ? "Icons: Nucleo" : "Icons: Lucide (open-source build)",
                        detail: Nucleo.set == "Nucleo"
                            ? "Official builds draw Nucleo's licensed icons."
                            : "Built from source, Zero draws Lucide's icons in place of Nucleo's. Nothing else differs."
                    ) { EmptyView() }
                }
            }
            .id("about")
            HealthPage().id("health")
            SettingsSection(title: "Help") {
                Rows {
                    SettingRow(
                        .showLog,
                        detail: Log.file.path.replacingOccurrences(of: NSHomeDirectory(), with: "~")
                    ) {
                        DialogButton(title: "Show", size: .compact) { NSWorkspace.shared.open(Log.file) }
                    }
                    SettingRow(.showWelcome) {
                        DialogButton(title: "Open", size: .compact, action: showOnboarding)
                    }
                }
            }
        }
    }
}

/// Zero's own checks (HealthMonitor): each one's state as a pill, what it found, and its fix.
private struct HealthPage: View {
    @State private var busy = false

    var body: some View {
        let monitor = HealthMonitor.shared
        SettingsSection(
            title: "Health",
            accessory: AnyView(GhostButton(title: "Check now", icon: "arrow-rotate-clockwise") { run { await monitor.check() } })
        ) {
            Rows {
                ForEach(monitor.checks) { check in
                    SettingRow(title: check.title, detail: check.detail) {
                        // The pill before the fix, as every Settings row has it: the trailing edge is the control's.
                        HStack(spacing: 10) {
                            // An OK check reads its detail alone: a column of OKs says nothing.
                            if check.state != .ok {
                                StatePill(text: Self.label(check.state), color: Self.color(check.state))
                            }
                            if let fix = check.fix { button(fix) }
                        }
                    }
                }
            }
        }
        .task { await monitor.check() }
    }

    @ViewBuilder private func button(_ fix: HealthCheck.Fix) -> some View {
        let monitor = HealthMonitor.shared
        switch fix {
        case .restartZerod:
            DialogButton(title: "Restart zerod", size: .compact, enabled: !busy) { run { await monitor.restartZerod() } }
                .tip("Running agents pause between steps, then carry on under a zerod Zero starts")
        case .startZerod: DialogButton(title: "Start zerod", size: .compact, enabled: !busy) { run { await monitor.startZerod() } }
        case .openReport(let url):
            DialogButton(title: "Open report", size: .compact) {
                NSWorkspace.shared.open(url)
                run { await monitor.markSeen() }
            }
        case .dismiss: DialogButton(title: "Dismiss", size: .compact) { run { await monitor.markSeen() } }
        }
    }

    private func run(_ work: @escaping () async -> Void) {
        busy = true
        Task {
            await work(); busy = false
        }
    }

    static func label(_ state: HealthCheck.State) -> String {
        switch state {
        case .ok: "OK"
        case .info: "Past"
        case .warning: "Warning"
        case .failing: "Failing"
        case .unknown: "Unknown"
        }
    }

    static func color(_ state: HealthCheck.State) -> StateColor {
        switch state {
        case .ok: StateColor(Theme.success)
        case .info, .unknown: Theme.quiet
        // Trouble's and Blocked's, as they mean.
        case .warning: Theme.trouble
        case .failing: Theme.blocked
        }
    }
}

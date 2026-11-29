import AppKit
import SwiftUI
import ZeroCore

/// Whether zerod starts at login as Zero's LaunchAgent: on unless the user switched it off in Login Items, where it's
/// switched back on (macOS lets only the user do that). Settings reads it again as Zero comes back from System Settings.
struct ZerodAgentRow: View {
    let state: ZerodAgent.State

    var body: some View {
        SettingRow(.zerodAtLogin, detail: detail) {
            switch state {
            // On, General doesn't show the row; unavailable, its detail says why.
            case .on, .unavailable: EmptyView()
            case .off: DialogButton(title: "Login Items", size: .compact) { ZerodAgent.openLoginItems() }
            }
        }
    }

    private var detail: String {
        switch state {
        case .on, .off: "Off in Login Items, so the daemon starts only when Zero opens"
        case .unavailable: ZerodAgent.whyNot()
        }
    }
}

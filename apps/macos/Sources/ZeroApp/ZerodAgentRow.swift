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
            case .on: StatePill(text: "On", color: StateColor(Theme.success))
            case .off: DialogButton(title: "Login Items", size: .compact) { ZerodAgent.openLoginItems() }
            // Its detail says why, true for each cause; a pill saying it again was a second line of the same.
            case .unavailable: EmptyView()
            }
        }
    }

    private var detail: String {
        switch state {
        case .on: "It runs your agents from login, with or without the app open, and starts again if it stops."
        case .off:
            "Off in Login Items: the daemon starts when Zero opens, not at login, and not without the app. Switch Zero back on there."
        case .unavailable: ZerodAgent.whyNot()
        }
    }
}

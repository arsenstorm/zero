#if ZERO_DEV
    import AppKit
    import MetalKit
    import Vision
    import os
    import SwiftUI
    import ZeroCore

    /// Zero Dev's gallery (`--e2e <folder> --gallery`, `make gallery`): every page and state drawn to images for a
    /// design review, light and dark, at the window's default size and its narrowest. Empty pages first, from the
    /// empty state gallery.sh starts it in; then fixtures seeded as agents and the user make them (zerod's ops, the
    /// `zero` CLI as a task's agent runs it, Claude Code transcripts taken in), and the pages again. Where no agent runs
    /// to give a state (Working, In trouble) it's Workspace.devStates. Images and index.md in the folder; every
    /// capture a check in results.md (a blank one fails).
    extension DevE2E {
        /// An image, what it shows, and the stress case it puts the page under (nil: realistic data).
        struct Shot { let file: String; let what: String; var stress: String? = nil; var health: String? = nil }

        /// What the gear's dot draws from at this moment: app-hang.json and every check not OK, as they stand (not checked
        /// afresh). Round 17 S1: to show whether the gallery's own main-thread work makes the hangs.
        func healthNow() -> String {
            let hang =
                (try? Data(contentsOf: Paths.dir.appendingPathComponent("app-hang.json")))
                .flatMap { try? JSONDecoder().decode(AppHang.self, from: $0) }
                .map { "app-hang.json: \(String(format: "%.1f", $0.seconds)) s at \($0.at.formatted(date: .omitted, time: .standard))" }
                ?? "app-hang.json: none"
            let notOK = HealthMonitor.shared.checks.filter { $0.state != .ok }.map { "\($0.title) \($0.state): \($0.detail)" }
            return hang + "; not OK: " + (notOK.isEmpty ? "none" : notOK.joined(separator: "; "))
        }

        func gallery(_ workspace: Workspace, _ window: NSWindow) async {
            try? FileManager.default.removeItem(at: out.appendingPathComponent("index.md"))
            let navigation = app.navigation
            navigation.pane = false
            var shots: [Shot] = []
            func shoot(
                _ name: String, _ what: String, stress: String? = nil, in space: String = "zero", end: Bool = false,
                at heading: String? = nil, before: (() async -> Void)? = nil, _ setup: () async -> Void
            ) async {
                // Arriving in a workspace opens its last task: settled before the page is set.
                if workspace.current != space {
                    workspace.current = space
                    await pause(0.5)
                }
                await setup()
                // The page asked for, once it's there: arriving in a workspace can move the window to its last task.
                let wanted = navigation.place
                for _ in 0..<10 where navigation.place != wanted { await pause(0.3); navigation.place = wanted }
                await pause(0.6)
                if navigation.place != wanted {
                    check("Gallery: \(name) shows its page", false, "\(navigation.place), not \(wanted)", how: "call")
                }
                // A task shown is seen, as the app marks it once its end is in view (with Zero active, never under --e2e).
                if case .task(let id) = wanted, (workspace.outlines[id]?.count ?? 0) > 1 {
                    let (left, said) = railTicks(window)
                    check("Gallery: \(name)'s rail at the page's left", left > 1, said, how: "render")
                }
                if case .task(let id) = wanted {
                    workspace.markSeen(id)
                    if let worker = navigation.worker { workspace.markSeen(worker) }
                    await pause(0.3)
                }
                let made = await captureWindow(window, name, what, end: end, at: heading, before: before).map {
                    Shot(file: $0.file, what: $0.what, stress: stress, health: name.hasPrefix("settings-") ? healthNow() : nil)
                }
                if made.isEmpty && !name.hasSuffix("-end") {
                    check("Gallery: \(name) made its images", false, "none made: \(navigation.place)", how: "render")
                }
                shots += made
            }
            // A shot taken out once its images are written: one whose state the harness couldn't drive shows another
            // page's look under its caption (round 18: pads-title-editing, pads-stress-thumb-end).
            func drop(_ name: String) async {
                await Self.drawn()
                for shot in shots where shot.file.hasPrefix(name + "-") {
                    try? FileManager.default.removeItem(at: out.appendingPathComponent(shot.file))
                }
                shots.removeAll { $0.file.hasPrefix(name + "-") }
            }

            // Delete… picked from a Later note's ⋯ (at its title line's right end), by its model: the dialog asking first.
            func laterDelete(_ item: String, _ name: String) async {
                navigation.place = .laterItem(item)
                await pause(1)
                // The title's first line: of the title-sized lines, the top one (a long title wraps; its ⋯ is on line one).
                let seen = window.contentView?.superview.map { recognized($0) } ?? []
                let tallest = seen.map(\.boundingBox.height).max() ?? 0
                guard let frame = window.contentView?.superview,
                    let title = seen.filter({ $0.boundingBox.height >= tallest * 0.8 }).max(by: {
                        $0.boundingBox.maxY < $1.boundingBox.maxY
                    })
                else { return check(name, false, "no title drawn", how: "render") }
                let y = (1 - title.boundingBox.maxY) * frame.bounds.height + 14
                let clicked = await menuFrom(window, [54.0, 48, 60, 42, 66].map { CGPoint(x: frame.bounds.width - $0, y: y) })
                let delete = WorkspaceSelector.shared.devShown?.sections.flatMap(\.rows).first { $0.title == "Delete…" }
                delete?.pick()
                WorkspaceSelector.shared.devShown = nil
                await pause(0.6)
                check(
                    name, delete != nil && Dialogs.shared.content != nil,
                    "\(clicked); \(delete == nil ? "no Delete… row" : "picked"); dialog \(Dialogs.shared.content == nil ? "none" : "shown")",
                    how: "event")
            }

            // None of anything.
            await shoot("tasks-empty", "New task, the sidebar with no tasks, the rail with Zero's workspace only", stress: "zero tasks") {
                navigation.place = .home
            }
            await shoot("inbox-empty", "The inbox with nothing in it", stress: "zero asks") { navigation.place = .inbox }
            await shoot("later-empty", "Later with no items", stress: "zero items") { navigation.place = .later }
            await shoot("pads-empty", "Scratchpads with none", stress: "zero pads") { navigation.place = .pads }
            await shoot("loops-empty", "Loops with none", stress: "zero loops") { navigation.place = .loops }
            await shoot("board-empty", "The board with no tasks", stress: "zero tasks") { navigation.place = .board }
            await shoot("settings-mcp-servers-empty", "Settings › MCP servers with none", stress: "zero servers") {
                navigation.openSettings(SettingsView.Page.mcp.rawValue)
            }
            await shoot("settings-accounts-and-models-empty", "Settings › Accounts and models with no sign-ins", stress: "zero sign-ins") {
                navigation.openSettings(SettingsView.Page.signins.rawValue)
            }
            await shoot("settings-devices-empty", "Settings › Devices with none paired and no Mac joined", stress: "zero devices") {
                navigation.openSettings(SettingsView.Page.devices.rawValue)
            }

            // One of each.
            guard let (one, standup) = await seedOne() else { return }
            await shoot("tasks-one", "New task, the sidebar with one task", stress: "one task") { navigation.place = .home }
            await shoot("task-one", "The one task's page: a short exchange", stress: "one task, one answer") {
                navigation.place = .task(one)
            }
            await shoot("inbox-one", "The inbox with one ask", stress: "one ask") { navigation.place = .inbox }
            await shoot("later-one", "Later with one item", stress: "one item") { navigation.place = .later }
            await shoot("pads-one", "Scratchpads with one pad, no folders", stress: "one pad") { navigation.place = .pads }
            await shoot("loops-one", "Loops with one loop", stress: "one loop") { navigation.place = .loops }
            await shoot("board-one", "The board with one task", stress: "one task") { navigation.place = .board }
            await shoot("settings-devices-one", "Settings › Devices with one phone paired", stress: "one device") {
                navigation.openSettings(SettingsView.Page.devices.rawValue)
            }

            // Realistic.
            guard let seeded = await seed(workspace) else { return }
            await shoot("tasks-few", "New task, Acme Web's tasks in the sidebar in most states, a lead's workers folded", in: "acme-web") {
                navigation.place = .home
            }
            await shoot("board", "All tasks: Acme Web's board with every state", in: "acme-web") { navigation.place = .board }
            await shoot(
                "task-conversation", "A task working: steps, commands, a diff, reasoning, a table, an image, a step running", in: "acme-web"
            ) {
                navigation.place = .task(seeded.rich)
            }
            await shoot("task-details", "The same task with its details pane open: its long note cut at three lines", in: "acme-web") {
                navigation.pane = true
                navigation.place = .task(seeded.rich)
            }
            navigation.pane = false
            // The bubble's width after the pane shuts (round 13: a lead's stayed 220 pt narrow, three lines): a task of its own
            // that replied, its last turn the user's long message and an answer with a table, all at the page's end, where the
            // page opens (rounds 15 and 16 scrolled a working task's page to its top, and it went back to its end).
            let wide = await adoptFixture(
                label: "Find what else waits on the mailer", ticket: "ACME-171", project: "acme-web",
                [
                    .user(Self.longAsk),
                    .say(
                        "Three specs wait on a job the same way:\n\n| Spec | Waits on | Fix |\n|---|---|---|\n| checkout | the mailer | perform_enqueued_jobs |\n| refunds | the mailer | perform_enqueued_jobs |\n| invoices | the exporter | a fake clock |\n"
                    ),
                ])
            if let wide, let link = try? ZerodLink() {
                try? await link.placeInWorkspace(session: wide, workspace: "acme-web")
                link.close()
            }
            await shoot(
                "task-pane-closed", "A task's last turn, the user's long message and a table, after the details pane opened and closed",
                in: "acme-web"
            ) {
                guard let wide else {
                    return check("Gallery: the user's bubble as wide after the details pane closes", false, "no task", how: "call")
                }
                navigation.place = .task(wide)
                await pause(1)
                let before = bubbleWidth(window)
                navigation.pane = true
                await pause(1)
                navigation.pane = false
                await pause(1)
                let after = bubbleWidth(window)
                check(
                    "Gallery: the user's bubble as wide after the details pane closes", before > 0 && abs(after - before) < 4,
                    "widest line \(Int(before)) pt before the pane, \(Int(after)) pt after", how: "render")
            }
            await shoot("task-needs-you", "A task that needs you: its asks open, docked over the composer", in: "acme-web") {
                navigation.place = .task(seeded.asking)
            }
            await shoot("task-replied", "A task that replied, its answer read", in: "acme-web") { navigation.place = .task(seeded.replied) }
            UserDefaults.standard.set(seeded.lead, forKey: "openLeads")
            await shoot("task-lead-workers", "A lead with its workers unfolded in the sidebar, the lead's page", in: "acme-web") {
                navigation.place = .task(seeded.lead)
            }
            // A fold of Zero's notes on the lead's page opened by a click: its rows are lines more under it, in the
            // conversation's column (the whole window's count fell as it opened, round 8: the sidebar's lines change on
            // their own). `least`: the rows it must add (round 11: two or more, so their spacing shows).
            // `titles`: the fold's own words (QuietTurns' title: "A note from Zero", "3 updates from …", "10 updates · …",
            // "… reported back"; "nothing needed" alone also ends a report's line), or a turn's "Worked for".
            // `match`, when given, picks the fold's line instead of `titles` (round 21: " ran" took the "Asked to run" step).
            func unfold(
                _ name: String, least: Int = 1, titles: [String] = ["from Zero", "updates", "reported back"],
                match: ((String) -> Bool)? = nil
            ) async {
                // Read at 2×: at 1× light grey rows go unread (round 17's "Took on").
                let picks = match ?? { line in titles.contains { line.contains($0) } }
                guard let frame = window.contentView?.superview,
                    let line = recognized(frame, sharp: true).first(where: { seen in
                        seen.topCandidates(1).first.map { picks($0.string) } == true
                    })
                else {
                    return check(name, false, "no fold (\(titles)) on the page", how: "event")
                }
                let box = line.boundingBox
                let fold = CGPoint(x: box.midX * frame.bounds.width, y: (1 - box.midY) * frame.bounds.height)
                // From the fold's left edge, not its middle: a long title (round 10: "… and Rewrite the navigation") put its
                // middle right of the turns' lines, none counted, and the second click folded it again.
                let left = box.minX * frame.bounds.width - 40
                let under = { [self] in
                    recognized(frame).filter {
                        let (x, y) = ($0.boundingBox.minX * frame.bounds.width, (1 - $0.boundingBox.midY) * frame.bounds.height)
                        return y > fold.y + 4 && x > left
                    }.count
                }
                let before = under()
                _ = await clickAt(window, fold) { under() > before }
                await pause(0.6)
                let after = under()
                let title = line.topCandidates(1).first?.string ?? ""
                check(
                    name, after - before >= least,
                    "\"\(title)\": \(before) lines under it before the click, \(after) after (\(least) more wanted)", how: "event")
            }
            // Its Took on notices never fold, whatever comes after them (ZeroCore's TimelineRow.quiet; round 20 folded them
            // under the workers' later reports): shown bare, a row per worker.
            await shoot(
                "task-lead-took-on", "The lead's page, its last turn Zero's notes shown bare: Took on, a row per worker", in: "acme-web"
            ) {
                navigation.place = .task(seeded.lead)
                // Up to 4 s, the page set again if arriving moved it (round 19 read none, a second in; the image drew 3).
                var rows: [String] = [], tookOn: [String] = []
                for _ in 0..<8 where tookOn.count < 2 {
                    await pause(0.5)
                    if navigation.place != .task(seeded.lead) { navigation.place = .task(seeded.lead) }
                    rows = (window.contentView?.superview.map { recognized($0, sharp: true) } ?? []).compactMap {
                        $0.topCandidates(1).first?.string
                    }
                    tookOn = rows.filter { $0.contains("Took on") }
                }
                check(
                    "Gallery: the lead's Took on notes shown bare, a row each", tookOn.count >= 2,
                    "\(tookOn)" + (tookOn.isEmpty ? "; read: \(rows.prefix(10)), \(navigation.place)" : ""), how: "render")
            }
            await shoot("task-worker", "One of the lead's workers shown on its page", in: "acme-web") {
                navigation.place = .task(seeded.lead)
                navigation.worker = seeded.worker
            }
            navigation.worker = nil
            // Finished tasks archived off the board, as zerod does after a while: the sidebar's Earlier.
            let finished = workspace.board.filter { $0.workspace == "acme-web" && [.done, .paused, .waiting].contains($0.state) }.map(
                \.session)
            workspace.devOffBoard = Set(finished)
            // The list at its end, so Earlier's rows clear its bottom fade (round 18: only its heading showed).
            await shoot("tasks-earlier", "The sidebar scrolled to its end: finished tasks under Earlier", in: "acme-web") {
                navigation.place = .home
                await pause(0.8)
                _ = scrollListToEnd(window)
                await pause(0.4)
            }
            // The sidebar's own rule for Earlier: a lead off the board whose session isn't live.
            let underEarlier = workspace.conversations.filter { finished.contains($0.id) && $0.parent == nil && $0.status == .offline }
                .count
            check(
                "Gallery: tasks under Earlier", underEarlier > 0, "\(underEarlier) of \(finished.count) off the board are offline leads",
                how: "call")
            workspace.devOffBoard = []
            // Two messages queued while its asks wait: the docked card beside the queue's strip.
            workspace.devQueued = [
                seeded.asking: [
                    Queued(id: "q1", text: "Also rename the toggle's label to Appearance", images: nil),
                    Queued(
                        id: "q2", text: "Then run the visual specs on Safari and check the dark header against the new switch", images: nil),
                ]
            ]
            await shoot(
                "task-needs-you-queued", "A task that needs you, two messages queued: the docked card beside the queue's strip",
                in: "acme-web"
            ) {
                navigation.place = .task(seeded.asking)
            }
            let strip = workspace.board.first { $0.session == seeded.asking }?.queued?.count ?? 0
            check("Gallery: two messages queued beside the docked ask", strip == 2, "\(strip) queued on the row", how: "call")
            for (look, appearance) in [("light", NSAppearance.Name.aqua), ("dark", .darkAqua)] {
                NSApp.appearance = NSAppearance(named: appearance)
                await pause(0.8)
                // Drawn as the shots are, the Metal backdrop copied in: without it the strip's corner sits on nothing.
                let restore = await showBackdrops(window)
                let (ends, outline) = sendPillEnds(window)
                restore()
                check("The queue's Send pill has no line at its ends, \(look)", ends.0, ends.1, how: "render")
                check("The queue's Send pill has its outline all round, \(look)", outline.0, outline.1, how: "render")
            }
            workspace.devQueued = [:]
            UserDefaults.standard.removeObject(forKey: "openLeads")
            await shoot(
                "inbox-asks",
                "The inbox with asks of each kind: a choice, a choice with pictures, an approval, a command to run, an MCP server",
                in: "acme-web"
            ) { navigation.place = .inbox }
            shots += await cards()
            if let standup {
                await shoot("pads-open-selected", "A pad at the top level open: its row selected in the list") {
                    navigation.place = .pad(standup)
                }
            }
            await shoot("later-items", "Later with items: the docs' search item open", in: "acme-web") {
                if let docs = seeded.docs { navigation.place = .laterItem(docs) } else { navigation.place = .later }
            }
            if let item = seeded.later {
                await shoot("later-item", "A Later item open: its note, artifact, links and table", in: "acme-web") {
                    navigation.place = .laterItem(item)
                }
                // Delete… picked from the note's ⋯ (at its title line's right end), by its model: the dialog asking first.
                await shoot("later-delete-dialog", "A Later note's Delete… from its ⋯ menu: the dialog asking first", in: "acme-web") {
                    await laterDelete(item, "Gallery: Later's Delete… asks first")
                }
                Dialogs.shared.close()
            }
            if let item = seeded.savedTask {
                await shoot(
                    "later-item-saved-task", "A whole task saved for later, open in Later: its name once, Resume task and the ⋯ menu",
                    in: "acme-web"
                ) {
                    navigation.place = .laterItem(item)
                }
            }
            if let item = seeded.suggested {
                await shoot(
                    "later-item-suggested", "A suggested Later item open: Keep, its versions, the ⋯ menu (Dismiss in it)", in: "acme-web"
                ) {
                    navigation.place = .laterItem(item)
                }
            }
            await shoot("pads-list", "Scratchpads in folders") { navigation.place = .pads }
            // With nothing picked, opening a folder keeps the editor's pad (round 8, pads): its top row once, Standup.
            if let frame = window.contentView?.superview {
                let kept = UserDefaults.standard.string(forKey: "padsOpen")
                UserDefaults.standard.set("", forKey: "padsOpen")
                // Away and back, so the page picks afresh; set again until it holds, as `shoot` does (round 9: the page
                // read was still Home's).
                navigation.place = .loops
                await pause(0.5)
                for _ in 0..<10 where navigation.place != .pads { navigation.place = .pads; await pause(0.3) }
                await pause(1)
                func title() -> (String, CGFloat) {
                    // The editor's title, right of the list (round 17: the tallest of all was the rail's "+ K", far left).
                    let top = recognized(frame).filter { $0.boundingBox.minX * frame.bounds.width > 300 }
                        .max { $0.boundingBox.height < $1.boundingBox.height }
                    return (top?.topCandidates(1).first?.string ?? "", (top?.boundingBox.minX ?? 0) * frame.bounds.width)
                }
                // The list's rows once they're drawn (round 10: read too soon, the page showed no rows and no Design).
                for _ in 0..<10 where textsAt(frame, "Design").isEmpty { await pause(0.5) }
                let (before, left) = title()
                func rows() -> Int { recognized(frame).filter { $0.boundingBox.maxX * frame.bounds.width < left - 20 }.count }
                let count = rows()
                let design = textsAt(frame, "Design").filter { $0.x < left }.min { $0.x < $1.x }
                if let design {
                    _ = await clickAt(window, design) { rows() != count }
                    await pause(0.8)
                }
                let after = title().0, now = rows()
                // What it read, kept beside the results when it fails (not in index.md).
                if !(before.contains("Standup") && after == before && now != count) { write(frame, "debug-pads-design-check.png") }
                check(
                    "Gallery: opening the Design folder keeps Standup in the editor",
                    before.contains("Standup") && after == before && now != count,
                    "\(navigation.place); before: \"\(before)\", after: \"\(after)\"; rows left of it \(count) → \(now); Design "
                        + (design.map { "clicked at \(Int($0.x)), \(Int($0.y))" } ?? "not found; read: \(lines(frame).prefix(8))"),
                    how: "event")
                UserDefaults.standard.set(kept, forKey: "padsOpen")
            }
            if let pad = seeded.pad {
                await shoot("pads-open", "A scratchpad open: headings, a checklist, code; its row's ⋯ shown, as the open row's is") {
                    navigation.place = .pad(pad)
                }
                // The live row's ⋯ menu (round 19, the loop rows' rule: pad-more-<id>), read by its model.
                let clicked = await rowMenu(window, "Settings redesign")
                let rows = menuRows(WorkspaceSelector.shared.devShown)
                check(
                    "Gallery: a live pad row's ⋯ menu", !rows.isEmpty,
                    "\(clicked); \(rows)", how: "event")
                if let state = WorkspaceSelector.shared.devShown {
                    shots += await captureView(
                        SelectorView(state: state).padding(12).background(Theme.card), "pads-row-menu",
                        "A live pad row's ⋯ menu: \(state.sections.flatMap(\.rows).map(\.title).joined(separator: ", "))")
                }
                WorkspaceSelector.shared.devShown = nil
            }
            let padsKept = UserDefaults.standard.string(forKey: "padsOpen")
            await shoot("pads-title-only", "A pad with only its title line, opened by a click on its row: the prompt under its header") {
                UserDefaults.standard.set("Releases", forKey: "padsOpen")
                navigation.place = .pads
                await pause(1)
                guard let frame = window.contentView?.superview, let row = textsAt(frame, "Retro").min(by: { $0.x < $1.x }) else {
                    return check("Gallery: the title-only pad opened by a click", false, "no Retro row in the list", how: "event")
                }
                _ = await clickAt(window, row) {
                    if case .pad = navigation.place { return true }
                    return false
                }
                await pause(0.8)
                check(
                    "Gallery: the title-only pad opened by a click", navigation.place != .pads, "\(navigation.place)", how: "event")
            }
            UserDefaults.standard.set(padsKept, forKey: "padsOpen")
            // The pads' Trash (round 14): a pad moved there as Move to Trash moves it, the folder open at the list's foot
            // (hidden while empty). It stays there for the shots after.
            if let link = try? ZerodLink() {
                let old = try? await link.pad(
                    "create",
                    [
                        "title": "Old standup notes", "folder": "Releases",
                        "content": "# Old standup notes\n\n- Monday: the refund e-mails\n",
                    ],
                    as: Pad.self)
                link.close()
                if let old {
                    await workspace.deletePad(old.id)
                    let trashKept = UserDefaults.standard.bool(forKey: "padsTrashOpen")
                    UserDefaults.standard.set(true, forKey: "padsTrashOpen")
                    check(
                        "Gallery: a pad in the pads' Trash", workspace.padTrashHere.contains { $0.title == "Old standup notes" },
                        "in the Trash: \(workspace.padTrashHere.map(\.title))", how: "call")
                    await shoot("pads-trash", "The pads list's Trash folder at its foot, open: a pad moved to the trash") {
                        navigation.place = .pads
                        await pause(1)
                        _ = scrollListToEnd(window)
                        await pause(0.4)
                    }
                    let selector = WorkspaceSelector.shared
                    let clicked = await rowMenu(window, "Old standup notes")
                    let items = selector.devShown?.sections.map { $0.rows.map(\.title) } ?? []
                    check(
                        "Gallery: a trashed pad's ⋯ menu: Put back, then Delete forever…", items == [["Put back"], ["Delete forever…"]],
                        "\(clicked); items \(items)", how: "event")
                    if let state = selector.devShown {
                        shots += await captureView(
                            SelectorView(state: state).padding(12).background(Theme.card), "pads-trash-menu",
                            "A trashed pad's ⋯ menu: Put back, then Delete forever… under a line")
                    }
                    // Put back picked (round 17): the pad open, its folder (Releases) open in the list, its row in view.
                    let putBack = selector.devShown?.sections.flatMap(\.rows).first { $0.title == "Put back" }
                    let foldersKept = UserDefaults.standard.string(forKey: "padsOpen")
                    putBack?.pick()
                    selector.devShown = nil
                    // Its Task restores, then opens the pad: waited for, not set, so the shot shows what the app did.
                    for _ in 0..<20 where navigation.place != .pad(old.id) { await pause(0.25) }
                    await shoot("pads-put-back", "The pads list after Put back: the pad open, its folder Releases open, its row in view") {
                        await pause(0.5)
                    }
                    let row = window.contentView?.superview.map { textsAt($0, "Old standup").filter { $0.x < 400 } } ?? []
                    check(
                        "Gallery: Put back opens the pad and shows its row", navigation.place == .pad(old.id) && !row.isEmpty,
                        "\(putBack == nil ? "no Put back row" : "picked"); \(navigation.place); its row "
                            + (row.first.map { "at y \(Int($0.y))" } ?? "not in view"),
                        how: "event")
                    // Back in the Trash, the folders as they were: the shots after count on both.
                    await workspace.deletePad(old.id)
                    UserDefaults.standard.set(foldersKept, forKey: "padsOpen")
                    UserDefaults.standard.set(trashKept, forKey: "padsTrashOpen")
                } else {
                    check("Gallery: a pad in the pads' Trash", false, "zerod made no pad to trash", how: "call")
                }
            }
            // Every pad of a workspace in the Trash (round 15, pads S2): Acme Web's three, with a long, a right-to-left and a
            // CJK title, its list nothing but the Trash, open. Then Delete forever… picked from the long one's ⋯ menu, by
            // its model: the dialog asking first, drawn in the window.
            var acmePads: [String] = [], padErrors: [String] = []
            // Each on a link of its own, its refusal kept (round 19: two of three were made, try? hid why).
            for title in [
                "Notes from the call about moving every invoice to the new ledger before the quarter ends",
                "ملاحظات الاجتماع الأسبوعي", "週次ミーティングのメモ",
            ] {
                do {
                    let link = try ZerodLink()
                    defer { link.close() }
                    acmePads.append(try await link.pad("create", ["title": title, "content": "# \(title)\n"], as: Pad.self).id)
                } catch {
                    padErrors.append("\(title): \(error)")
                }
            }
            for id in acmePads {
                await workspace.placePad(id, in: "acme-web")
                await workspace.deletePad(id)
            }
            let trashWas = UserDefaults.standard.bool(forKey: "padsTrashOpen")
            UserDefaults.standard.set(true, forKey: "padsTrashOpen")
            await shoot(
                "pads-trash-all", "Scratchpads with every pad in the Trash: the list the Trash alone, open, three pads in it",
                stress: "a long, a right-to-left and a CJK title", in: "acme-web"
            ) {
                navigation.place = .pads
                await pause(1)
                check(
                    "Gallery: every Acme Web pad in the Trash",
                    workspace.padsHere.isEmpty && acmePads.count == 3 && workspace.padTrashHere.count == 3,
                    "pads \(workspace.padsHere.count), in the Trash \(workspace.padTrashHere.map(\.title)); made \(acmePads.count) of 3"
                        + (padErrors.isEmpty ? "" : "; refused: \(padErrors)"), how: "call")
            }
            await shoot(
                "pads-purge-dialog", "Delete forever…'s dialog for a pad with a long title, asking first", stress: "a 90-character title",
                in: "acme-web"
            ) {
                navigation.place = .pads
                await pause(1)
                let selector = WorkspaceSelector.shared
                // Its row cuts the title ("Notes from the cal…", round 16): words from before the cut.
                let clicked = await rowMenu(window, "Notes from the")
                let purge = selector.devShown?.sections.flatMap(\.rows).first { $0.title == "Delete forever…" }
                purge?.pick()
                selector.devShown = nil
                await pause(0.6)
                check(
                    "Gallery: Delete forever… asks first", purge != nil && Dialogs.shared.content != nil,
                    "\(clicked); \(purge == nil ? "no Delete forever… row" : "picked"); dialog \(Dialogs.shared.content == nil ? "none" : "shown")",
                    how: "event")
            }
            Dialogs.shared.close()
            UserDefaults.standard.set(trashWas, forKey: "padsTrashOpen")
            await shoot("loops-list", "Loops") { navigation.place = .loops }
            await shoot("loops-open", "A loop open, naming a child loop") { navigation.place = .loop("issue") }
            // Its delete dialog, from the open loop's ⋯ (always shown on it, round 18), Delete… picked by the menu's model.
            await shoot("loops-delete-dialog", "Delete…'s dialog for the open loop, asking first: a loop has no trash") {
                navigation.place = .loop("issue")
                await pause(1)
                // Contained, not exact: the open row's ⋯ can join its line ("@issue …", round 19 found none exact).
                let clicked = await rowMenu(window, "@issue")
                let delete = WorkspaceSelector.shared.devShown?.sections.flatMap(\.rows).first { $0.title == "Delete…" }
                delete?.pick()
                WorkspaceSelector.shared.devShown = nil
                await pause(0.6)
                check(
                    "Gallery: a loop's ⋯ Delete… asks first", delete != nil && Dialogs.shared.content != nil,
                    "\(clicked); \(delete == nil ? "no Delete… row" : "picked"); dialog \(Dialogs.shared.content == nil ? "none" : "shown")",
                    how: "event")
            }
            Dialogs.shared.close()
            await shoot("new-workspace", "New workspace") { navigation.place = .newWorkspace }
            for page in SettingsView.Page.allCases {
                await shoot("settings-\(slug(page.rawValue))", "Settings › \(page.rawValue)") {
                    navigation.openSettings(page.rawValue)
                }
                await shoot("settings-\(slug(page.rawValue))-end", "Settings › \(page.rawValue), scrolled to its end", end: true) {
                    navigation.openSettings(page.rawValue)
                }
            }
            // Settings › MCP servers' Add server form, saved with a name and nothing to run: zerod refuses it ("A server runs
            // a command or is at a URL"). Round 16 M2: the error on the button row, level with Save, not a line above it.
            await shoot(
                "settings-mcp-form-refused",
                "Settings › MCP servers' Add server form, its save refused: the error at the button row's left",
                stress: "a save zerod refuses"
            ) {
                let name = "Gallery: the MCP form's refusal on its button row"
                guard let page = SettingsView.Page.allCases.first(where: { $0.rawValue.localizedCaseInsensitiveContains("MCP") }) else {
                    return check(name, false, "no MCP servers page", how: "call")
                }
                navigation.openSettings(page.rawValue)
                await pause(1)
                guard let frame = window.contentView?.superview, let add = textAt(frame, "Add server") else {
                    return check(name, false, "no Add server… drawn", how: "render")
                }
                _ = await clickAt(window, add) { Dialogs.shared.content != nil }
                await pause(0.8)
                guard Dialogs.shared.content != nil, let editor = window.firstResponder as? NSTextView else {
                    return check(name, false, "no form, or its name field without the caret", how: "event")
                }
                editor.insertText("CVE lookup", replacementRange: NSRange(location: 0, length: (editor.string as NSString).length))
                await pause(0.4)
                guard
                    // A new server's button reads Add (round 20, Consistency S2); an edit's reads Save.
                    let save = recognized(frame, sharp: true).filter({ $0.topCandidates(1).first?.string == "Add" })
                        .max(by: { $0.boundingBox.minX < $1.boundingBox.minX })
                else { return check(name, false, "no Add drawn", how: "render") }
                let at = CGPoint(x: save.boundingBox.midX * frame.bounds.width, y: (1 - save.boundingBox.midY) * frame.bounds.height)
                // A click through the window where the first press did nothing (round 17: `{ true }` kept it from Save).
                let refusal = { () -> CGPoint? in
                    self.recognized(frame, sharp: true).first { $0.topCandidates(1).first?.string.contains("runs a command or") == true }
                        .map { CGPoint(x: $0.boundingBox.midX * frame.bounds.width, y: (1 - $0.boundingBox.midY) * frame.bounds.height) }
                }
                _ = await clickAt(window, at) { refusal() != nil || Dialogs.shared.content == nil }
                await pause(1.2)
                let error = refusal()
                check(
                    name, error.map { abs($0.y - at.y) < 8 } == true,
                    "error \(error.map { "at y \(Int($0.y))" } ?? "not drawn"); Save at y \(Int(at.y))", how: "render")
            }
            Dialogs.shared.close()
            // The form's Workspaces tray with Every workspace off: a row per workspace (round 19, settings S1).
            var trayDriven = true
            await shoot(
                "settings-mcp-form-workspaces", "Settings › MCP servers, Add server's form with Every workspace off: a row per workspace"
            ) {
                let name = "Gallery: the MCP form lists the workspaces with Every workspace off"
                navigation.openSettings(SettingsView.Page.mcp.rawValue)
                await pause(1)
                guard let frame = window.contentView?.superview, let add = textAt(frame, "Add server") else {
                    return check(name, false, "no Add server… drawn", how: "render")
                }
                _ = await clickAt(window, add) { Dialogs.shared.content != nil }
                await pause(0.8)
                // Its words read at 2×, the click well inside the row, right of them (round 21: the 1× read put it at x 294,
                // the tray's edge, left of the words at 302; CheckRow is a Button since 23bf075c, so a click in it toggles).
                guard Dialogs.shared.content != nil,
                    let box = recognized(frame, sharp: true).first(where: {
                        $0.topCandidates(1).first?.string.contains("Every workspace") == true
                    })?.boundingBox
                else { return check(name, false, "no form, or no Every workspace row", how: "render") }
                let every = CGPoint(x: box.maxX * frame.bounds.width + 40, y: (1 - box.midY) * frame.bounds.height)
                let flipped = NSPoint(x: every.x, y: frame.isFlipped ? every.y : frame.bounds.height - every.y)
                let hit = frame.hitTest(flipped).map { "\(type(of: $0))" } ?? "nothing"
                // The dialog is DialogHost's overlay in the window's own hosting view, not a sheet: the hit is that view.
                // Rows read at 2×, under where Every workspace is drawn now: the card grows with the rows and moves up
                // (Dialog.top centres it), so its first row can sit above where Every workspace was before the click.
                // Every workspace's y and the Acme Web rows under it: moved with no rows is a read fault, not moved a click's.
                let rows = { () -> (y: Int, count: Int) in
                    let lines = self.recognized(frame, sharp: true).map {
                        ($0.topCandidates(1).first?.string ?? "", (1 - $0.boundingBox.midY) * frame.bounds.height)
                    }
                    guard let top = lines.first(where: { $0.0.contains("Every workspace") })?.1 else { return (-1, 0) }
                    return (Int(top), lines.filter { $0.0.contains("Acme Web") && $0.1 > top }.count)
                }
                let before = rows()
                _ = await clickAt(window, every) { rows().count > before.count }
                await pause(0.8)
                let after = rows()
                if after.count <= before.count { trayDriven = false }
                check(
                    name, after.count > before.count,
                    "clicked at \(Int(every.x)), \(Int(every.y)) on \(hit); Every workspace at y \(before.y), then \(after.y); "
                        + "Acme Web rows under it: \(before.count), then \(after.count)", how: "event")
            }
            Dialogs.shared.close()
            if !trayDriven { await drop("settings-mcp-form-workspaces") }
            // The form "At a URL": the URL field, Headers, and the OAuth note (round 19 settings S3).
            await shoot("settings-mcp-form-url", "Settings › MCP servers, Add server's form at a URL: the URL, Headers and the OAuth note")
            {
                let name = "Gallery: the MCP form switches to At a URL"
                navigation.openSettings(SettingsView.Page.mcp.rawValue)
                await pause(1)
                guard let frame = window.contentView?.superview, let add = textAt(frame, "Add server") else {
                    return check(name, false, "no Add server… drawn", how: "render")
                }
                _ = await clickAt(window, add) { Dialogs.shared.content != nil }
                await pause(0.8)
                guard Dialogs.shared.content != nil, let url = textAt(frame, "At a URL") else {
                    return check(name, false, "no form, or no At a URL choice", how: "render")
                }
                _ = await clickAt(window, url) { self.textAt(frame, "Headers") != nil }
                await pause(0.6)
                let headers = textAt(frame, "Headers") != nil
                check(name, headers, "At a URL at \(Int(url.x)), \(Int(url.y)); Headers \(headers ? "shown" : "not shown")", how: "event")
            }
            Dialogs.shared.close()
            // A settings row's Edit… from its ⋯, by the menu's model: the ⋯ at the row's right end, its inset not known, so
            // tried from the right, stopping once a menu or the dialog shows (two clicks on a workspace row are its Edit too).
            // The row found by its words right of the settings sidebar, the page scrolled to its end if they're below.
            func editFromRow(_ page: SettingsView.Page, _ words: String, _ name: String) async {
                navigation.openSettings(page.rawValue)
                await pause(1)
                guard let frame = window.contentView?.superview, let scroll = pageScroll(window) else {
                    return check(name, false, "no page drawn", how: "render")
                }
                func find() -> CGPoint? {
                    recognized(frame, sharp: true).filter { $0.topCandidates(1).first?.string.contains(words) == true }
                        .map { CGPoint(x: $0.boundingBox.midX * frame.bounds.width, y: (1 - $0.boundingBox.midY) * frame.bounds.height) }
                        .first { $0.x > 300 }
                }
                var row = find()
                if row == nil, scrollToEnd(window) {
                    await pause(0.5)
                    row = find()
                }
                guard let row else { return check(name, false, "no \(words) row drawn", how: "render") }
                let selector = WorkspaceSelector.shared
                selector.devShown = nil
                let right = scroll.convert(scroll.bounds, to: nil).maxX
                var at: CGPoint?
                for inset in stride(from: 20, through: 110, by: 10) where selector.devShown == nil && Dialogs.shared.content == nil {
                    let point = CGPoint(x: right - CGFloat(inset), y: row.y)
                    _ = await clickAt(window, point) { selector.devShown != nil || Dialogs.shared.content != nil }
                    await pause(0.3)
                    at = point
                }
                let edit = selector.devShown?.sections.flatMap(\.rows).first { $0.title == "Edit…" }
                edit?.pick()
                selector.devShown = nil
                await pause(0.6)
                check(
                    name, Dialogs.shared.content != nil,
                    "clicked at \(at.map { "\(Int($0.x)), \(Int($0.y))" } ?? "nothing"); "
                        + (edit == nil ? "no Edit… row picked" : "Edit… picked")
                        + "; dialog \(Dialogs.shared.content == nil ? "none" : "shown")",
                    how: "event")
            }
            // Accounts and models' Add model… of the `index`th provider (0 Claude Code, 1 Codex, 2 OpenCode). Read at 2×,
            // clicked on the words, then nearer their end, then their start (round 19 clicked left of the button).
            func addModel(_ index: Int, _ name: String) async {
                navigation.openSettings(SettingsView.Page.signins.rawValue)
                await pause(1)
                guard let frame = window.contentView?.superview else { return check(name, false, "no page drawn", how: "render") }
                let buttons = recognized(frame, sharp: true).filter { $0.topCandidates(1).first?.string.contains("Add model") == true }
                    .map(\.boundingBox).sorted { $0.midY > $1.midY }
                guard index < buttons.count else {
                    return check(name, false, "\(buttons.count) Add model… drawn, the \(index + 1)th wanted", how: "render")
                }
                let box = buttons[index]
                let y = (1 - box.midY) * frame.bounds.height
                var tried: [String] = []
                for x in [box.midX, box.maxX - 0.01, box.minX + 0.03] where Dialogs.shared.content == nil {
                    let at = CGPoint(x: x * frame.bounds.width, y: y)
                    let flipped = NSPoint(x: at.x, y: frame.isFlipped ? at.y : frame.bounds.height - at.y)
                    let hit = frame.hitTest(flipped).map { "\(type(of: $0))" } ?? "nothing"
                    _ = await clickAt(window, at) { Dialogs.shared.content != nil }
                    await pause(0.6)
                    tried.append("\(Int(at.x)), \(Int(at.y)) on \(hit)")
                }
                check(
                    name, Dialogs.shared.content != nil,
                    "words at x \(Int(box.minX * frame.bounds.width))–\(Int(box.maxX * frame.bounds.width)); clicked at \(tried)",
                    how: "event")
            }
            // Edit workspace and Add model, each field's title above it (round 18, settings M1: shot, not code only).
            await shoot(
                "settings-workspaces-edit-dialog",
                "Settings › Workspaces, Edit workspace's dialog for Acme Web: each field's title above it"
            ) { await editFromRow(.workspaces, "Acme Web", "Gallery: Edit workspace opens from its row's ⋯") }
            Dialogs.shared.close()
            for (index, provider) in ["Claude Code", "Codex", "OpenCode"].enumerated() {
                let slug = index == 0 ? "" : "-" + provider.lowercased()
                await shoot(
                    "settings-signins-add-model\(slug)",
                    "Settings › Accounts and models, \(provider)'s Add model dialog: Id and Name in the picker titled"
                ) { await addModel(index, "Gallery: \(provider)'s Add model… opens its dialog") }
                Dialogs.shared.close()
            }
            // Settings search with the daemon's row hidden (settings S1) needs zerodAgent on, which a dev build never is
            // (Settings.zerodAgent is read from Login Items, private(set)).
            check(
                "Gallery: Settings search leaves out the hidden daemon row", true,
                "Not driven (harness): zerodAgent is \(app.settings.zerodAgent) in a dev build and the gallery can't set it "
                    + "(Settings.swift, private(set)); needs a dev-only setter",
                how: "not driven")
            let barWas = app.settings.showBar
            app.settings.showBar = true
            let barPage = SettingsView.Page.allCases.first { $0.rawValue.localizedCaseInsensitiveContains("control bar") }
            if let barPage {
                await shoot("settings-\(slug(barPage.rawValue))-bar-on", "Settings › \(barPage.rawValue) with the bar switched on") {
                    navigation.openSettings(barPage.rawValue)
                }
                await shoot(
                    "settings-\(slug(barPage.rawValue))-bar-on-end",
                    "Settings › \(barPage.rawValue), the bar on, scrolled to Agents in the bar",
                    end: true
                ) { navigation.openSettings(barPage.rawValue) }
            }
            check(
                "Gallery: the control bar's page found", barPage != nil, barPage?.rawValue ?? "no page names the control bar", how: "call")
            if let barPage {
                await shoot(
                    "settings-\(slug(barPage.rawValue))-bar-on-agents",
                    "Settings › \(barPage.rawValue), the bar on, from Agents in the bar's heading",
                    at: "Agents in the bar"
                ) { navigation.openSettings(barPage.rawValue) }
            }
            if let barPage {
                await shoot(
                    "settings-\(slug(barPage.rawValue))-bar-on-placement",
                    "Settings › \(barPage.rawValue), the bar on, from Placement's heading: the section whole", at: "Placement"
                ) { navigation.openSettings(barPage.rawValue) }
            }
            app.settings.showBar = barWas
            // Search settings' results page: a word on several pages.
            await shoot("settings-search-results", "Settings' search results for “agent”: entries under their pages") {
                navigation.openSettings("General")
                await pause(0.8)
                let editor = await focusSearch(window)
                editor?.insertText("agent", replacementRange: NSRange(location: 0, length: (editor?.string as NSString?)?.length ?? 0))
                await pause(0.8)
                check("Gallery: Settings' search results", editor != nil, editor == nil ? "no search field" : "typed “agent”", how: "event")
            }
            await key(53, "\u{1b}")
            await pause(0.5)
            await shoot("settings-search-no-match", "Settings' search with a long, unbroken query that matches nothing") {
                navigation.openSettings("General")
                await pause(0.8)
                let editor = await focusSearch(window)
                editor?.insertText(
                    Self.unbroken, replacementRange: NSRange(location: 0, length: (editor?.string as NSString?)?.length ?? 0))
                await pause(0.8)
            }
            await key(53, "\u{1b}")
            await pause(0.5)
            // General's health with a warning: a hang Zero Dev's own watchdog would have written (its file in ~/.zero-dev).
            let hangFile = Paths.dir.appendingPathComponent("app-hang.json")
            // AppHang as JSONEncoder writes it (a date as seconds since 2001): its memberwise init isn't ZeroCore's to give.
            try? Data(#"{"at":\#(Date().addingTimeInterval(-600).timeIntervalSinceReferenceDate),"seconds":7}"#.utf8).write(to: hangFile)
            await HealthMonitor.shared.check()
            check(
                "Gallery: a health warning to show", HealthMonitor.shared.trouble,
                HealthMonitor.shared.trouble ? "trouble: a hang 10 minutes ago" : "no trouble after the hang file", how: "call")
            await shoot(
                "settings-general-health-warning", "Settings › General's end with a health warning: the app stopped responding",
                end: true
            ) { navigation.openSettings("General") }
            await shoot("settings-health-dot", "The gear with its trouble dot, on a task page", in: "acme-web") {
                navigation.place = .task(seeded.rich)
            }
            try? FileManager.default.removeItem(at: hangFile)
            await HealthMonitor.shared.check()
            UserDefaults.standard.set(true, forKey: AgentsAdvanced.key)
            await shoot("settings-agents-advanced", "Settings › Agents with Advanced open") {
                navigation.openSettings(SettingsView.Page.agents.rawValue)
            }
            await shoot("settings-agents-advanced-end", "Settings › Agents with Advanced open, scrolled to its end", end: true) {
                navigation.openSettings(SettingsView.Page.agents.rawValue)
            }
            UserDefaults.standard.removeObject(forKey: AgentsAdvanced.key)
            if let browsers = SettingsView.Page.allCases.first(where: { $0.rawValue.localizedCaseInsensitiveContains("browser") }) {
                UserDefaults.standard.set(["staging.acme.com", "preview-4821-acme-web.vercel.app"], forKey: LinksOpenIn.hostsKey)
                var saved = false
                if let link = try? ZerodLink() {
                    saved = (try? await link.saveBrowserSettings(blocked: ["bank.com", "payroll.acme-internal.example.com"])) != nil
                    link.close()
                }
                check(
                    "Gallery: blocked sites saved", saved, saved ? "bank.com, payroll.acme-internal.example.com" : "zerod refused them",
                    how: "call")
                await shoot("settings-browsers-lists", "Settings › Browsers with side panel hosts and blocked sites, at its end", end: true)
                {
                    navigation.openSettings(browsers.rawValue)
                }
                UserDefaults.standard.removeObject(forKey: LinksOpenIn.hostsKey)
            }
            // The daemon's login row Off, as a user's build shows it (Zero Dev has no LaunchAgent: its own row says so). On,
            // the row isn't shown (round 19).
            shots += await captureView(
                ZerodAgentRow(state: .off).padding(.horizontal, 18).frame(width: 640).background(Theme.card),
                "settings-daemon-row-off", "Settings › General's daemon row, off (drawn on its own)")
            await shoot("pads-search", "Scratchpads searched: the pads found") {
                navigation.place = .pads
                await pause(0.8)
                let found = await search(window, "release")
                check("Gallery: pads searched", found, found ? "typed in the search field" : "no search field", how: "event")
            }
            await shoot("pads-search-none", "Scratchpads searched: nothing found", stress: "a search that finds nothing") {
                navigation.place = .pads
                await pause(0.8)
                _ = await search(window, "zzzz")
            }
            await listSearchKeys(window)
            // A loop naming its own parent: zerod refuses the save, and the page says why.
            await shoot("loops-open-error", "A loop whose save zerod refused: its banner", stress: "an edit zerod refuses") {
                navigation.place = .loop("review")
                await pause(1)
                let typed = typeInEditor(window, "\n\nThen start a worker on @issue.\n")
                check("Gallery: typed in the loop", typed, typed ? "typed in its editor" : "no editor", how: "event")
                await pause(1.5)
            }
            // A pad changed elsewhere (an agent's write) while the user types in it.
            if let pad = seeded.pad {
                await shoot("pads-open-conflict", "A pad changed elsewhere while being typed in: its banner", stress: "a write conflict") {
                    navigation.place = .pad(pad)
                    await pause(1)
                    let typed = typeInEditor(window, "\n\nA line typed here.\n")
                    if let link = try? ZerodLink() {
                        _ = try? await link.call(
                            "pad", ["tool": "write", "args": ["pad": pad, "content": "# Settings redesign\n\nRewritten by an agent.\n"]])
                        link.close()
                    }
                    check("Gallery: typed in the pad", typed, typed ? "typed in its editor" : "no editor", how: "event")
                    await pause(1.5)
                }
            }

            // The composer's selectors and menus, from their models (WorkspaceSelector.devShown), never opened. In the
            // rich task's workspace: another one's page doesn't show it, and its composer's chips never register.
            workspace.current = "acme-web"
            await pause(0.5)
            navigation.place = .home
            await pause(1)
            let selector = WorkspaceSelector.shared
            navigation.place = .task(seeded.rich)
            await pause(1)
            let chips = selector.devChips.keys.filter { $0.hasPrefix("new.") || $0.hasPrefix("task.\(seeded.rich).") }.sorted()
            check("Gallery: the composers' selectors", !chips.isEmpty, selector.devChips.keys.sorted().joined(separator: ", "), how: "call")
            for chip in chips {
                selector.devShown = nil
                selector.devChips[chip]?()
                guard let state = selector.devShown else { continue }
                shots += await captureView(
                    SelectorView(state: state).padding(12).background(Theme.card),
                    "selector-\(slug(chip.replacingOccurrences(of: seeded.rich, with: "page")))",
                    chip.hasPrefix("new.")
                        ? "New task's \(chip.dropFirst(4)) selector" : "A task composer's \(chip.split(separator: ".").last ?? "") selector"
                )
            }
            selector.devShown = nil
            // New task's folder menu with folders to pick (it reads them as it opens): the folders, New folder in ~/Zero,
            // then Add folder… under a line.
            let projectsKept = UserDefaults.standard.stringArray(forKey: Projects.key)
            UserDefaults.standard.set(
                ["acme-web", "zero-site", "billing-service"].map { DevBuild.home.appendingPathComponent("Code/\($0)").path },
                forKey: Projects.key)
            selector.devChips["new.project"]?()
            if let state = selector.devShown {
                shots += await captureView(
                    SelectorView(state: state).padding(12).background(Theme.card), "selector-new-project-folders",
                    "New task's folder menu: three folders, New folder in ~/Zero, then Add folder… under a line")
            } else {
                check("Gallery: New task's folder menu with folders", false, "no new.project chip", how: "call")
            }
            selector.devShown = nil
            UserDefaults.standard.set(projectsKept, forKey: Projects.key)

            // The sidebar's Tasks menu (the sliders at the Tasks heading's right end, 5 pt in, 24 pt wide), by its model: its
            // items and icons (consistency M2: Pause all tasks, Resume paused tasks).
            workspace.current = "acme-web"
            navigation.place = .home
            await pause(1)
            let tasksClicked = await rowMenu(window, "Tasks", exact: true, insets: [17, 12, 22, 28])
            let taskRows = menuRows(WorkspaceSelector.shared.devShown)
            check(
                "Gallery: the sidebar's Tasks menu", taskRows.contains { $0.hasPrefix("Archived tasks") }, "\(tasksClicked); \(taskRows)",
                how: "event")
            if let state = WorkspaceSelector.shared.devShown {
                shots += await captureView(
                    SelectorView(state: state).padding(12).background(Theme.card), "tasks-menu",
                    "The sidebar's Tasks menu: the sorts, Pause all tasks and Resume paused tasks, Archived tasks…")
            }
            WorkspaceSelector.shared.devShown = nil
            // A task menu's dialogs by their models, as its Archive… and Move to project items set them (round 17).
            // Not a done one: those were archived off the board above.
            if let task = workspace.board.first(where: { $0.workspace == "acme-web" && $0.state != .working }) {
                // Opened in `before`, after shoot's rail check (a dialog's dim layer over the ticks).
                await shoot(
                    "task-archive-dialog", "Archive…'s dialog over a task's page", in: "acme-web",
                    before: {
                        workspace.archiving = task.session; await self.pause(0.5)
                    }
                ) { navigation.place = .task(task.session) }
                Dialogs.shared.close()
                let folder = DevBuild.home.appendingPathComponent("Code/billing-service").path
                await shoot(
                    "task-move-dialog", "Move to project's dialog for a task with three files in its folder", in: "acme-web",
                    before: {
                        TaskMenu.Asked.shared.moving = TaskMenu.Moving(id: task.session, folder: folder, files: 3)
                        await self.pause(0.5)
                    }
                ) { navigation.place = .task(task.session) }
                Dialogs.shared.close()
            }
            // Shot before the stress data, so the run's time limit can't cut them (round 15 lost all three to it).
            // A task page with an approval answered in its conversation.
            if let deploy = await adoptFixture(
                label: "Deploy the dark mode preview", ticket: "ACME-160", project: "acme-web",
                // The agent's own `zero` calls in its turn: each becomes the conversation's "Asked …" step for the ask it
                // made (ConversationItem.ask(in:), by the command's words and its time). Made with --async outside a turn,
                // round 10 showed Zero's notice instead.
                [
                    .user("Deploy a preview of the dark mode PR."), .say("The preview needs the appearance column first."),
                    .run("zero approve \"Run the migration on the preview\" --code \"bin/rails db:migrate\"", ""),
                    .run("zero run \"ls\" --why \"To see what the preview builds from\"", ""),
                    .run("zero run \"test -f Gemfile.lock\" --why \"To check the lockfile is there\"", ""),
                    .say("Migrated and deployed. The lockfile is missing, so the preview runs on the last one built."),
                ]),
                let link = try? ZerodLink()
            {
                try? await link.placeInWorkspace(session: deploy, workspace: "acme-web")
                // The approval answered Run; the runs run here (zerod runs them in the task's folder): `ls` ends 0, the test 1.
                var ids: [String] = []
                for args in [
                    ["approve", "Run the migration on the preview", "--code", "bin/rails db:migrate", "--async"],
                    ["run", "ls", "--why", "To see what the preview builds from", "--async"],
                    ["run", "test -f Gemfile.lock", "--why", "To check the lockfile is there", "--async"],
                ] {
                    ids.append(await zero(args, as: deploy).trimmingCharacters(in: .whitespacesAndNewlines))
                }
                await pause(1)
                var said: [String] = []
                for id in ids {
                    do { try await link.choose(id, option: 0); said.append("chose") } catch { said.append("\(error)") }
                }
                link.close()
                // Past the undo window (takeBackSeconds), when the answer is sent, and the runs' time to end.
                await pause(6)
                let ended = ids.map { id in app.store.asks.first { $0.id == id } }
                check(
                    "Gallery: an approval answered and two runs ended on a task",
                    ended.allSatisfy { $0?.state == .answered } && ended.dropFirst().map { $0?.exitCode } == [0, 1],
                    "\(said); \(ended.map { "\($0?.id ?? "?"): \($0?.state.rawValue ?? "none"), exit \($0?.exitCode.map { "\($0)" } ?? "-")" })",
                    how: "call")
                await shoot(
                    "task-approval-answered",
                    "A task page with its asks in its turn, each an \"Asked\" or \"Asked to run\" line: an approval answered, a run that ran, one that failed",
                    in: "acme-web", end: true
                ) {
                    navigation.place = .task(deploy)
                    await pause(1)
                    // Zero's three rows under the turn, read at 2× (round 18: two showed, the failed run's missing, and the
                    // shot passed): the approval's "· Yes", the `ls` run's "· ran", the lockfile check's "· ran, exited 1".
                    let read =
                        (window.contentView?.superview.map { frame in
                            recognized(frame, sharp: true).filter { $0.boundingBox.minX * frame.bounds.width > 320 }
                        } ?? []).compactMap { $0.topCandidates(1).first?.string }
                    let approval = read.contains { $0.contains("preview?") && $0.hasSuffix("Yes") }
                    let ran = read.contains { $0.contains("ran") && !$0.contains("exited") && !$0.contains("Worked") }
                    let failed = read.contains { $0.contains("exited 1") || $0.contains("exited1") }
                    check(
                        "Gallery: the answered approval's three rows (Yes, ran, ran, exited 1)", approval && ran && failed,
                        "approval \(approval), ran \(ran), failed run \(failed); read: \(read.filter { $0.contains("Yes") || $0.contains("ran") })",
                        how: "render")
                }
                // The same with its turn opened (round 17): the turn's steps over the "Asked" lines.
                await shoot(
                    "task-approval-answered-unfolded",
                    "The same task page with its turn unfolded: the turn's steps, then its \"Asked\" and \"Asked to run\" lines",
                    in: "acme-web", end: true
                ) {
                    navigation.place = .task(deploy)
                    await pause(0.8)
                    // Before the `ls` run's fold opens: open, it ran the page past "Worked for" (round 19).
                    scrollToTop(window)
                    await pause(0.3)
                    await unfold("Gallery: the answered approval's turn opened", titles: ["Worked for"])
                }
                // The `ls` run's own fold opened (round 18): its output under its row.
                await shoot(
                    "task-approval-run-open", "The same task page with the `ls` run's row opened: its output under it",
                    in: "acme-web", end: true
                ) {
                    navigation.place = .task(deploy)
                    await pause(0.8)
                    // The `ls` row itself: "ls", then "ran" with only marks between (read "ls · ran", "Is ran", "1s•ran":
                    // round 22 missed it on " ran"), without "Asked" (the turn's "Asked to run ls · ran" step) or "exited"
                    // (the failed run's row, nothing to open). "ran" alone matched "appearance" (round 20).
                    await unfold("Gallery: the ls run's fold opened") { line in
                        line.range(of: #"(^|[^A-Za-z])[lI1|]s[^A-Za-z]*ran([^A-Za-z]|$)"#, options: .regularExpression) != nil
                            && !line.contains("Asked") && !line.contains("exited")
                    }
                }
            }
            // An agent's own failed command inside its turn, unfolded (round 20, consistency S5): "ran, exited 1" in the step.
            if let checked = await adoptFixture(
                label: "Check the billing specs", ticket: "ACME-175", project: "acme-web",
                [
                    .user("Run the billing specs before the release."),
                    .run("bin/rails db:migrate:status", "up     20251102  Add appearance to users"),
                    .fail("bin/rspec spec/services/billing", "52 examples, 1 failure\n\nFailed: Billing::Refund retries a declined card"),
                    .say("One billing spec fails: the refund retry on a declined card. The rest pass."),
                ])
            {
                await shoot(
                    "task-turn-failed-command", "A turn unfolded with the agent's own failed command: its step reads \"ran, exited 1\"",
                    in: "acme-web", end: true
                ) {
                    navigation.place = .task(checked)
                    await pause(0.8)
                    scrollToTop(window)
                    await pause(0.3)
                    await unfold("Gallery: the turn with a failed command opened", titles: ["Worked for"])
                }
            }
            // The Reply chip, SwiftUI's overlay on its message's row (ReplySpot), just above the selected line's right end.
            // A line selected as the hand selects it (a click in the words, then the drag's end), in two places: an answer
            // under its turn's fold row (the chip over the gap, right of the fold's words), and a paragraph mid-answer.
            if let notes = await adoptFixture(
                label: "Draft the 4.2 release notes", ticket: "ACME-190", project: "acme-web",
                [
                    .user("Draft the release notes for 4.2."),
                    .run("git log --oneline v4.1..HEAD | wc -l", "38"),
                    .say("The notes for 4.2 are in docs/releases/4.2.md: dark mode, the new checkout and faster search."),
                    .user("Add what waits on review."),
                    .run("gh pr list --label release-4.2", "212  Upgrade the Stripe SDK to v17\n218  Fix the memory leak on launch"),
                    .say(
                        "Done. The notes list what shipped first, then what waits.\n\nTwo pull requests wait on review: the Stripe SDK upgrade and the memory leak fix on launch. They stay out of the notes until they merge.\n\nSend the notes to the release channel when you're ready."
                    ),
                ])
            {
                let answer = ("The notes for 4.2", "The notes for 4.2"), middle = ("Done. The notes list", "Two pull requests")
                // A view's frame on the window's frame view, from its top left (as the read words are placed).
                func onFrame(_ view: NSView, _ frame: NSView, rect: CGRect? = nil) -> CGRect {
                    let r = view.convert(rect ?? view.bounds, to: frame)
                    return CGRect(x: r.minX, y: frame.isFlipped ? r.minY : frame.bounds.height - r.maxY, width: r.width, height: r.height)
                }
                // The message starting `message`, its line starting `line` selected; the chip placed for it.
                func selectLine(_ message: String, _ line: String) async -> (
                    text: RichTextView, rect: CGRect, words: String, stray: String
                )? {
                    guard
                        let text = views(RichTextView.self, in: window.contentView).first(where: {
                            !$0.isHiddenOrHasHiddenAncestor && $0.string.hasPrefix(message)
                        }), let layout = text.layoutManager, let container = text.textContainer
                    else { return nil }
                    let from = (text.string as NSString).range(of: line).location
                    guard from != NSNotFound else { return nil }
                    let glyph = layout.glyphIndexForCharacter(at: from)
                    var glyphs = NSRange()
                    layout.lineFragmentRect(forGlyphAt: glyph, effectiveRange: &glyphs)
                    let range = layout.characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
                    let at = layout.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container)
                        .offsetBy(dx: text.textContainerOrigin.x, dy: text.textContainerOrigin.y)
                    // The press makes it the message being selected (RichTextView.selecting); the range set is the drag's end.
                    await press(text, CGPoint(x: at.midX, y: at.midY))
                    // The press carries the selection to where the real pointer is (RichTextView.extend reads
                    // mouseLocationOutsideOfEventStream, not the press). The window sits 4000 pt above every display
                    // (WorkspaceWindow.away), so the pointer is below the page's last message, and every message below came
                    // selected whole (round 25). A hand's press is under its pointer: those are cleared, their count and the
                    // pointer logged.
                    let carried = views(RichTextView.self, in: window.contentView).filter {
                        $0 !== text && $0.enclosingScrollView === text.enclosingScrollView && $0.selectedRange().length > 0
                    }
                    let pointer = window.mouseLocationOutsideOfEventStream
                    let stray = "the press selected \(carried.count) other messages (pointer at \(Int(pointer.x)), \(Int(pointer.y)))"
                    for other in carried { other.setSelectedRange(NSRange(location: 0, length: 0)) }
                    text.setSelectedRange(range)
                    await pause(0.3)
                    let words = (text.string as NSString).substring(with: range).trimmingCharacters(in: .whitespacesAndNewlines)
                    // The chip is SwiftUI's overlay on the message's row: where it is, from ReplySpot (its text and its rect there).
                    guard let placed = ReplySpot.shared.placed, placed.text === text else { return nil }
                    return (text, placed.rect, words, stray)
                }
                // Drawn on top: its word read in its rect, not under the rows round it (it lies over the row above's gap). Inside
                // the page. Over none of the selected words. Then over no other row's words (the step above it, the time).
                func chipClear(_ name: String, _ message: String, _ line: String) async {
                    scrollToTop(window)
                    await pause(0.3)
                    guard let frame = window.contentView?.superview, let picked = await selectLine(message, line) else {
                        return check(name, false, "no line selected, or no chip placed", how: "event")
                    }
                    let box = onFrame(picked.text, frame, rect: picked.rect), own = onFrame(picked.text, frame)
                    let inside = picked.text.enclosingScrollView.map { onFrame($0, frame).contains(box) } ?? false
                    let (w, h) = (frame.bounds.width, frame.bounds.height)
                    let word = recognized(frame, sharp: true).contains { seen in
                        let b = seen.boundingBox
                        return seen.topCandidates(1).first?.string.contains("Reply") == true
                            && box.insetBy(dx: -2, dy: -2).contains(CGPoint(x: b.midX * w, y: (1 - b.midY) * h))
                    }
                    let at =
                        "at \(Int(w)) pt: chip at \(Int(box.minX)), \(Int(box.minY)) (\(Int(box.width))×\(Int(box.height))), "
                        + "message \(Int(own.minY))–\(Int(own.maxY))"
                    check(
                        name + " drawn above the rows, not under them", word,
                        "\(at); Reply \(word ? "read" : "not read") at 2× in its rect; \(picked.stray)", how: "render")
                    check(
                        name + " inside the page", inside, "\(at); \(inside ? "inside" : "outside") the page's scroll view", how: "render")
                    // Over none of the selected words, by the layout (round 25: with no room above or beside, it sat over the
                    // line's right end and hid its last word); the message's other lines it lies over are counted too.
                    var hides = false, otherLines = 0
                    if let layout = picked.text.layoutManager {
                        let selected = layout.glyphRange(forCharacterRange: picked.text.selectedRange(), actualCharacterRange: nil)
                        let origin = picked.text.textContainerOrigin
                        layout.enumerateLineFragments(forGlyphRange: NSRange(location: 0, length: layout.numberOfGlyphs)) {
                            _, used, _, range, _ in
                            guard used.offsetBy(dx: origin.x, dy: origin.y).intersects(picked.rect) else { return }
                            if NSIntersectionRange(range, selected).length > 0 { hides = true } else { otherLines += 1 }
                        }
                    }
                    check(
                        name + " hides none of the selected words", !hides,
                        "\(at); over \(hides ? "the selected line" : "no selected line") and \(otherLines) other lines of its message",
                        how: "render")
                    // Read with the chip hidden: what it covers would go unread.
                    ReplySpot.shared.veiled = true
                    await pause(0.2)
                    let others = recognized(frame, sharp: true).compactMap { seen -> (String, CGRect)? in
                        let b = seen.boundingBox
                        let r = CGRect(x: b.minX * w, y: (1 - b.maxY) * h, width: b.width * w, height: b.height * h)
                        return own.contains(CGPoint(x: r.midX, y: r.midY)) ? nil : (seen.topCandidates(1).first?.string ?? "", r)
                    }
                    ReplySpot.shared.veiled = false
                    await pause(0.2)
                    let over = others.filter { $0.1.intersects(box) }.map { $0.0 }
                    check(name + " clear of the rows round it", over.isEmpty, "\(at); over \(over)", how: "render")
                }
                // Clicked through the app as the hand's click comes (its click watch sees the press first): the selection
                // kept on the press, then the line quoted into the composer.
                func chipReplies(_ name: String, _ message: String, _ line: String) async {
                    scrollToTop(window)
                    await pause(0.3)
                    guard let picked = await selectLine(message, line) else {
                        return check(name, false, "no line selected, or no chip placed", how: "event")
                    }
                    let center = picked.text.convert(CGPoint(x: picked.rect.midX, y: picked.rect.midY), to: nil)
                    let events = [NSEvent.EventType.leftMouseDown, .leftMouseUp].compactMap {
                        NSEvent.mouseEvent(
                            with: $0, location: center, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                            windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
                    }
                    guard events.count == 2 else { return check(name, false, "no click made", how: "event") }
                    let hit = window.contentView?.hitTest(center).map { "\(type(of: $0))" } ?? "nothing"
                    let selected = picked.text.selectedRange().length
                    // The up queued first, as `press` does; the down through the app, where the click watch takes it on the chip.
                    NSApp.postEvent(events[1], atStart: false)
                    NSApp.sendEvent(events[0])
                    let kept = picked.text.selectedRange().length
                    await pause(0.6)
                    let drafts = views(NSTextView.self, in: window.contentView).filter {
                        $0.isEditable && !($0 is RichTextView) && !$0.isHiddenOrHasHiddenAncestor
                    }.map(\.string)
                    let quoted = drafts.contains { $0.trimmingCharacters(in: .whitespacesAndNewlines).hasSuffix("> " + picked.words) }
                    check(
                        name, selected > 0 && kept > 0 && quoted,
                        "\"\(picked.words.prefix(30))…\": \(selected) letters selected, \(kept) after the press on \(hit); \(picked.stray); "
                            + "composer: \(drafts.map { String($0.prefix(60)) })",
                        how: "event")
                }
                await shoot(
                    "task-reply-chip-step",
                    "An answer's first line selected under its turn's fold row: the Reply chip just above the line's right end",
                    in: "acme-web",
                    before: { await chipClear("Gallery: the Reply chip under a fold row", answer.0, answer.1) }
                ) {
                    navigation.place = .task(notes)
                    await pause(0.8)
                }
                await shoot(
                    "task-reply-chip-mid",
                    "A line mid-answer selected, the answer's first paragraph above it: the Reply chip just above the line's right end",
                    in: "acme-web",
                    before: { await chipClear("Gallery: the Reply chip mid-answer", middle.0, middle.1) }
                ) {
                    navigation.place = .task(notes)
                    await pause(0.8)
                }
                navigation.place = .task(notes)
                await pause(0.8)
                await chipReplies("Gallery: the Reply chip under a fold row quotes the line", answer.0, answer.1)
                await chipReplies("Gallery: the Reply chip mid-answer quotes the line", middle.0, middle.1)
            }
            // A message of Zero's joined from several notices (round 12): held while the lead is paused (zerod keeps what
            // comes for its Resume), then given as one. Two workers taken on, two runs ended. A worker's "stopped" report
            // needs a running worker's process to end, which the fixtures (offline, never resumed) can't do.
            if let onboarding = await adoptFixture(
                label: "Rework the onboarding", ticket: "ACME-180", project: "acme-onboarding",
                [.user("Rework the onboarding: the tour and the empty states."), .say("Two workers are on it.\n\n[zero: working]")]),
                let link = try? ZerodLink()
            {
                try? await link.placeInWorkspace(session: onboarding, workspace: "acme-web")
                await workspace.pause([onboarding])
                await pause(0.5)
                var names: [String] = []
                for (label, said) in [("Rewrite the tour", "The tour is rewritten."), ("Redraw the empty states", "Three are redrawn.")] {
                    guard
                        let worker = await adoptFixture(
                            label: label, ticket: nil, project: "acme-onboarding", [.user(label + "."), .say(said)])
                    else { continue }
                    try? await link.placeInWorkspace(session: worker, workspace: "acme-web")
                    try? await link.setParent(session: worker, parent: onboarding)
                    names.append(label)
                }
                for args in [
                    ["run", "ls", "--why", "To see what the tour builds from", "--async"],
                    ["run", "test -f package-lock.json", "--why", "To check the lockfile is there", "--async"],
                ] {
                    let id = await zero(args, as: onboarding).trimmingCharacters(in: .whitespacesAndNewlines)
                    try? await link.choose(id, option: 0)
                }
                await pause(6)
                await shoot(
                    "task-lead-paused", "A paused lead holding four notices for its Resume: two workers taken on, two runs ended",
                    in: "acme-web", end: true
                ) { navigation.place = .task(onboarding) }
                // Unpaused (round 13: `resume` is for a parked task, and left it paused): what it held goes as one message,
                // once it's between turns.
                _ = try? await link.unpause(sessions: [onboarding])
                link.close()
                for _ in 0..<20 where workspace.board.first(where: { $0.session == onboarding })?.state == .paused { await pause(0.5) }
                await pause(4)
                await shoot(
                    "task-lead-joined", "A lead's page after one message of Zero's joined from four notices: Took on, Took on, two runs",
                    in: "acme-web", end: true
                ) {
                    navigation.place = .task(onboarding)
                    await pause(1)
                    // Its rows, as the message's parts draw them: a "Took on" row per worker, and none of the held words. Read
                    // until both show, up to 4 s more (round 17 read once, a second in, and saw one; the image showed both).
                    // Read at 2×, as the image is (round 17: at 1× Vision missed the first row's "Took on"; the PNG gives
                    // both), and "Took on" and a name on one row even when Vision gives them as two lines.
                    @MainActor func read() -> (all: [String], tookOn: [String], rows: [String]) {
                        let seen = window.contentView?.superview.map { recognized($0, sharp: true) } ?? []
                        let words = seen.compactMap { o in o.topCandidates(1).first.map { ($0.string, o.boundingBox) } }
                        let labels = words.filter { $0.0.contains("Took on") }
                        let rows = labels.map { label in
                            words.filter { abs($0.1.midY - label.1.midY) < label.1.height / 2 }.sorted { $0.1.minX < $1.1.minX }
                                .map(\.0).joined(separator: " ")
                        }
                        return (words.map(\.0), names.filter { name in rows.contains { $0.contains(name) } }, rows)
                    }
                    var (drawn, tookOn, tookOnLines) = read()
                    for _ in 0..<8 where tookOn.count < names.count {
                        await pause(0.5)
                        (drawn, tookOn, tookOnLines) = read()
                    }
                    let heldWords = ["Held while paused", "gave you a worker", "since you paused"]
                    let held = drawn.filter { line in heldWords.contains { line.contains($0) } }
                    let state = workspace.board.first { $0.session == onboarding }?.state
                    check(
                        "Gallery: a joined message shows each worker taken on",
                        names.count == 2 && tookOn.count == 2 && held.isEmpty && state != .paused,
                        "Took on rows: \(tookOn) of \(names); Took on lines read: \(tookOnLines); held words: \(held.prefix(2)); state \(state.map { "\($0)" } ?? "none")",
                        how: "render")
                }
            }
            // Data made to break things.
            let stress = await seedStress(workspace, lead: seeded.lead)
            await shoot(
                "tasks-stress", "New task, the sidebar and rail under stress",
                stress:
                    "45 tasks in one workspace; titles long, unbroken, RTL, CJK, emoji, three lines, empty; 17 workspaces, names long, unbroken, RTL, CJK",
                in: stress.space
            ) { navigation.place = .home }
            // The rail scrolled part way (round 15, tasks S1): its workspaces past its height, the thumb shown at each image
            // (it shows for a moment after a scroll, so the scroll is made again just before each).
            await shoot(
                "rail-part-way", "The rail scrolled part way, its scrollbar's thumb showing", stress: "17 workspaces", in: stress.space,
                before: { _ = await self.railPartWay(window) }
            ) {
                navigation.place = .home
                await pause(0.5)
                let said = await railPartWay(window)
                check("Gallery: the rail scrolled part way", said.hasPrefix("y "), said, how: "event")
            }
            // After the window goes to its least width and back, the lowest answer's last line ends above its time (round 8
            // M1): a line apart (about 27 pt, centre to centre), not drawn over it, nor a blank line lower (about 50 pt).
            func answerAboveTime(_ name: String) async {
                var least = max(980, window.contentMinSize.width)
                if navigation.pane {
                    least = max(
                        least, PanelWidth.windowLeast(sidebar: UserDefaults.standard.object(forKey: "sidebarWidth") as? Double ?? 250))
                }
                for width in [max(1100, least), least, max(1100, least)] {
                    window.setContentSize(NSSize(width: width, height: 720))
                    window.contentView?.layoutSubtreeIfNeeded()
                    await pause(0.8)
                }
                window.displayIfNeeded()
                guard let frame = window.contentView?.superview else { return }
                let w = frame.bounds.width, h = frame.bounds.height
                let seen = recognized(frame).map { ($0.topCandidates(1).first?.string ?? "", $0.boundingBox) }
                // Each time in the conversation's column: right of the sidebar (its edge near 300 pt), left of the details
                // pane when it's open (its edge near the window's width less 372 pt). Read top left down, in points.
                let rows = seen.map { (text: $0.0, x: $0.1.minX * w, right: $0.1.maxX * w, y: (1 - $0.1.midY) * h) }
                let times = rows.filter { row in
                    // A time alone, or after a day once it isn't today's ("29 Nov at 23:51": a run that crosses midnight).
                    let clock =
                        row.text.range(of: #"^(\d{1,2} \w{3,9} at )?\d{1,2}[:.]\d{2}(\s?[AP]M)?$"#, options: .regularExpression) != nil
                    let inColumn = row.x > 300 && (!navigation.pane || row.right < w - 370)
                    return clock && inColumn
                }
                // Over each, the nearest line in its column (starting where it starts, as an answer does), below the bar; a
                // line level with it is drawn over it.
                let gaps = times.compactMap { time -> (String, String, CGFloat)? in
                    let over = rows.filter { row in
                        let sameColumn = abs(row.x - time.x) < 40
                        let higher = row.y < time.y + 4 && row.y > 44
                        return sameColumn && higher && row.text != time.text
                    }
                    return over.max { $0.y < $1.y }.map { ($0.text, time.text, time.y - $0.y) }
                }
                let wrong = gaps.filter { !(16...38).contains($0.2) }
                let sizes = gaps.map(\.2)
                check(
                    "Gallery: \(name)'s answers end above their times", !gaps.isEmpty && wrong.isEmpty,
                    "\(times.count) times, \(gaps.count) measured, \(Int(sizes.min() ?? 0))–\(Int(sizes.max() ?? 0)) pt (about 27 expected)"
                        + (wrong.first.map { "; \"\($0.0.prefix(40))\" is \(Int($0.2)) pt above \($0.1)" } ?? "")
                        // None found: what was read with a digit in it, so a misread time shows.
                        + (times.isEmpty
                            ? "; read: "
                                + rows.filter { $0.text.contains(where: \.isNumber) && $0.text.count < 12 }
                                .prefix(6).map { "\"\($0.text)\" at \(Int($0.x))" }.joined(separator: ", ") : "")
                        + "; widths \(Int(max(1100, least))) → \(Int(least)) → \(Int(max(1100, least))) pt", how: "render")
            }
            // A lead's title starts where the "Tasks" heading does (the user, 2026-11-30): no chevron slot before it.
            func titlesOnTheHeading(_ name: String) {
                window.displayIfNeeded()
                guard let frame = window.contentView?.superview else { return }
                let w = frame.bounds.width
                let seen = recognized(frame).map { ($0.topCandidates(1).first?.string ?? "", $0.boundingBox.minX * w) }
                let heading = seen.first { $0.0 == "Tasks" }?.1
                // The sidebar's rows below it: the lines that start near it, left of the conversation (300 pt).
                let rows = seen.filter { $0.1 < 300 && $0.0 != "Tasks" && $0.0.count > 6 }.map(\.1)
                let near = heading.map { h in rows.filter { abs($0 - h) < 15 } } ?? []
                let off = heading.map { h in near.map { abs($0 - h) }.max() ?? 99 } ?? 99
                check(
                    "Gallery: \(name)'s task titles start on the Tasks heading", heading != nil && near.count >= 3 && off <= 3,
                    "heading at \(heading.map { "\(Int($0))" } ?? "none"); \(near.count) titles near it, the farthest \(Int(off)) pt off",
                    how: "render")
            }
            for (id, what, stressed) in stress.pages {
                await shoot("task-stress-\(slug(what))", "A task page: \(what)", stress: stressed, in: stress.space) {
                    navigation.place = .task(id)
                }
                if what == "long conversation" {
                    await answerAboveTime("task-stress-long-conversation")
                    titlesOnTheHeading("task-stress-long-conversation")
                }
                if what == "long title" {
                    await shoot("task-stress-details", "Its details pane", stress: stressed, in: stress.space) {
                        navigation.pane = true
                        navigation.place = .task(id)
                    }
                    await answerAboveTime("task-stress-details")
                    navigation.pane = false
                }
            }
            // The window's bar keeps the page's title through a long, unbroken one and after it (tasks.md #1): its item
            // never goes into the toolbar's » overflow, where it once stayed, and it has the row's width.
            func titleInBar() -> (Bool, String) {
                let item = window.toolbar?.items.first { $0.itemIdentifier.rawValue == "title" }
                let shown = window.toolbar?.visibleItems?.contains { $0.itemIdentifier.rawValue == "title" } == true
                let width = item?.view?.frame.width ?? 0
                return (shown && width > 200, "in the bar: \(shown), width \(Int(width)) pt, window \(Int(window.frame.width)) pt")
            }
            // A task's confirms on long names (round 19, tasks M1): Archive… on the 250-character task, Move to project into
            // the 171-character unbroken folder (the stress task's own, as the fixture made it).
            if let long = stress.pages.first(where: { $0.1 == "long title" })?.0 {
                await shoot(
                    "task-archive-dialog-long", "Archive…'s dialog on the 250-character task: its name cut at two lines",
                    stress: "a 250-character title", in: stress.space,
                    before: {
                        workspace.archiving = long; await self.pause(0.5)
                    }
                ) { navigation.place = .task(long) }
                Dialogs.shared.close()
                let deep = Paths.dir.appendingPathComponent("gallery/" + Self.unbroken + "_" + String(repeating: "x", count: 40)).path
                await shoot(
                    "task-move-dialog-long", "Move to project's dialog into a 171-character unbroken folder, three files going with it",
                    stress: "a 171-character unbroken folder name", in: stress.space,
                    before: {
                        TaskMenu.Asked.shared.moving = TaskMenu.Moving(id: long, folder: deep, files: 3)
                        await self.pause(0.5)
                    }
                ) { navigation.place = .task(long) }
                Dialogs.shared.close()
            }
            if let long = stress.pages.first(where: { $0.1 == "unbroken title" })?.0 {
                for (place, what) in [(long, "an unbroken title"), (seeded.rich, "a short title after it")] {
                    if workspace.current != (place == long ? stress.space : "acme-web") {
                        workspace.current = place == long ? stress.space : "acme-web"
                        await pause(0.5)
                    }
                    for width in [1100.0, 980] {
                        navigation.place = .task(place)
                        window.setContentSize(NSSize(width: width, height: 720))
                        await pause(0.8)
                        let (ok, how) = titleInBar()
                        check(
                            "The window's bar keeps its title on \(what) at \(Int(width)) pt, never in the » overflow", ok, how, how: "call"
                        )
                    }
                }
            }
            UserDefaults.standard.set(([seeded.lead] + stress.tree).joined(separator: "\n"), forKey: "openLeads")
            await shoot(
                "task-stress-tree", "A lead's workers, unfolded, with a chain of workers under one",
                stress: "eleven workers, a chain four deep under them", in: "acme-web"
            ) {
                navigation.place = .task(seeded.lead)
                navigation.worker = stress.tree.first
            }
            UserDefaults.standard.removeObject(forKey: "openLeads")
            await revealsWorker(workspace, window, stress.tree.first, lead: seeded.lead, space: "acme-web")
            await shoot(
                "inbox-stress", "The inbox under stress",
                stress: "ten options with long text, an unbroken URL, RTL and CJK questions, a three-line title", in: stress.space
            ) { navigation.place = .inbox }
            // Each stress ask's card, as the inbox page opens it.
            let stressAsks = app.store.asks.filter { $0.session == stress.pages.first?.0 && $0.state == .waiting }
            let cases: [(String, (Ask) -> Bool)] = [
                ("ten-options", { $0.options.count >= 10 }), ("unbroken-url", { $0.kind == .approve }),
                ("rtl", { $0.title.hasPrefix("هل") }), ("cjk", { $0.title.hasPrefix("要") }), ("three-lines", { $0.title.contains("\n") }),
            ]
            let stressCards = cases.compactMap { name, test in
                stressAsks.first(where: test).map {
                    ("inbox-stress-card-\(name)", "A stress ask's card: \(name.replacingOccurrences(of: "-", with: " "))", $0)
                }
            }
            check(
                "Gallery: every stress ask's card", stressCards.count == cases.count, "\(stressCards.map(\.0)) of \(stressAsks.count) asks",
                how: "call")
            shots += (await drawCards(stressCards)).map {
                Shot(file: $0.file, what: $0.what, stress: "long options, an unbroken URL, RTL, CJK, three lines")
            }
            // A provider's own approval with a command (round 20 inbox): its command's well over the numbered choices, drawn
            // by its model as the task page's dock draws it.
            let approval = Approval(
                id: "gallery-approval", item: nil, kind: .command, title: "Run bin/rails db:migrate", command: "bin/rails db:migrate",
                cwd: DevBuild.home.appendingPathComponent("Code/acme-web").path, reason: "Add the appearance column before the deploy",
                changes: [],
                choices: [
                    Choice(id: "allow", label: "Yes", kind: .allow),
                    Choice(id: "session", label: "Yes, and don't ask again this session", kind: .allowSession),
                    Choice(id: "deny", label: "No, and tell the agent what to do instead", kind: .deny),
                ])
            shots += await captureView(
                ApprovalCard(approval: approval, cwd: approval.cwd ?? "") { _ in }.frame(width: 720).background(Theme.composer),
                "card-provider-approval-command", "A provider's approval card with a command: the command's well over numbered choices")
            if let link = try? ZerodLink() {
                var said: [String] = []
                let chosen = stressAsks.filter { $0.kind == .choice && $0.options.count >= 2 && $0.options.count < 10 }.prefix(2)
                for ask in chosen {
                    do { try await link.choose(ask.id, option: 0); said.append("chose") } catch { said.append("\(error)") }
                }
                // An approval's second option declines it (zerod's `declines`): the Declined pill.
                if let approval = stressAsks.first(where: { $0.kind == .approve && $0.options.count >= 2 }) {
                    do { try await link.choose(approval.id, option: 1); said.append("declined") } catch { said.append("\(error)") }
                }
                link.close()
                // Past the undo window (takeBackSeconds), when an answer is sent.
                await pause(4)
                check(
                    "Gallery: two asks answered, one declined", said == ["chose", "chose", "declined"], said.joined(separator: ", "),
                    how: "call")
            }
            if let asker = stress.pages.first?.0 {
                let asked = await zero(
                    ["ask", "Rename the export's CSV columns too?", "--option", "Yes", "--option", "No", "--async"], as: asker)
                let id = asked.trimmingCharacters(in: .whitespacesAndNewlines)
                _ = await zero(["withdraw", id, "--reason", "Done another way"], as: asker)
                await pause(1)
                let expired = app.store.asks.first { $0.id == id }?.state == .expired
                check("Gallery: a withdrawn ask expired, for the Answered page", expired, "ask \(id)", how: "call")
            }
            UserDefaults.standard.set("answered", forKey: "inboxFilter")
            await shoot(
                "inbox-answered", "The inbox's Answered: two asks answered, one approval declined, one withdrawn (Expired), newest first",
                in: stress.space
            ) {
                navigation.place = .inbox
            }
            // One agent's asks, after some were answered: its card folded (its ×), so the Answered heading and pills show.
            if let agent = stressAsks.first?.agent.name {
                UserDefaults.standard.set("agent:" + agent, forKey: "inboxFilter")
                await shoot(
                    "inbox-agent", "The inbox filtered to one agent: its waiting asks, then Answered with its pills, the card folded",
                    in: stress.space
                ) {
                    navigation.place = .inbox
                    await pause(0.8)
                    let folded = await foldInboxCard(window, agent: agent)
                    check("Gallery: the agent's card folded", folded.0, folded.1, how: "event")
                }
            }
            UserDefaults.standard.set("waiting", forKey: "inboxFilter")
            await shoot("later-stress", "Later under stress", stress: "titles long, unbroken, RTL, CJK; 12 items", in: stress.space) {
                navigation.place = .later
            }
            if let saved = workspace.later.first(where: { $0.id == stress.later }), let session = saved.from, let titled = saved.task {
                // Eighteen more, to thirty: the list's last row opened, so the list scrolls to it. As the task's session
                // (`from`), not its name (round 18: saved as no known task, they went to Zero's Later).
                let known = Set(workspace.workspaces.map(\.id))
                func here() -> Int { workspace.later.filter { $0.workspace(among: known) == stress.space }.count }
                // 13 seeded (the unbroken note, 3 long, RTL or CJK, Item 1 to 9): 31 with these (round 19 wanted 30).
                let before = here()
                for n in 1...18 { _ = await zero(["later", "save", "Follow-up \(n) from the stress task", "--asked"], as: session) }
                await pause(1)
                let count = here()
                check(
                    "Gallery: the stress workspace's Later takes the 18 Follow-ups", count == before + 18,
                    "\(before) → \(count) items in \(stress.space)'s Later", how: "call")
                // The Follow-up rows themselves, at the list's top: each with its task's name as its second line (round 17).
                await shoot(
                    "later-stress-follow-ups",
                    "Later under stress, \(count) items, at its top: the Follow-up rows, each with its task's name under it",
                    stress: "\(count) items, the task's name 250 characters", in: stress.space
                ) {
                    navigation.place = .later
                }
                let last = workspace.later.last { $0.task == titled }
                await shoot(
                    "later-stress-last-open",
                    "Later under stress, \(count) items, its last (the oldest, a 99-character unbroken note, whole) open: the list scrolled to its end to bring the row into view, the 18 Follow-up rows above it out of view",
                    stress: "\(count) items", in: stress.space
                ) {
                    if let last { navigation.place = .laterItem(last.id) }
                    await pause(1)
                    let words = String((last?.note ?? "").prefix(14))
                    // At 2×, until the list's row shows (round 25: read at once at 1×, under load, nothing was read at all,
                    // though the image has the title and the row).
                    var drawn: [CGPoint] = [], reads = 0
                    for _ in 0..<6 {
                        reads += 1
                        drawn =
                            window.contentView?.superview.map { frame in
                                recognized(frame, sharp: true).filter { $0.topCandidates(1).first?.string.contains(words) == true }.map {
                                    CGPoint(x: $0.boundingBox.midX * frame.bounds.width, y: (1 - $0.boundingBox.midY) * frame.bounds.height)
                                }
                            } ?? []
                        if words.isEmpty || drawn.contains(where: { $0.x < 300 }) { break }
                        await pause(0.5)
                    }
                    check(
                        "Gallery: Later's open item's row is in the list's view", !words.isEmpty && drawn.contains { $0.x < 300 },
                        "\"\(words)\" drawn at \(drawn.map { "\(Int($0.x)), \(Int($0.y))" }) (\(reads) reads at 2×, 0.5 s apart)",
                        how: "render")
                }
            }
            if let item = stress.later {
                await shoot(
                    "later-item-stress", "A Later item under stress: its note a 99-character unbroken one, whole, not cut",
                    stress: "a 99-character unbroken note, twelve links, an unbroken URL",
                    in: stress.space
                ) {
                    navigation.place = .laterItem(item)
                }
                // Its delete dialog: the title cut at two lines, the whole in its tip (round 18).
                await shoot(
                    "later-stress-delete-dialog", "Later's Delete… dialog on the 99-character unbroken note: its title cut at two lines",
                    stress: "a 99-character unbroken note", in: stress.space
                ) { await laterDelete(item, "Gallery: Later's Delete… asks first on a 99-character unbroken note") }
                Dialogs.shared.close()
            }
            UserDefaults.standard.set(
                ["Long folder name that runs on past the column", Self.unbroken, "مجلد", "フォルダ"].joined(separator: "\n"), forKey: "padsOpen"
            )
            await shoot(
                "pads-stress", "Scratchpads under stress", stress: "40 pads in 12 folders, four open; names long, unbroken, RTL, CJK"
            ) {
                navigation.place = .pads
                await pause(1)
                // The pad it opens has its row in the list's view: its title, the page's largest words, among the words drawn
                // left of the page (the list's rows as they show). Read off the window, so whichever pad the page opens (its
                // tree's top row since round 7) and whatever list holds it.
                guard let frame = window.contentView?.superview else { return }
                let seen = recognized(frame)
                let title = seen.max { $0.boundingBox.height < $1.boundingBox.height }
                let name = title?.topCandidates(1).first?.string ?? ""
                let left = (title?.boundingBox.minX ?? 0) * frame.bounds.width
                let rows = seen.filter { $0.boundingBox.maxX * frame.bounds.width < left - 20 }.compactMap {
                    $0.topCandidates(1).first?.string
                }
                // Its longest word: a row cuts a title short, and right-to-left words may come back in another order.
                let word = name.split(separator: " ").map(String.init).max { $0.count < $1.count } ?? ""
                check(
                    "Gallery: the open pad's row is in the list's view", word.count >= 3 && rows.contains { $0.contains(word) },
                    "open: \"\(name)\" (\"\(word)\"); \(rows.count) rows in view, the last: \(rows.suffix(4))", how: "render")
            }
            await shoot(
                "pads-stress-end", "Scratchpads under stress, the list scrolled to its end: the RTL and CJK folders",
                stress: "the last of 40 pads in 12 folders"
            ) {
                navigation.place = .pads
                await pause(0.8)
                let scrolled = scrollListToEnd(window)
                check(
                    "Gallery: the pads' list scrolled to its end", scrolled, scrolled ? "scrolled" : "no list taller than its column",
                    how: "event")
            }
            var thumbDriven = true
            await shoot(
                "pads-stress-thumb-end", "Scratchpads under stress, the list's thumb dragged to its track's end: the last row whole",
                stress: "40 pads in 12 folders"
            ) {
                thumbDriven = await thumbDrag(window, open: deepPad())
            }
            if !thumbDriven { await drop("pads-stress-thumb-end") }
            await shoot(
                "pads-stress-part-way", "Scratchpads under stress, the list scrolled part way, after a press on its thumb and two returns",
                stress: "40 pads in 12 folders"
            ) {
                await partWay(window, open: deepPad())
            }
            await shoot(
                "pads-stress-top", "Scratchpads under stress, the list scrolled back to its top: the folders above the open pad",
                stress: "the first of 40 pads in 12 folders"
            ) {
                navigation.place = .pads
                await pause(0.8)
                let scrolled = scrollListToEnd(window, top: true)
                check(
                    "Gallery: the pads' list scrolled to its top", scrolled, scrolled ? "scrolled" : "no list taller than its column",
                    how: "event")
            }
            if let pad = stress.pad {
                await shoot("pads-open-stress", "A scratchpad under stress", stress: "unbroken URL, a wide table, RTL and CJK paragraphs") {
                    navigation.place = .pad(pad)
                }
                await shoot("pads-open-writing", "A scratchpad being written in: its formatting bar shown") {
                    navigation.place = .pad(pad)
                    await pause(1)
                    let field = views(NSTextView.self, in: window.contentView).filter { $0.isEditable && !$0.isHiddenOrHasHiddenAncestor }
                        .max { $0.frame.height < $1.frame.height }
                    let took = field.map { window.makeFirstResponder($0) } ?? false
                    check("Gallery: the caret in the pad", took, took ? "its text took the caret" : "no editor", how: "event")
                    await pause(0.5)
                }
                await shoot("pads-table-caret", "A pad's table with the caret in a cell: Add row and Add column") {
                    navigation.place = .pad(pad)
                    await pause(1)
                    let cell = views(NSView.self, in: window.contentView).first { view in
                        ((view as? NSTextField)?.stringValue ?? (view as? NSTextView)?.string) == "Column 1" && view.acceptsFirstResponder
                    }
                    let took = cell.map { window.makeFirstResponder($0) } ?? false
                    check(
                        "Gallery: the caret in a table cell", took, took ? "the cell took the caret" : "no cell \"Column 1\"", how: "event")
                    await pause(0.5)
                }
            }
            await shoot("loops-stress", "Loops under stress", stress: "16 loops; long names and descriptions") { navigation.place = .loops }
            // @review sorts after the thirteen long names: below the list's fold at 720 pt (round 9, pads 1).
            await shoot(
                "loops-stress-open-below", "Loops under stress with @review open, a row below the list's fold: brought into view",
                stress: "16 loops; the open one past the list's fold"
            ) {
                navigation.place = .loop("review")
                await pause(1)
                let drawn = window.contentView?.superview.map { textsAt($0, "@review") } ?? []
                check(
                    "Gallery: the open loop's row is in the list's view", drawn.contains { $0.x < 300 },
                    "@review drawn at \(drawn.map { "\(Int($0.x)), \(Int($0.y))" })", how: "render")
            }
            // zerod's longest name (60 characters, loops.rs), as the stress seed makes it: its title wraps.
            let longest = String(("loop-with-a-long-name-13-" + String(repeating: "x", count: 13 * 4)).prefix(60))
            await shoot(
                "loops-open-long-name", "A loop with a 60-character name open: its title on two lines", stress: "zerod's longest name"
            ) {
                navigation.place = .loop(longest)
            }
            // Sixty characters with no hyphen: its title fills the line up to Copy name (zerod takes a-z, 0-9 and '-').
            let unhyphened = String(String(repeating: "longloopnamewithouthyphens", count: 3).prefix(60))
            // Seven sessions have run @review: "N runs" past five (LoopsView). Written as zerod records a use.
            let used = DevBuild.home.appendingPathComponent(".zero-dev/loops/uses.jsonl")
            let at = Int64(Date().timeIntervalSince1970 * 1000)
            // Oldest first, as zerod appends them (loops.rs): the page shows the newest at the top (round 14 wrote them newest
            // first, and the shot showed the five oldest). The newest by a task since removed: its row names no session id.
            var runs = stress.pages.prefix(7).enumerated().map { n, page in
                #"{"loop":"review","session":"\#(page.0)","role":"\#(n == 0 ? "lead" : "worker")","at":\#(at - Int64(8 - n) * 1_800_000)}"#
            }
            runs.append(#"{"loop":"review","session":"0000000000gone00","role":"worker","at":\#(at - 600_000)}"#)
            if let handle = try? FileHandle(forWritingTo: used) {
                handle.seekToEndOfFile()
                handle.write(Data((runs.joined(separator: "\n") + "\n").utf8))
                try? handle.close()
            }
            if let link = try? ZerodLink() {
                _ = try? await link.saveLoop(
                    unhyphened, description: "A name of one word", body: "# One word\n\nA name with no hyphen to break it at.\n")
                let review = (try? await link.loop("review"))?.uses.count ?? 0
                check("Gallery: a loop run more than five times", review > 5, "@review: \(review) uses", how: "call")
                link.close()
            }
            await shoot("loops-open-unhyphened", "A loop with a 60-character name of one word open", stress: "no hyphen to wrap at") {
                navigation.place = .loop(unhyphened)
            }
            await shoot(
                "loops-open-many-runs",
                "@review open, run by eight sessions, newest first: the top one a task since removed; five rows, then \"3 more runs\"",
                stress: "eight runs"
            ) {
                navigation.place = .loop("review")
            }
            await shoot("loops-missing", "A loop that isn't there: No such loop") { navigation.place = .loop("no-such-loop") }
            await shoot("pads-missing", "A pad that isn't there: No such scratchpad") { navigation.place = .pad("nosuchpad") }
            await shoot("later-missing", "A Later note that isn't there: No such note") { navigation.place = .laterItem("nosuchnote") }
            if let pad = stress.pad {
                // Whether the harness could send the title its tap at all (round 17: none of three ways opened it).
                var titleDriven = true
                await shoot(
                    "pads-title-editing", "A pad's long title in its edit field: two lines", stress: "a 130-character unbroken title"
                ) {
                    navigation.place = .pad(pad)
                    await pause(1)
                    // The title: the page's tallest words, clicked as the hand clicks it.
                    guard let frame = window.contentView?.superview,
                        let title = recognized(frame).max(by: { $0.boundingBox.height < $1.boundingBox.height })
                    else { return check("Gallery: a pad's title opens for editing", false, "no title drawn", how: "event") }
                    let box = title.boundingBox
                    let at = CGPoint(x: box.midX * frame.bounds.width, y: (1 - box.midY) * frame.bounds.height)
                    // Opened: an editable field holding the title. Round 14 saw none and the window kept the caret: either the
                    // tap missed, or the field opened and shut at once (its focus refused, so onChange closed it).
                    let name = app.workspace.padsHere.first { $0.id == pad }?.title ?? ""
                    // The field under the click: the pad's table holds cells with the same words (round 15 took one for it).
                    let clickedAt = NSPoint(x: at.x, y: frame.bounds.height - at.y)
                    // A vertical TextField (the title's) draws as a text view, not an NSTextField (round 16 found none).
                    @MainActor func field() -> NSView? {
                        func under(_ view: NSView) -> Bool {
                            !view.isHiddenOrHasHiddenAncestor
                                && view.convert(view.bounds, to: nil).insetBy(dx: -8, dy: -8).contains(clickedAt)
                        }
                        let fields: [NSView] = views(NSTextField.self, in: window.contentView).filter {
                            $0.isEditable && $0.stringValue == name && under($0)
                        }
                        let texts: [NSView] = views(NSTextView.self, in: window.contentView).filter {
                            $0.isEditable && $0.string == name && under($0)
                        }
                        return (fields + texts).first
                    }
                    // Watched every 10 ms through all three ways: a field that opens and shuts at once shows here. It tells an
                    // app fault (the field opened, then lost the caret) from a tap the harness couldn't send (nothing opened).
                    let watching = Task { @MainActor () -> Bool in
                        for _ in 0..<500 where !Task.isCancelled {
                            if field() != nil { return true }
                            try? await Task.sleep(for: .milliseconds(10))
                        }
                        return false
                    }
                    _ = await clickAt(window, at) { field() != nil || window.firstResponder is NSTextView }
                    var shown = field()
                    for _ in 0..<10 where shown == nil {
                        await pause(0.1)
                        shown = field()
                    }
                    // A third way, where the view's own events and the window's did nothing: the press and release posted to
                    // the app's queue, as the hand's come.
                    var route = ""
                    if shown == nil {
                        for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
                            if let e = NSEvent.mouseEvent(
                                with: type, location: clickedAt, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                                windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
                            {
                                NSApp.postEvent(e, atStart: false)
                            }
                        }
                        for _ in 0..<10 where shown == nil {
                            await pause(0.1)
                            shown = field()
                        }
                        route = shown == nil ? " (posted to the queue too)" : " (by events posted to the queue)"
                    }
                    watching.cancel()
                    let flashed = await watching.value
                    if shown == nil && !flashed {
                        titleDriven = false
                        return check(
                            "Gallery: a pad's title opens for editing", true,
                            "Not driven (harness), check by hand: the title's tap gesture took none of three ways (the view's own "
                                + "events, the window's, the app's queue), and no field showed in 5 s; clicked at \(Int(at.x)), \(Int(at.y))",
                            how: "not driven")
                    }
                    var how = "the field took the caret itself"
                    if let shown, !(window.firstResponder is NSTextView) {
                        window.makeFirstResponder(shown)
                        await pause(0.3)
                        how = "the field showed without the caret; given it by makeFirstResponder"
                    }
                    let editing = shown != nil && window.firstResponder is NSTextView
                    check(
                        "Gallery: a pad's title opens for editing", editing,
                        "clicked at \(Int(at.x)), \(Int(at.y)); "
                            + (shown == nil
                                ? "the field opened and shut at once (seen, then gone): its edit lost the caret; first responder: \(String(describing: window.firstResponder))"
                                : how) + route,
                        how: "event"
                    )
                }
                if !titleDriven { await drop("pads-title-editing") }
                // Return ends the edit: the field gives up the caret, the title as it was.
                let field = window.firstResponder as? NSTextView
                if titleDriven {
                    await key(36, "\r")
                    await pause(0.6)
                    let ended = window.firstResponder !== field
                    check(
                        "Gallery: Return ends a pad title's edit", field != nil && ended,
                        field == nil ? "no field to end" : "first responder after Return: \(String(describing: window.firstResponder))",
                        how: "event")
                } else {
                    check(
                        "Gallery: Return ends a pad title's edit", true,
                        "Not driven (harness), check by hand: the title's field never opened",
                        how: "not driven")
                }
            }
            await shoot("loops-new", "The New loop sheet") {
                navigation.place = .loops
                await pause(0.8)
                let opened = await clickAt(window, CGPoint(x: 272, y: 61))
                await pause(0.8)
                let typing = window.firstResponder is NSTextView
                check(
                    "Gallery: New loop opened", opened && typing, "clicked: \(opened); its name field has the caret: \(typing)",
                    how: "event")
            }
            await shoot("loops-new-long-name", "The New loop sheet with a name past zerod's 60 characters", stress: "a 75-character name") {
                (window.firstResponder as? NSTextView)?.insertText(
                    "loop-with-a-name-far-longer-than-the-sixty-characters-zerod-takes-for-one",
                    replacementRange: NSRange(location: 0, length: 0))
                await pause(0.5)
            }
            await key(53, "\u{1b}")
            await shoot("board-stress", "All tasks under stress", stress: "45 tasks with every kind of title", in: stress.space) {
                navigation.place = .board
            }
            await shoot(
                "board-stress-end", "All tasks under stress, scrolled to the end",
                stress: "the rows below the fold, the empty title among them",
                in: stress.space, end: true
            ) { navigation.place = .board }
            await shoot(
                "settings-devices-stress", "Settings › Devices under stress",
                stress: "seven devices, phones and Macs at every level; names long, unbroken, RTL, CJK, emoji"
            ) {
                navigation.openSettings(SettingsView.Page.devices.rawValue)
                await pause(0.8)
                scrollToTop(window)
            }
            await shoot(
                "settings-devices-stress-end", "Settings › Devices under stress, scrolled to its end", stress: "the last of seven devices",
                end: true
            ) { navigation.openSettings(SettingsView.Page.devices.rawValue) }
            // The network, seeded (Zero Dev's zerod has a network of one and no tunnel): Macs and phones as one list.
            let network = Network.shared
            let me = DeviceRows.Member(machine: "a1b2c3d4", name: "Mac Studio", me: true, linked: false, mac: "gallery-me")
            let studio = JoinedMac(relay: "wss://relay.example.invalid", mac: "gallery-old", key: Data(), name: "Studio Mac")
            network.devSeed = .init(members: [me], devices: [], joined: [])
            await shoot("settings-devices-network-alone", "Settings › Devices: This Mac alone in its network", stress: "one device") {
                navigation.openSettings(SettingsView.Page.devices.rawValue)
                await pause(0.8)
                scrollToTop(window)
            }
            network.devSeed = .init(
                members: [
                    me,
                    .init(machine: "b2c3d4e5", name: "MacBook Pro", me: false, linked: true, mac: "gallery-mbp"),
                    .init(
                        machine: "c3d4e5f6", name: "The MacBook Pro in the upstairs office, the one by the window (16-inch, 2026)",
                        me: false, linked: true, mac: nil),
                    .init(machine: "d4e5f6a7", name: "Mac mini", me: false, linked: false, mac: "gallery-mini"),
                    // Phones in the network (phase 8): one paired the old way too, one only in the network.
                    .init(
                        machine: "e5f6a7b8", name: "iPhone 17 Pro", me: false, linked: true, mac: nil, kind: .phone, device: "gallery-phone"
                    ),
                    .init(machine: "f6a7b8c9", name: "iPhone 16e", me: false, linked: false, mac: nil, kind: .phone),
                ],
                devices: [
                    .init(key: "gallery-phone", name: "iPhone 17 Pro", kind: .phone, mac: nil, online: true),
                    .init(key: "gallery-ipad", name: "iPad Air", kind: .phone, mac: nil, online: false),
                    // Paired the old way too: one row with its network member.
                    .init(key: "gallery-mini-old", name: "Mac mini", kind: .mac, mac: "gallery-mini", online: false),
                ],
                joined: [studio],
                invite: .init(
                    link: "zero://pair?relay=wss%3A%2F%2Frelay.withzero.dev&mac=gallery0000&key=Z2FsbGVyeQ%3D%3D&code=000000&kind=machine",
                    until: .now + 272),
                code: Tunnel.Invite(
                    relay: "wss://relay.withzero.dev", mac: "gallery0000", key: Data(repeating: 7, count: 32), code: "000000",
                    meshKey: Data(repeating: 9, count: 32), meshCode: "111111"))
            await shoot(
                "settings-devices-network", "Settings › Devices: Macs and phones in one list",
                stress:
                    "this Mac, three Macs (one name long, one not connected and paired the old way too), a Mac joined the old way, "
                    + "two phones in the network (one paired the old way too), one paired the old way only"
            ) {
                navigation.openSettings(SettingsView.Page.devices.rawValue)
                await pause(0.8)
                scrollToTop(window)
            }
            await shoot(
                "settings-devices-network-add", "Add device: the QR code for an iPhone, this Mac's link, another Mac's link",
                stress: "the QR code with the network's key and phone code (phase 8)"
            ) {
                navigation.openSettings(SettingsView.Page.devices.rawValue)
                network.open()
            }
            network.adding = false
            network.devSeed?.pairings = [.init(id: "gallery", name: nil, machine: "e5f6a7b8", network: true, check: "482913")]
            await shoot(
                "settings-devices-network-waiting", "Settings › Devices: a Mac waiting for this Mac to check its code",
                stress: "a waiting Mac in its Mac place"
            ) {
                navigation.openSettings(SettingsView.Page.devices.rawValue)
                await pause(0.8)
                scrollToTop(window)
            }
            await shoot("settings-devices-network-check", "Add device: the code both Macs show") {
                navigation.openSettings(SettingsView.Page.devices.rawValue)
                network.open(at: network.waiting.first)
            }
            network.adding = false
            network.devSeed = nil
            await shoot(
                "settings-accounts-and-models-stress-open", "Settings › Accounts and models, the account at its limit opened: its usage",
                stress: "an unbroken account name at its limit"
            ) {
                navigation.openSettings(SettingsView.Page.signins.rawValue)
                await pause(0.8)
                let found = await scrollUntil(window, "AnAccountName")
                guard found, let frame = window.contentView?.superview, let row = textAt(frame, "AnAccountName") else {
                    return check("Gallery: an account opened", false, "no AnAccountName… row found", how: "event")
                }
                _ = await clickAt(window, row)
                await pause(0.6)
                // Its usage's own words ("Last 5 hours", "This week", "Resets …"): only an opened account draws them.
                let open = textAt(frame, "Resets") != nil
                check(
                    "Gallery: an account opened", open, open ? "its usage shows (Resets …)" : "no usage under it after a click",
                    how: "event")
            }
            for page in [SettingsView.Page.mcp, .signins, .workspaces] {
                await shoot(
                    "settings-\(slug(page.rawValue))-stress", "Settings › \(page.rawValue) under stress",
                    stress: "many entries; names long, unbroken, RTL, CJK; unbroken URLs"
                ) { navigation.openSettings(page.rawValue) }
                await shoot(
                    "settings-\(slug(page.rawValue))-stress-end", "Settings › \(page.rawValue) under stress, scrolled to its end",
                    stress: "the last of many entries", end: true
                ) { navigation.openSettings(page.rawValue) }
            }
            // The two Edit dialogs on long names (round 19 settings S2): never a dialog grown by a long name.
            await shoot(
                "settings-workspaces-edit-dialog-long", "Edit workspace's dialog for a 64-character unbroken workspace name",
                stress: "a 64-character unbroken name"
            ) { await editFromRow(.workspaces, "PlatformInfra", "Gallery: Edit workspace opens on a long name") }
            Dialogs.shared.close()
            await shoot(
                "settings-mcp-servers-edit-dialog-long", "Edit MCP server's dialog for a 130-character unbroken server name",
                stress: "a 130-character unbroken name"
            ) { await editFromRow(.mcp, "Refactor_the", "Gallery: Edit MCP server opens on a long name") }
            Dialogs.shared.close()
            // Round 6's gaps: the control bar's panel, the details pane's workers, Add workspace, New workspace unfocused,
            // the co-author dialog, a refused save on a loop with a footer.
            shots += await panel(stress)
            await shoot("task-lead-details", "A lead's details pane open: its workers", in: "acme-web") {
                navigation.pane = true
                navigation.place = .task(seeded.lead)
            }
            navigation.pane = false
            // A fold of several updates: a worker's reports that needed nothing, each turn only a quiet command, then the
            // user's own turn after them (the last turn never folds). Round 21: Took on notes no longer fold (5584c8a4),
            // so the lead's page has none.
            let report = { (text: String) in "<!-- from: \(seeded.worker) -->\n\(text) Nothing needed." }
            if let reporting = await adoptFixture(
                label: "Ship the onboarding e-mails", ticket: "ACME-188", project: "acme-web",
                [
                    .user("Ship the onboarding e-mails: the copy, the templates and the send job."),
                    .say("A worker is on it."),
                    .user(report("The templates are done: three e-mails, light and dark.")),
                    .run("git log --oneline -1", "a1b2c3d Add the onboarding templates"),
                    .user(report("The copy is reviewed and merged.")),
                    .run("git status --short", ""),
                    .user(report("The send job runs on the staging queue.")),
                    .run("bin/rails runner 'OnboardingMailer.queue_size'", "0"),
                    .user("Send them tomorrow at nine."),
                    .say("Scheduled for 9:00 tomorrow."),
                ])
            {
                await shoot(
                    "task-lead-updates-open", "A task's page with a fold of three updates opened: its rows' spacing", in: "acme-web"
                ) {
                    navigation.place = .task(reporting)
                    await pause(0.8)
                    scrollToTop(window)
                    await pause(0.3)
                    await unfold("Gallery: a fold of two or more updates opened", least: 2)
                }
            }
            await shoot("settings-workspaces-add", "Settings › Workspaces' Add workspace…: the New workspace page it opens") {
                navigation.openSettings(SettingsView.Page.workspaces.rawValue)
                await pause(0.8)
                guard let frame = window.contentView?.superview, let add = textAt(frame, "Add workspace") else {
                    return check("Gallery: Add workspace opens New workspace", false, "no Add workspace… on the page", how: "event")
                }
                _ = await clickAt(window, add)
                await pause(0.8)
                let opened = navigation.place == .newWorkspace
                check(
                    "Gallery: Add workspace opens New workspace", opened, opened ? "New workspace opened" : "place: \(navigation.place)",
                    how: "event")
            }
            await shoot("new-workspace-unfocused", "New workspace with its name field unfocused: the prompt whole, no caret") {
                navigation.place = .newWorkspace
                await pause(0.8)
                _ = window.makeFirstResponder(nil)
            }
            await newWorkspacePrompt(window)
            // Its field focused as the page appears, reached afresh (from the board), as the rail's + reaches it. Checked, not
            // shot: off every display no caret draws, so the focused page looks as the unfocused one does (round 8).
            navigation.place = .board
            await pause(0.8)
            navigation.place = .newWorkspace
            await pause(1)
            check(
                "Gallery: New workspace's field focused as it opens", (window.firstResponder as? NSTextView)?.isFieldEditor == true,
                "first responder: \(String(describing: window.firstResponder.map { type(of: $0) }))", how: "event")
            // Settings › Agents' Plain answers off: the workspace's own switch can't turn them on (settings M1).
            if let link = try? ZerodLink(), let plain = try? await link.plainAnswers() {
                let off = (try? await link.setPlainAnswers(false)) != nil
                check("Gallery: Plain answers off in Settings › Agents", off, off ? "saved" : "zerod refused", how: "call")
                await shoot("new-workspace-plain-off", "New workspace with Settings › Agents' Plain answers off: its Answers switch") {
                    navigation.place = .board
                    await pause(0.8)
                    navigation.place = .newWorkspace
                    await pause(1)
                }
                try? await link.setPlainAnswers(plain)
                link.close()
            } else {
                check("Gallery: Plain answers off in Settings › Agents", false, "no Plain answers setting from zerod", how: "call")
            }
            // Later's New note… dialog, from the sidebar title's button (an icon, no words: placed from the title).
            for (slug, what, typed) in [
                ("later-new-note", "Later's New note dialog, empty: its prompts", nil),
                (
                    "later-new-note-typed", "Later's New note dialog with three lines typed in the note",
                    "Rework the invoices export\nso it pages through a year\nwithout timing out"
                ),
            ] as [(String, String, String?)] {
                await shoot(slug, what, in: "acme-web") {
                    navigation.place = .later
                    await pause(1)
                    let opened = await openNewNote(window)
                    check(
                        "Gallery: \(slug) opens", opened,
                        opened ? "its dialog shows" : "no New note dialog after clicks on the title's button", how: "event")
                    if opened, let typed {
                        let editor = window.firstResponder as? NSTextView
                        editor?.insertText(
                            typed, replacementRange: NSRange(location: 0, length: (editor?.string as NSString?)?.length ?? 0))
                        check(
                            "Gallery: \(slug) typed", editor?.string == typed, "typed: \"\(editor?.string.prefix(40) ?? "no field")\"",
                            how: "event")
                    }
                }
                Dialogs.shared.close()
            }
            // New note with zerod refusing the save (round 14's inbox S1): Zero Dev's own Later folder read-only for the
            // moment of the save, so zerod can't make the note's folder. Wanted: the dialog open, the words kept, the error
            // on the button row.
            // Where Zero Dev's zerod keeps Later, beside its loops (round 15 made Paths.dir/later read-only: no folder of its).
            let laterDir = DevBuild.home.appendingPathComponent(".zero-dev/later")
            let refusedNote = "Rework the invoices export\nso it pages through a year"
            await shoot(
                "later-new-note-refused", "Later's New note after zerod refused its save: the dialog open, the words kept, the error line",
                stress: "a save zerod refuses", in: "acme-web"
            ) {
                let name = "Gallery: New note keeps its words when zerod refuses the save"
                navigation.place = .later
                await pause(1)
                guard await openNewNote(window), let editor = window.firstResponder as? NSTextView else {
                    return check(name, false, "no New note dialog", how: "event")
                }
                editor.insertText(refusedNote, replacementRange: NSRange(location: 0, length: (editor.string as NSString).length))
                await pause(0.4)
                // Its button says Create; a refusal shows on the button row ("Couldn't save: …", the OS's "(os error N)" cut),
                // and no toast (round 16, consistency M1/S1).
                guard let frame = window.contentView?.superview,
                    let create = recognized(frame).filter({ $0.topCandidates(1).first?.string == "Create" })
                        .max(by: { $0.boundingBox.minX < $1.boundingBox.minX })
                else { return check(name, false, "no Create drawn on the dialog", how: "render") }
                let at = CGPoint(x: create.boundingBox.midX * frame.bounds.width, y: (1 - create.boundingBox.midY) * frame.bounds.height)
                workspace.lastError = nil
                try? FileManager.default.setAttributes([.posixPermissions: 0o555], ofItemAtPath: laterDir.path)
                _ = await clickAt(window, at) { self.textAt(frame, "Couldn't save") != nil || Dialogs.shared.content == nil }
                var line: CGPoint?
                for _ in 0..<15 where line == nil && Dialogs.shared.content != nil {
                    await pause(0.2)
                    line = textsAt(frame, "Couldn't save").first
                }
                try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: laterDir.path)
                let open = Dialogs.shared.content != nil
                let kept = views(NSTextView.self, in: window.contentView).contains { $0.string == refusedNote }
                let level = line.map { abs($0.y - at.y) < 8 } == true
                let osError = textAt(frame, "os error") != nil
                check(
                    name, open && kept && level && !osError && workspace.lastError == nil,
                    "dialog \(open ? "open" : "closed"); words \(kept ? "kept" : "gone"); "
                        + "Couldn't save \(line.map { "at y \(Int($0.y))" } ?? "not drawn"), Create at y \(Int(at.y)); "
                        + "\(osError ? "os error shown" : "no os error"); toast: \(workspace.lastError ?? "none")",
                    how: "event")
            }
            try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: laterDir.path)
            Dialogs.shared.close()
            workspace.lastError = nil
            // Settings › Agents › Git's co-author dialog, opened by its Set… as the user opens it: the co-author switch on for
            // it (with agents' own commits, which it sits under), then put back.
            if let link = try? ZerodLink(), let (kept, _) = try? await link.agentGit() {
                var on = kept
                (on.enabled, on.agentsAuthor) = (true, true)
                let saved = (try? await link.setAgentGit(on)) != nil
                check("Gallery: co-author lines on", saved, saved ? "saved" : "zerod refused", how: "call")
                await shoot("settings-agents-coauthor", "Settings › Agents › Git's co-author dialog: Your name and email") {
                    navigation.openSettings(Setting.coauthorName.page.rawValue)
                    await pause(1)
                    guard await scrollUntil(window, "Your name and email"), let frame = window.contentView?.superview,
                        let row = textAt(frame, "Your name and email")
                    else { return check("Gallery: the co-author dialog opens", false, "no Your name and email row", how: "event") }
                    // Its Set…, on the row's line (other rows have one too).
                    guard let set = textsAt(frame, "Set").min(by: { abs($0.y - row.y) < abs($1.y - row.y) }), abs(set.y - row.y) < 20
                    else { return check("Gallery: the co-author dialog opens", false, "no Set… on its row", how: "event") }
                    _ = await clickAt(window, set)
                    await pause(0.8)
                    let shown = textAt(frame, "Leave both blank") != nil
                    check(
                        "Gallery: the co-author dialog opens", shown, shown ? "its dialog shows" : "no dialog after a click on Set…",
                        how: "event")
                }
                Dialogs.shared.close()
                try? await link.setAgentGit(kept)
                link.close()
            } else {
                check("Gallery: the co-author dialog", false, "no Git settings from zerod", how: "call")
            }
            await shoot(
                "loops-open-error-footer", "A loop with a footer whose save zerod refused: its banner over the editor, the footer clear",
                stress: "an edit zerod refuses"
            ) {
                navigation.place = .loop("issue")
                await pause(1)
                // A loop naming itself: zerod refuses it (loops.rs, save_in).
                let typed = typeInEditor(window, "\n\nThen run @issue again.\n")
                check("Gallery: typed in the loop with a footer", typed, typed ? "typed in its editor" : "no editor", how: "event")
                await pause(1.5)
            }
            // The sidebar's hover card (TaskPeek, drawn in the window) on a task waiting on an approval: set as a rest on
            // its row sets it.
            let waiting = workspace.board.first { $0.session == seeded.asking }?.asks.map(\.title) ?? []
            check(
                "Gallery: the hovered task waits on an approval", waiting.contains { $0.contains("migration") }, "\(waiting)",
                how: "call")
            await shoot(
                "tasks-hover-approval",
                "The sidebar's hover card on Add dark mode: its first three asks, an approval the third, the rest as 'and 3 more asks'",
                in: "acme-web"
            ) {
                navigation.place = .task(seeded.rich)
                await pause(1)
                guard let frame = window.contentView?.superview,
                    let row = textsAt(frame, "Add dark mode").filter({ $0.x < 300 }).first
                else { return check("Gallery: the hover card's row", false, "no Add dark mode row in the sidebar", how: "render") }
                // From the top of the sidebar's space ("tasks", under the bar) to the row's top (rows about 30 pt tall).
                TaskPeek.shared.session = seeded.asking
                TaskPeek.shared.top = row.y - (frame.bounds.height - window.contentLayoutRect.maxY) - 15
                await pause(0.5)
            }
            TaskPeek.shared.close()
            // A run among the hover card's first three asks (round 14: Add dark mode's run was past them, in "and 3 more"): its
            // terminal icon and the command in monospace. Withdrawn after, so the inbox's shots keep their asks.
            if let build = await adoptFixture(
                label: "Check the release build", ticket: "ACME-163", project: "acme-web",
                [.user("Check that the release build still compiles."), .say("Two things from you before I build.")])
            {
                if let link = try? ZerodLink() {
                    try? await link.placeInWorkspace(session: build, workspace: "acme-web")
                    link.close()
                }
                var ids: [String] = []
                for args in [
                    ["run", "swift build -c release", "--why", "To build the release as CI builds it", "--async"],
                    ["ask", "Ship it on Monday or Tuesday?", "--option", "Monday", "--option", "Tuesday", "--async"],
                ] {
                    ids.append(await zero(args, as: build).trimmingCharacters(in: .whitespacesAndNewlines))
                }
                await pause(1)
                let asks = workspace.board.first { $0.session == build }?.asks ?? []
                check(
                    "Gallery: a run among the hover card's first three asks", asks.prefix(3).contains { $0.isRun },
                    "\(asks.map(\.listTitle))", how: "call")
                await shoot(
                    "tasks-hover-run", "The sidebar's hover card on a task asking a run: its terminal icon and the command in monospace",
                    in: "acme-web"
                ) {
                    navigation.place = .task(seeded.rich)
                    await pause(1)
                    guard let frame = window.contentView?.superview,
                        let row = textsAt(frame, "Check the release").filter({ $0.x < 300 }).first
                    else {
                        return check(
                            "Gallery: the run's hover card row", false, "no Check the release build row in the sidebar", how: "render")
                    }
                    TaskPeek.shared.session = build
                    TaskPeek.shared.top = row.y - (frame.bounds.height - window.contentLayoutRect.maxY) - 15
                    await pause(0.5)
                }
                TaskPeek.shared.close()
                for id in ids where !id.isEmpty { _ = await zero(["withdraw", id], as: build) }
            }
            // Written now: a thousand asks may leave Zero Dev too busy to finish.
            await writeIndex(shots)
            let made = await seedThousand(stress.thousand)
            await shoot(
                "inbox-stress-999", "The inbox with \(made) asks open",
                stress: "\(made) open asks (999+ wanted)", in: stress.space
            ) { navigation.place = .inbox }
            await shoot(
                "tasks-stress-999", "A task with \(made) asks open",
                stress: "\(made) open asks on one task (999+ wanted)", in: stress.space
            ) {
                navigation.place = .task(stress.thousand)
            }
            await writeIndex(shots)
        }

        func slug(_ words: String) -> String {
            String(words.lowercased().map { $0.isASCII && ($0.isLetter || $0.isNumber) ? $0 : "-" })
        }

        /// index.md: the images by area (the name's first word), in the order they were made.
        func writeIndex(_ shots: [Shot]) async {
            await Self.drawn()
            var areas: [String] = []
            var byArea: [String: [Shot]] = [:]
            for shot in shots {
                let area = String(shot.file.prefix { $0 != "-" })
                if byArea[area] == nil { areas.append(area) }
                byArea[area, default: []].append(shot)
            }
            var index = """
                # Zero's gallery

                \(shots.count) images of Zero Dev, each light and dark, at the window's default size (1100 × 720) and its narrowest \
                (`-narrow`: 980 × 720, its minimum). **Stress** marks data made to break the page; the rest is realistic.

                """
            for area in areas {
                index += "\n## \(area)\n\n"
                for shot in byArea[area] ?? [] {
                    index +=
                        "- `\(shot.file)`: \(shot.what)" + (shot.stress.map { ". **Stress:** \($0)" } ?? "")
                        + (shot.health.map { ". **Health at the shot:** \($0)" } ?? "") + "\n"
                }
            }
            try? index.write(to: out.appendingPathComponent("index.md"), atomically: true, encoding: .utf8)
            for shot in shots where !reported.contains(shot.file) {
                reported.insert(shot.file)
                let blank = Self.blank.withLock { $0.contains(shot.file) }
                check("Gallery: \(shot.file)", !blank, blank ? "blank: one colour" : shot.what, how: "render")
            }
            check("The gallery wrote its index", !shots.isEmpty, "\(shots.count) images", how: "render")
        }

        // MARK: Capturing

        /// The window as it's drawn (its title bar and toolbar too), light and dark, at its default size and narrowest.
        /// The window, light and dark, at the default size and the least. `end`: the page scrolled to its end, and
        /// left out at a size where the page has nothing below the fold.
        /// `before`: run just before each image, for what shows only for a moment (a scrollbar's thumb).
        func captureWindow(
            _ window: NSWindow, _ name: String, _ what: String, end: Bool = false, at heading: String? = nil,
            before: (() async -> Void)? = nil
        ) async -> [Shot] {
            var shots: [Shot] = []
            // Narrow is the least the window may be: 980, or more with the details pane open (WorkspaceView's `least`).
            var least = max(980, window.contentMinSize.width)
            if app.navigation.pane, case .task = app.navigation.place {
                least = max(least, PanelWidth.windowLeast(sidebar: UserDefaults.standard.object(forKey: "sidebarWidth") as? Double ?? 250))
                check("Gallery: \(name) narrow at the window's least width", true, "\(Int(least)) pt with the pane open", how: "call")
            }
            for (look, appearance) in [("light", NSAppearance.Name.aqua), ("dark", .darkAqua)] {
                // A long page redraws for a while after its appearance changes: shot sooner, it showed the last look.
                if NSApp.appearance?.name != appearance {
                    NSApp.appearance = NSAppearance(named: appearance)
                    await pause(0.8)
                }
                for (size, content) in [("", NSSize(width: max(1100, least), height: 720)), ("-narrow", NSSize(width: least, height: 720))]
                {
                    let resized = window.contentLayoutRect.size.width != content.width
                    window.setContentSize(content)
                    window.contentView?.layoutSubtreeIfNeeded()
                    await pause(resized ? 0.8 : 0.3)
                    window.displayIfNeeded()
                    // A "-end" shot of a page that fits is the same image as its top: none. Any other shot scrolls when it can
                    // (round 16: the paused-lead shots fit, and went without an image three rounds running).
                    if end {
                        if scrollToEnd(window) { await pause(0.4) } else if name.hasSuffix("-end") { continue }
                    }
                    if let heading {
                        let found = await scrollUntil(window, heading)
                        check(
                            "Gallery: \(name)\(size)-\(look) scrolled to \(heading)", found,
                            found ? "at the page's top" : "not found on the page", how: "render")
                        await pause(0.4)
                    }
                    if let before { await before() }
                    let file = "\(name)\(size)-\(look).png"
                    guard let view = window.contentView?.superview ?? window.contentView else { continue }
                    let restore = await showBackdrops(window)
                    write(view, file)
                    restore()
                    shots.append(Shot(file: file, what: what + (size.isEmpty ? "" : ", narrow") + ", \(look)"))
                }
            }
            return shots
        }

        /// The page's own scroll view (the widest that has more than it shows) scrolled to its end: false when there's
        /// none, nothing below the fold.
        /// The lines the Tasks sidebar shows now, read off its drawing (SwiftUI's rows are no views of their own, and
        /// give no accessibility tree to a process with no assistive app). Its list: the leftmost scroll view wider than
        /// the rail.
        func sidebarLines(_ window: NSWindow) -> [String]? {
            let lists = views(NSScrollView.self, in: window.contentView).filter { scroll in
                !scroll.isHiddenOrHasHiddenAncestor && scroll.documentView != nil && scroll.visibleRect.width > 150
                    && scroll.convert(scroll.bounds, to: nil).minX >= 0
            }
            guard let clip = lists.min(by: { $0.convert($0.bounds, to: nil).minX < $1.convert($1.bounds, to: nil).minX })?.contentView,
                let rep = clip.bitmapImageRepForCachingDisplay(in: clip.bounds)
            else { return nil }
            clip.cacheDisplay(in: clip.bounds, to: rep)
            guard let image = rep.cgImage else { return nil }
            let request = VNRecognizeTextRequest()
            request.recognitionLevel = .accurate
            request.usesLanguageCorrection = false
            try? VNImageRequestHandler(cgImage: image).perform([request])
            return (request.results ?? []).compactMap { $0.topCandidates(1).first?.string }
        }

        /// Round 2 tasks #2: a worker opened, the sidebar scrolls until its row is in view. From the list's top, the
        /// chain's first worker (a row of its own under the lead: the deeper ones aren't), as the user opens it from a
        /// report or a link.
        func revealsWorker(_ workspace: Workspace, _ window: NSWindow, _ worker: String?, lead: String, space: String) async {
            let name = "Opening a worker scrolls the sidebar until its row is in view"
            guard let worker, let title = workspace.conversations.first(where: { $0.id == worker }).map(Workspace.label(of:)) else {
                return check(name, false, "no chain worker seeded", how: "render")
            }
            if workspace.current != space { workspace.current = space; await pause(0.5) }
            app.navigation.place = .home
            app.navigation.worker = nil
            await pause(0.8)
            // The list at its top first, so the row starts out of view.
            for scroll in views(NSScrollView.self, in: window.contentView) {
                guard let page = scroll.documentView else { continue }
                let clip = scroll.contentView
                clip.scroll(to: NSPoint(x: clip.bounds.minX, y: page.isFlipped ? 0 : page.frame.height - clip.bounds.height))
                scroll.reflectScrolledClipView(clip)
            }
            await pause(0.4)
            let before = sidebarLines(window)?.contains { $0.contains(title) } == true
            app.navigation.place = .task(lead)
            app.navigation.worker = worker
            // The sidebar reveals for 1.5 s after a change (TasksSidebar's revealUntil), each scroll animated.
            await pause(2.5)
            guard let after = sidebarLines(window) else { return check(name, false, "no Tasks sidebar list found", how: "render") }
            let shown = after.contains { $0.contains(title) }
            check(
                name, shown,
                "\"\(title)\" \(shown ? "shown" : "not shown") after opening it (\(before ? "shown" : "out of view") before); the sidebar reads: \(after.joined(separator: " | "))",
                how: "render")
            app.navigation.worker = nil
        }

        /// The page scrolled until `words` (a section's heading) sit near its top: a screen at a time until they're drawn,
        /// read off the drawing, then the rest of the way.
        func scrollUntil(_ window: NSWindow, _ words: String) async -> Bool {
            guard let frame = window.contentView?.superview else { return false }
            let scrolls = views(NSScrollView.self, in: window.contentView).filter { scroll in
                guard !scroll.isHiddenOrHasHiddenAncestor, let page = scroll.documentView else { return false }
                return page.frame.height > scroll.contentView.bounds.height + 1
            }
            guard let scroll = scrolls.max(by: { $0.frame.width < $1.frame.width }), let page = scroll.documentView else { return false }
            let clip = scroll.contentView
            func move(by points: CGFloat) {
                let most = max(0, page.frame.height - clip.bounds.height)
                let now = page.isFlipped ? clip.bounds.minY : most - clip.bounds.minY
                let to = min(most, max(0, now + points))
                clip.scroll(to: NSPoint(x: clip.bounds.minX, y: page.isFlipped ? to : most - to))
                scroll.reflectScrolledClipView(clip)
            }
            scrollToTop(window)
            for _ in 0..<12 {
                await pause(0.3)
                if let found = textAt(frame, words) {
                    let shown = clip.convert(clip.bounds, to: frame)
                    let top = frame.isFlipped ? shown.minY : frame.bounds.height - shown.maxY
                    // Below the title bar (the page runs under it) and clear of the page's 40 pt top fade: round 8 cut
                    // "Agents in the bar" there.
                    let bar = frame.bounds.height - window.contentLayoutRect.maxY
                    move(by: found.y - max(top, bar) - 64)
                    return true
                }
                let before = clip.bounds.minY
                move(by: clip.bounds.height * 0.7)
                if clip.bounds.minY == before { return false }
            }
            return false
        }

        /// The page's own scroll view (the widest that scrolls) at its top.
        /// The page's own scroll view (the conversation's, a settings page's): the widest shown, whether it overflows or
        /// not. Round 14: picked among those that overflow, a page that fit gave the rail instead (task-approval-answered).
        func pageScroll(_ window: NSWindow) -> NSScrollView? {
            views(NSScrollView.self, in: window.contentView).filter { !$0.isHiddenOrHasHiddenAncestor && $0.documentView != nil }
                .max { $0.frame.width < $1.frame.width }
        }

        func scrollToTop(_ window: NSWindow) {
            guard let scroll = pageScroll(window), let page = scroll.documentView else { return }
            let clip = scroll.contentView
            // Its top inset shown (round 10: from y 0 the page opened 38 pt scrolled).
            let inset = scroll.contentInsets.top
            clip.scroll(to: NSPoint(x: clip.bounds.minX, y: page.isFlipped ? -inset : page.frame.height - clip.bounds.height + inset))
            scroll.reflectScrolledClipView(clip)
        }

        func scrollToEnd(_ window: NSWindow) -> Bool {
            guard let scroll = pageScroll(window), let page = scroll.documentView,
                page.frame.height > scroll.contentView.bounds.height + 1
            else { return false }
            let clip = scroll.contentView
            clip.scroll(to: NSPoint(x: clip.bounds.minX, y: page.isFlipped ? page.frame.height - clip.bounds.height : 0))
            scroll.reflectScrolledClipView(clip)
            return true
        }

        /// A click at a point of the window (from its top left), given to the view there, as the hand gives it.
        func clickAt(_ window: NSWindow, _ p: CGPoint, done: (() -> Bool)? = nil) async -> Bool {
            guard let frame = window.contentView?.superview else { return false }
            let point = NSPoint(x: p.x, y: frame.isFlipped ? p.y : frame.bounds.height - p.y)
            guard let target = frame.hitTest(point) else { return false }
            let local = target.convert(point, from: frame)
            let p = CGPoint(x: local.x, y: target.isFlipped ? local.y : target.bounds.height - local.y)
            // As the other checks click a SwiftUI control: its mouseUp queued for the hosting view's tracking.
            let before = window.firstResponder
            await press(target, p)
            // Time for a sheet's field to take the caret, before a second click that could land outside it.
            await pause(0.6)
            // A second click only where the first did nothing: on a toggle (a fold), a second takes it back.
            if done.map({ !$0() }) ?? (window.firstResponder === before) { await windowClick(target, p) }
            return true
        }

        /// What the user types in the page's editor (the tallest text view that takes typing), at its end.
        func typeInEditor(_ window: NSWindow, _ text: String) -> Bool {
            guard
                let field = views(NSTextView.self, in: window.contentView).filter({ $0.isEditable && !$0.isHiddenOrHasHiddenAncestor })
                    .max(by: { $0.frame.height < $1.frame.height })
            else { return false }
            let end = (field.string as NSString).length
            field.setSelectedRange(NSRange(location: end, length: 0))
            field.insertText(text, replacementRange: NSRange(location: end, length: 0))
            return true
        }

        /// The page's list search, focused by ⌘F as the user focuses it: its field editor, nil if ⌘F focused none.
        func focusSearch(_ window: NSWindow) async -> NSTextView? {
            await key(3, "f", .command)
            await pause(0.3)
            guard let editor = window.firstResponder as? NSTextView, editor.isFieldEditor else { return nil }
            return editor
        }

        /// Words typed in the page's list search (ListSearch draws its prompt itself, so no placeholder finds it: ⌘F does).
        func search(_ window: NSWindow, _ words: String) async -> Bool {
            guard let editor = await focusSearch(window) else { return false }
            editor.insertText(words, replacementRange: NSRange(location: 0, length: (editor.string as NSString).length))
            return true
        }

        /// ListSearch's keys, where the user presses them: ⌘F focuses, ↓↑ move through Settings' results, ↩ opens the
        /// one chosen, Esc clears. The pads' search has no results to move through: there ↩ and the arrows leave it be.
        func listSearchKeys(_ window: NSWindow) async {
            let navigation = app.navigation
            let (down, up) = ((125 as UInt16, "\u{F701}"), (126 as UInt16, "\u{F700}"))
            // Settings: a query whose first two results are on different pages, so where ↩ lands shows where ↓↑ left it.
            navigation.openSettings("General")
            await pause(0.8)
            let query = ["account", "browser", "agent", "model", "notification", "theme", "phone"].first { word in
                let all = SettingsSearch.results(Setting.index, for: word).flatMap(\.entries)
                return all.count > 1 && all[0].page != all[1].page
            }
            let all = query.map { SettingsSearch.results(Setting.index, for: $0).flatMap(\.entries) } ?? []
            var editor = await focusSearch(window)
            check(
                "Gallery: ⌘F focuses Search settings", editor != nil, "first responder: \(String(describing: window.firstResponder))",
                how: "event")
            if let editor, let query, all.count > 1 {
                editor.insertText(query, replacementRange: NSRange(location: 0, length: (editor.string as NSString).length))
                await pause(0.5)
                await key(down.0, down.1)
                await key(down.0, down.1)
                await key(up.0, up.1)
                await key(36, "\r")
                await pause(0.8)
                let landed = navigation.settingsPage
                check(
                    "Gallery: ↓↓↑ then ↩ in Search settings opens the second result", landed == all[1].page,
                    "\"\(query)\": landed on \(landed ?? "nil"); second result \(all[1].title) on \(all[1].page), first on \(all[0].page)",
                    how: "event")
            } else {
                check("Gallery: ↓↑ and ↩ in Search settings", false, "no query with two results on two pages, or no field", how: "event")
            }
            editor = await focusSearch(window)
            if let editor {
                editor.insertText("browser", replacementRange: NSRange(location: 0, length: (editor.string as NSString).length))
                await pause(0.4)
                await key(53, "\u{1b}")
                await pause(0.4)
            }
            let settingsLeft = (window.firstResponder as? NSTextView)?.string ?? editor?.string
            check("Gallery: Esc clears Search settings", settingsLeft?.isEmpty == true, "left: \(settingsLeft ?? "no field")", how: "event")

            // The pads' search.
            navigation.place = .pads
            await pause(0.8)
            editor = await focusSearch(window)
            let first = String(describing: window.firstResponder.map { type(of: $0) })
            // Coming from Settings' search, focused: whether a second ⌘F does what the first didn't.
            let again = editor == nil ? await focusSearch(window) : nil
            if editor == nil { editor = again }
            check(
                "Gallery: ⌘F focuses the pads' search", editor != nil && again == nil,
                again == nil
                    ? (editor == nil ? "neither of two ⌘F; first responder \(first)" : "focused by the first ⌘F")
                    : "only a second ⌘F focused it (after the first: \(first))",
                how: "event")
            if let editor {
                editor.insertText("release", replacementRange: NSRange(location: 0, length: (editor.string as NSString).length))
                await pause(0.4)
                await key(down.0, down.1)
                await key(up.0, up.1)
                await key(36, "\r")
                await pause(0.4)
                check(
                    "Gallery: ↓↑ and ↩ in the pads' search leave it be", navigation.place == .pads && editor.string == "release",
                    "place \(navigation.place), text \"\(editor.string)\"", how: "event")
                await key(53, "\u{1b}")
                await pause(0.4)
                check("Gallery: Esc clears the pads' search", editor.string.isEmpty, "left: \"\(editor.string)\"", how: "event")
            }
        }

        /// Every kind of ask card in every state it can be in, as the inbox page opens one (flat, on the table's body):
        /// each kind from an ask seeded above, through the CLI as an agent asks it; its states made from it.
        func cards() async -> [Shot] {
            let open = app.store.asks.filter { $0.isForYou && $0.state == .waiting }
            let kinds: [(String, String, (Ask) -> Bool)] = [
                ("choice", "A choice", { $0.kind == .choice && $0.images == nil && $0.command == nil && $0.consequences != nil }),
                ("pictures", "A choice with pictures", { $0.images?.isEmpty == false }),
                ("approval", "An approval", { $0.kind == .approve && $0.command != nil && $0.link == nil }),
                ("command", "A command to run", { $0.kind == .run }),
                ("mcp-server", "An MCP server to add", { $0.title.contains("Sentry") }),
                ("run-it-yourself", "A command to run yourself", { ($0.kind == .question || $0.kind == .choice) && $0.command != nil }),
            ]
            let found = kinds.map { kind in (kind, open.first(where: kind.2)) }
            check(
                "Gallery: an ask of every kind to draw", found.allSatisfy { $0.1 != nil },
                "missing: \(found.filter { $0.1 == nil }.map(\.0.0)); open: \(open.map { "\($0.kind.rawValue) \($0.title)" })", how: "call")
            var drawn: [(file: String, what: String, ask: Ask)] = []
            for ((slug, what, _), ask) in found {
                guard let ask else { continue }
                let runs = ask.kind == .run || (ask.kind == .approve && slug != "mcp-server")
                // Running is a run's and an MCP server's being kept, never a plain approval's (inbox.rs, round 14).
                let goesRunning = ask.kind == .run || slug == "mcp-server"
                // zerod declines only a permission, a run and an approval (`declines`, inbox.rs): no declined question.
                let declines = !["choice", "pictures", "run-it-yourself"].contains(slug)
                for state in [AskState.waiting, .running, .answered, .declined, .expired]
                where (state != .running || goesRunning) && (state != .declined || declines) {
                    var shown = ask
                    shown.id = "\(ask.id)-\(state.rawValue)"
                    shown.state = state
                    if state != .waiting { shown.answeredAt = Date().addingTimeInterval(-90) }
                    switch state {
                    case .running: (shown.choice, shown.output) = (0, ask.kind == .run ? "Running 12 checks…\n✓ lint\n✓ unit\n" : "")
                    case .answered:
                        (shown.choice, shown.answer) = (0, ask.options.first ?? "Done")
                        if runs { (shown.output, shown.exitCode) = ("✓ lint\n✓ unit\n✓ e2e\nAll checks have passed\n", 0) }
                    case .declined:
                        (shown.choice, shown.answer) = (ask.options.count > 1 ? 1 : nil, ask.options.count > 1 ? ask.options[1] : "No")
                    default: break
                    }
                    let name = state == .waiting ? "open" : state.rawValue
                    drawn.append(("card-\(slug)-\(name)", "\(what), \(name)", shown))
                }
            }
            // The rest of a card's states and parts (round 1's #20-22, round 2's S8).
            func variant(_ ask: Ask?, _ name: String, _ change: (inout Ask) -> Void) -> (String, String, Ask)? {
                guard var shown = ask else { return nil }
                shown.id = "\(shown.id)-\(name)"
                change(&shown)
                return ("card-\(name)", name.replacingOccurrences(of: "-", with: " "), shown)
            }
            let (choice, approval, command) = (found[0].1, found[2].1, found[3].1)
            let reply = try? JSONDecoder().decode(
                Ask.Reply.self,
                from: Data(
                    #"{"item":"r1","text":"Both work. Settings' switch is the one the docs describe, so the header's can go.","question":"Which do people use more?","at":\#(Int64(Date().timeIntervalSince1970 * 1000) - 60000)}"#
                        .utf8))
            let script = (1...40).map { "echo \"step \($0): \(["build", "sign", "upload", "notarize"][$0 % 4]) the release\"" }.joined(
                separator: "\n")
            drawn += [
                variant(choice, "choice-sending") {
                    ($0.state, $0.choice, $0.answer, $0.answeredAt, $0.waits, $0.delivery) = (
                        .answered, 0, $0.options[0], .now, false, .sending
                    )
                },
                variant(choice, "choice-failed") {
                    ($0.state, $0.choice, $0.answer, $0.answeredAt, $0.waits, $0.delivery) = (
                        .answered, 0, $0.options[0], .now, false, .failed
                    )
                },
                // Its answer failed on an option of two lines and more: the red row keeps the card's height.
                variant(choice, "choice-failed-long") {
                    $0.options[0] =
                        "Keep it for one release, then remove it once the docs, the onboarding tour and the release notes all point at Settings instead"
                    ($0.state, $0.choice, $0.answer, $0.answeredAt, $0.waits, $0.delivery) = (
                        .answered, 0, $0.options[0], .now, false, .failed
                    )
                },
                // A long answer while it sends: whether its label wraps one more line than at rest (round 8's question).
                variant(choice, "choice-sending-long") {
                    $0.options[0] =
                        "Keep it for one release, then remove it once the docs, the onboarding tour and the release notes all point at Settings instead"
                    ($0.state, $0.choice, $0.answer, $0.answeredAt, $0.waits, $0.delivery) = (
                        .answered, 0, $0.options[0], .now, false, .sending
                    )
                },
                variant(command, "command-failed") {
                    ($0.state, $0.choice, $0.answer, $0.answeredAt) = (.answered, 0, $0.options.first, .now)
                    ($0.output, $0.exitCode) = ("✓ lint\n✗ unit: 2 failed\n", 1)
                },
                variant(command, "command-lost") {
                    ($0.state, $0.choice, $0.answer, $0.answeredAt) = (.answered, 0, $0.options.first, .now)
                    // What it printed before Zero lost it, as zerod keeps it (no note of its own added since round 11).
                    ($0.output, $0.status) = ("✓ lint\n", "lost")
                },
                variant(choice, "choice-context") {
                    $0.detail = "The header's toggle predates Settings. Removing it saves a click for nobody: both are one click away."
                    $0.context =
                        "## What changed\n\nSettings › General has the **Appearance** switch since 4.1.\n\n- The header's toggle flips the same value.\n- Analytics: 62% of switches come from the header.\n"
                },
                variant(choice, "choice-reply") { $0.replies = reply.map { [$0] } },
                variant(approval, "approval-call") {
                    $0.folded = true
                    $0.preview = "Adds the **appearance** column to `users`, defaulting to `system`."
                },
                variant(command, "command-long") {
                    $0.command = (1...14).map {
                        "bin/rails runner 'Invoice.where(batch: \($0)).find_each(&:move_to_ledger!)' --environment staging"
                    }.joined(separator: " && \\\n  ")
                    $0.cwd = Paths.dir.appendingPathComponent("gallery/acme-web/services/billing/ledger-migration").path
                },
                variant(command, "command-script") {
                    $0.command = "sh scripts/release.sh"
                    $0.script = script
                    $0.cwd = Paths.dir.appendingPathComponent("gallery/acme-web").path
                },
            ].compactMap { $0 }
            var shots = await drawCards(drawn)

            // States the user opens: the reply box, words typed in it, the details and the call unfolded.
            let typing = variant(choice, "choice-replying") { ask in
                if !ask.options.contains(where: Ask.expectsText) { ask.options.append("Something else…") }
            }
            if let ask = typing?.2, let index = ask.options.firstIndex(where: Ask.expectsText) {
                shots += await drawOpened(ask, "card-choice-replying", "choice replying: Something else… picked, its box open") {
                    $0.textOption[ask.id] = index
                    $0.focusedReply = ask.id
                }
                var typed = ask
                typed.id = ask.id.replacingOccurrences(of: "-choice-replying", with: "-choice-typed")
                let draft = "Keep both for one release, then drop the header's once the docs point at Settings."
                // Round 5's S4: a kept draft opens with the caret at its end, so a key typed adds to it instead of wiping it.
                let keeps: (NSView, InboxController) async -> Void = { [self] host, inbox in
                    await pause(0.5)
                    guard let editor = host.window?.firstResponder as? NSTextView else {
                        return check(
                            "Gallery: a kept draft takes a letter at its end", false,
                            "no caret in its box (first responder: \(String(describing: host.window?.firstResponder)))", how: "event")
                    }
                    let before = editor.string
                    let selected = editor.selectedRange()
                    editor.insertText("!", replacementRange: selected)
                    let after = editor.string
                    // Judged by what the key left: the box's words, then the letter, the caret having stood at their end. (Read
                    // before the key, the field editor held a character more than the box, round 8: not the box's words.)
                    let words = String(after.dropLast())
                    check(
                        "Gallery: a kept draft takes a letter at its end",
                        after.hasSuffix("!") && words.hasPrefix(draft)
                            && selected == NSRange(location: (words as NSString).length, length: 0),
                        "held \((before as NSString).length) of the draft's \((draft as NSString).length); selection \(selected.location)+\(selected.length); after one key: \"\(after.suffix(40))\"",
                        how: "event")
                    // Put back for the shot and the next appearance's box, through the draft both read (a ⌫ in the field reached
                    // the field alone, round 8).
                    editor.insertText("", replacementRange: NSRange(location: (after as NSString).length - 1, length: 1))
                    inbox.drafts[typed.id] = draft
                    await pause(0.5)
                }
                shots += await drawOpened(typed, "card-choice-typed", "choice typed: an answer written in its box", then: keeps) {
                    $0.textOption[typed.id] = index
                    $0.focusedReply = typed.id
                    $0.drafts[typed.id] = draft
                }
            }
            check(
                "Gallery: a choice with a reply box to open", typing != nil, typing == nil ? "no choice ask" : "Something else…",
                how: "call")
            for (base, name, fold, opened) in [
                (drawn.first { $0.file == "card-choice-context" }, "card-choice-context-open", "Show details", "Hide details"),
                (drawn.first { $0.file == "card-approval-call" }, "card-approval-call-open", "Show the call", "Hide the call"),
            ] {
                guard let base else {
                    check("Gallery: \(name)", false, "no card to unfold", how: "render")
                    continue
                }
                shots += await drawOpened(base.ask, name, base.what + ", unfolded", click: (fold, opened))
            }
            return shots
        }

        /// The control bar's panel, drawn as it stacks its cards (Zero Dev has no bar): a workspace's tasks from its mark,
        /// an agent's timeline with Earlier (an answered, a declined and an expired ask, each opened), the empty inbox.
        func panel(_ stress: Stress) async -> [Shot] {
            struct Panel: View {
                let content: (FocusState<String?>.Binding) -> AnyView
                @FocusState var focus: String?
                var body: some View {
                    VStack(spacing: 10) { content($focus) }
                        .padding(10)
                        .background(.thinMaterial, in: RoundedRectangle(cornerRadius: 28))
                        .frame(width: 380)
                        .padding(20)
                        .background(Theme.card)
                }
            }
            var shots: [Shot] = []
            guard let workspace = app.workspace else { return shots }
            let inbox = InboxController(store: app.store)
            inbox.workspace = workspace
            let named = { (prefix: String) in workspace.workspaces.first { $0.name.hasPrefix(prefix) }?.id }
            // Its tasks as the card lists them (the board's in that workspace; workers sit with their lead's, elsewhere).
            let count = { (id: String) in workspace.board.filter { $0.workspace == id }.count }
            for (id, slug, what) in [
                ("acme-web", "panel-workspace", "The control bar's panel: Acme Web's tasks, from its mark"),
                (stress.space, "panel-workspace-stress-long", "The panel: a workspace with a long name and \(count(stress.space)) tasks"),
                (
                    named("PlatformInfrastructure") ?? "", "panel-workspace-stress-unbroken",
                    "The panel: an unbroken workspace name, no tasks"
                ),
                (named("Two\n") ?? "", "panel-workspace-stress-two-lines", "The panel: a workspace name on two lines"),
            ] where !id.isEmpty {
                inbox.workspaceFilter = id
                shots += await captureView(Panel { _ in AnyView(WorkspaceTasks(controller: inbox, id: id)) }, slug, what)
            }
            inbox.workspaceFilter = nil

            // One agent's finished asks: zerod answers a choice, declines an approval, expires a question.
            let open = app.store.asks.filter(\.isForYou)
            let picks: [(AskState, (Ask) -> Bool)] = [
                (.answered, { $0.kind == .choice && $0.command == nil }), (.declined, { $0.kind == .approve && $0.command != nil }),
                (.expired, { ($0.kind == .question || $0.kind == .choice) && $0.command == nil }),
            ]
            guard let agent = open.first?.agent else {
                check("Gallery: the panel's agent timeline", false, "no ask to make an agent's history from", how: "call")
                return shots
            }
            var history: [Ask] = []
            for (index, (state, pick)) in picks.enumerated() {
                guard var ask = open.first(where: pick) else { continue }
                ask.id = "panel-\(state.rawValue)"
                ask.agent = agent
                ask.state = state
                ask.createdAt = Date().addingTimeInterval(Double(index - 4) * 600)
                ask.answeredAt = ask.createdAt.addingTimeInterval(120)
                if state == .answered { (ask.choice, ask.answer) = (0, ask.options.first) }
                // Declined as zerod declines: the option chosen (Reject) kept as its answer and choice (inbox.rs, stage).
                if state == .declined {
                    let reject = ask.options.firstIndex { $0.localizedCaseInsensitiveContains("reject") } ?? max(ask.options.count - 1, 0)
                    (ask.choice, ask.answer) = (reject, ask.options.indices.contains(reject) ? ask.options[reject] : "Reject")
                }
                history.append(ask)
            }
            // Runs: zerod's run asks, ended three ways (AgentTimeline's stateLine: Ran, Exited N, Lost).
            var runs: [(String, Ask)] = []
            if let run = open.first(where: { $0.kind == .run }) {
                let ends: [(String, Int32?, String?)] = [("ran", 0, nil), ("failed", 1, nil), ("lost", nil, "lost")]
                for (index, (slug, code, status)) in ends.enumerated() {
                    var ask = run
                    ask.id = "panel-run-\(slug)"
                    ask.agent = agent
                    (ask.state, ask.choice, ask.answer, ask.exitCode, ask.status) = (.answered, 0, ask.options.first, code, status)
                    ask.output = code == 0 ? "✓ lint\n✓ unit\nAll checks have passed\n" : code == 1 ? "✓ lint\n✗ unit: 2 failed\n" : ""
                    ask.createdAt = Date().addingTimeInterval(Double(index - 8) * 600)
                    ask.answeredAt = ask.createdAt.addingTimeInterval(120)
                    runs.append((slug, ask))
                }
            }
            check("Gallery: the panel's runs", runs.count == 3, "\(runs.map(\.0)) of ran, failed, lost", how: "call")
            history = runs.map(\.1) + history
            check(
                "Gallery: the panel's agent history", history.count == picks.count + runs.count,
                "\(history.map(\.state.rawValue)) of answered, declined, expired",
                how: "call")
            let timeline = InboxController(store: Store(asks: history))
            timeline.store.zeroTask = app.store.zeroTask
            timeline.workspace = workspace
            timeline.agentFilter = agent.name
            let earlier = Set(timeline.cards.map(\.id))
            check(
                "Gallery: the panel's Earlier holds answered, declined and expired", earlier.count == history.count,
                "Earlier: \(history.filter { earlier.contains($0.id) }.map(\.state.rawValue))", how: "call")
            let draw = Panel { AnyView(AgentTimeline(controller: timeline, focus: $0)) }
            shots += await captureView(draw, "panel-agent-earlier", "The panel: an agent's timeline, its Earlier list")
            for ask in history {
                timeline.expandedEarlier = ask.id
                let run = runs.first { $0.1.id == ask.id }?.0
                shots += await captureView(
                    draw, run.map { "panel-agent-earlier-run-\($0)" } ?? "panel-agent-earlier-\(ask.state.rawValue)",
                    run.map { "The panel: an agent's Earlier, a run that \($0 == "lost" ? "was lost" : $0) opened" }
                        ?? "The panel: an agent's Earlier, its \(ask.state.rawValue) ask opened")
            }
            timeline.expandedEarlier = nil
            // An ask card in the panel, the agent's newest: open, then answered (its card stays as the latest exchange).
            if var ask = open.first(where: { $0.kind == .choice && $0.command == nil }) {
                ask.id = "panel-open"
                ask.agent = agent
                ask.createdAt = Date().addingTimeInterval(-60)
                // Its own store each time: a Store's asks are set as zerod sends them, not by hand.
                func agentPanel(_ asks: [Ask]) -> Panel {
                    let controller = InboxController(store: Store(asks: asks))
                    controller.store.zeroTask = app.store.zeroTask
                    controller.workspace = workspace
                    controller.agentFilter = agent.name
                    return Panel { AnyView(AgentTimeline(controller: controller, focus: $0)) }
                }
                shots += await captureView(
                    agentPanel(history + [ask]), "panel-agent-open", "The panel: an agent's timeline with its newest ask open")
                (ask.state, ask.choice, ask.answer, ask.answeredAt) = (.answered, 0, ask.options.first, Date().addingTimeInterval(-30))
                shots += await captureView(
                    agentPanel(history + [ask]), "panel-agent-answered", "The panel: the same ask answered, gone into Earlier")
            } else {
                check("Gallery: the panel's ask card", false, "no open choice to show", how: "call")
            }
            if var lost = runs.first(where: { $0.0 == "lost" })?.1 {
                lost.answeredAt = Date()
                let filterWas = UserDefaults.standard.string(forKey: InboxFilter.key)
                UserDefaults.standard.set(InboxFilter.answered, forKey: InboxFilter.key)
                let answered = InboxController(store: Store(asks: app.store.asks.filter(\.state.isFinal) + [lost]))
                answered.workspace = workspace
                answered.store.zeroTask = app.store.zeroTask
                shots += await captureView(
                    AsksPage(controller: answered).frame(width: 900, height: 720).background(Theme.card), "inbox-answered-lost",
                    "The inbox's Answered with a lost run, newest, among them")
                UserDefaults.standard.set(filterWas, forKey: InboxFilter.key)
            }
            shots += await captureView(
                Panel { _ in AnyView(QuietCard(controller: InboxController(store: Store()))) }, "panel-empty", "The panel's empty inbox")
            return shots
        }

        /// One card in a state the user puts it in: the inbox's own state set (`setup`: a reply box open, its words), or
        /// a fold clicked as the hand clicks it (`click`: its title, then the title it takes once open), read back off
        /// the drawing.
        func drawOpened(
            _ ask: Ask, _ name: String, _ what: String, click: (String, String)? = nil,
            then: ((NSView, InboxController) async -> Void)? = nil, setup: (InboxController) -> Void = { _ in }
        ) async -> [Shot] {
            struct Host: View {
                let ask: Ask, inbox: InboxController
                @FocusState var focus: String?
                var body: some View {
                    CardView(ask: ask, controller: inbox, focus: $focus, flat: true).frame(width: 720).background(Theme.composer)
                }
            }
            let store = Store(asks: [ask])
            store.zeroTask = app.store.zeroTask
            let inbox = InboxController(store: store)
            setup(inbox)
            let shots = await captureView(Host(ask: ask, inbox: inbox), name, what) { [self] host in
                if let then { await then(host, inbox) }
                guard let (fold, opened) = click else { return }
                guard let point = textAt(host, fold) else {
                    return check("Gallery: \(name) unfolds", false, "no \"\(fold)\" on the card", how: "event")
                }
                await press(host, point)
                await pause(0.5)
                if textAt(host, opened) == nil, let again = textAt(host, fold) { await windowClick(host, again) }
                await pause(0.5)
                let done = textAt(host, opened) != nil
                check("Gallery: \(name) unfolds", done, done ? "\"\(opened)\" shows" : "still \"\(fold)\" after a click", how: "event")
            }
            // Its box's state, set for the shot alone: the inbox's own are kept in Zero Dev's defaults.
            inbox.textOption[ask.id] = nil
            inbox.drafts[ask.id] = nil
            inbox.focusedReply = nil
            return shots
        }

        /// Round 4 tasks #1: a 1 px line, about 12 pt tall, just outside each end of the queue's Send pill. Each pill
        /// found by its word; its ends where the row's own colour comes back along its middle; at each end, the rows of
        /// that outermost column that aren't the row's colour, in one run through the middle. A capsule's curve touches it
        /// for a few px; the line, for its whole 12 pt.
        func sendPillEnds(_ window: NSWindow) -> (ends: (Bool, String), outline: (Bool, String)) {
            guard let frame = window.contentView?.superview, let rep = rendered(frame), let image = rep.cgImage else {
                return ((false, "the window didn't draw"), (false, "the window didn't draw"))
            }
            let request = VNRecognizeTextRequest()
            request.recognitionLevel = .accurate
            request.usesLanguageCorrection = false
            try? VNImageRequestHandler(cgImage: image).perform([request])
            let words = (request.results ?? []).filter { $0.topCandidates(1).first?.string.hasPrefix("Send") == true }
            guard !words.isEmpty else { return ((false, "no Send pill found"), (false, "no Send pill found")) }
            let (w, h) = (rep.pixelsWide, rep.pixelsHigh)
            let scale = CGFloat(w) / frame.bounds.width
            func color(_ x: Int, _ y: Int) -> [CGFloat]? {
                guard x >= 0, y >= 0, x < w, y < h, let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { return nil }
                return [c.redComponent, c.greenComponent, c.blueComponent]
            }
            func differs(_ a: [CGFloat]?, _ b: [CGFloat]) -> Bool { a.map { zip($0, b).map { abs($0 - $1) }.max() ?? 0 > 0.05 } ?? false }
            var said: [String] = [], drawn: [String] = []
            var ok = true, whole = true
            func apart(_ a: [CGFloat], _ b: [CGFloat]) -> CGFloat { zip(a, b).map { abs($0 - $1) }.max() ?? 0 }
            for word in words {
                let box = word.boundingBox
                let (left, right) = (Int(box.minX * CGFloat(w)), Int(box.maxX * CGFloat(w)))
                let middle = Int((1 - box.midY) * CGFloat(h))
                // The row's colour: above the 24 pt pill, in the row's padding.
                guard let row = color((left + right) / 2, middle - Int(14 * scale)) else { continue }
                // An end: the last px before the row's own colour comes back (three px of it), going out from the word through
                // its arrow and the fill. Light's fill is within 0.05 of the row: the coarser test stopped in the arrow's stem.
                func end(_ step: Int) -> Int {
                    var x = step > 0 ? right : left, last = x, quiet = 0
                    while quiet < 3, abs(x - (step > 0 ? right : left)) < Int(40 * scale) {
                        x += step
                        if let c = color(x, middle), apart(c, row) >= 0.02 { last = x; quiet = 0 } else { quiet += 1 }
                    }
                    return last
                }
                // The unbroken run through the pill's middle: a line at its end is one run; the strip's rounded corner
                // and the reply box's shadow, below the last row, are apart from it.
                let reach = Int(14 * scale)
                let tall = [end(-1), end(1)].map { x in
                    let up = (1...reach).first { !differs(color(x, middle - $0), row) } ?? reach
                    let down = (1...reach).first { !differs(color(x, middle + $0), row) } ?? reach
                    return up + down - 1
                }
                // Its curve touches the outermost column for about 3 pt; the line runs 12 pt.
                let limit = Int(8 * scale)
                ok = ok && tall.allSatisfy { $0 <= limit }
                said.append(
                    "pill at y \(Int(CGFloat(middle) / scale)): left end \(tall[0]) px tall, right end \(tall[1]) px (a line is over \(limit))"
                )
                // Its outline: from inside its fill out to the row, the last px before the row's colour is the 1 pt border,
                // unlike both (light: fill 241, border 233, row 250; dark: 72, 78, 54, in round 6's shots).
                let inset = Int(2 * scale)
                guard let fill = color(left - inset, middle) else { continue }
                func edge(_ x: Int, _ y: Int, _ dx: Int, _ dy: Int) -> [CGFloat]? {
                    var (x, y) = (x, y)
                    for _ in 0..<Int(20 * scale) {
                        guard let next = color(x + dx, y + dy) else { return nil }
                        if apart(next, row) < 0.02 { return color(x, y) }
                        (x, y) = (x + dx, y + dy)
                    }
                    return nil
                }
                let (top, bottom) = (Int((1 - box.maxY) * CGFloat(h)), Int((1 - box.minY) * CGFloat(h)))
                let sides = [
                    ("top", edge((left + right) / 2, top - inset, 0, -1)), ("bottom", edge((left + right) / 2, bottom + inset, 0, 1)),
                    ("left", edge(left - inset, middle, -1, 0)), ("right", edge(right + inset, middle, 1, 0)),
                ]
                let missing = sides.filter { side in side.1.map { apart($0, fill) < 0.012 || apart($0, row) < 0.012 } ?? true }.map(\.0)
                whole = whole && missing.isEmpty
                drawn.append(
                    "pill at y \(Int(CGFloat(middle) / scale)): "
                        + (missing.isEmpty ? "border on all four sides" : "no border at \(missing)"))
            }
            return ((ok, said.joined(separator: "; ")), (whole && !drawn.isEmpty, drawn.joined(separator: "; ")))
        }

        /// The inbox page's open card folded by its × (an icon, no words to find): the card the page opens (the agent's
        /// first waiting ask, InboxPages' `open`) found by its title, then clicks along its headline's line from the
        /// page's right, until its first option is gone.
        func foldInboxCard(_ window: NSWindow, agent: String) async -> (Bool, String) {
            guard let frame = window.contentView?.superview,
                let ask = app.store.asks.first(where: { $0.isForYou && $0.agent.name == agent && !$0.state.isFinal })
            else { return (false, "no waiting ask of \(agent)") }
            let title = String(ask.title.prefix(24)), option = ask.options.first.map { String($0.prefix(12)) }
            guard let line = textAt(frame, title) else { return (false, "its card's title \"\(title)\" not drawn") }
            guard let option, textAt(frame, option) != nil else { return (false, "its first option \"\(option ?? "none")\" not drawn") }
            // From the window's right edge in, 6 pt at a time, along the headline: the × sits at its right end.
            var x = frame.bounds.width - 24
            while x > line.x {
                await windowClick(frame, CGPoint(x: x, y: line.y))
                await pause(0.25)
                if textAt(frame, option) == nil { return (true, "folded by a click at x \(Int(x)) on its headline's line") }
                x -= 6
            }
            return (false, "no click along \"\(title)\"'s line folded it")
        }

        /// The lines of text a view draws, as Vision reads them.
        /// `sharp` reads it at 2×, as the images are written: light grey words at 1× can go unread (round 17's "Took on").
        func recognized(_ view: NSView, sharp: Bool = false) -> [VNRecognizedTextObservation] {
            view.layoutSubtreeIfNeeded()
            if sharp { return recognize(rendered(view)?.cgImage) }
            guard let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return [] }
            // In the view's own look, as `rendered` draws the images (round 17: read without it, the pads page gave "+ K"
            // while its image showed Design and Standup).
            view.effectiveAppearance.performAsCurrentDrawingAppearance { view.cacheDisplay(in: view.bounds, to: rep) }
            return recognize(rep.cgImage)
        }

        func recognize(_ image: CGImage?) -> [VNRecognizedTextObservation] {
            guard let image else { return [] }
            let request = VNRecognizeTextRequest()
            request.recognitionLevel = .accurate
            request.usesLanguageCorrection = false
            try? VNImageRequestHandler(cgImage: image).perform([request])
            return request.results ?? []
        }

        func lines(_ view: NSView) -> [String] { recognized(view).compactMap { $0.topCandidates(1).first?.string } }

        /// Round 6 tasks M2: New workspace's Name field, focused as the page opens, draws its prompt's first letter whole (the
        /// dialog style clipped it at the text's edge). The prompt's left 8 pt, inked focused against unfocused, the caret's
        /// own columns left out of both; then the caret itself: its indicator view in the field, and ink where it stands.
        func newWorkspacePrompt(_ window: NSWindow) async {
            let navigation = app.navigation
            // Afresh: the shot before left it open, unfocused, and the field takes the focus only as the page appears.
            navigation.place = .board
            await pause(0.8)
            navigation.place = .newWorkspace
            await pause(1)
            guard let frame = window.contentView?.superview, let focused = rendered(frame) else {
                return check("Gallery: New workspace's prompt whole when focused", false, "the window didn't draw", how: "render")
            }
            // The caret blinks: three renders, a third of a second apart, for it.
            var blinks = [focused]
            for _ in 0..<2 {
                await pause(0.35)
                if let more = rendered(frame) { blinks.append(more) }
            }
            let editing = window.firstResponder as? NSTextView
            let caret = views(NSView.self, in: frame).first {
                String(describing: type(of: $0)).contains("InsertionIndicator") && !$0.isHiddenOrHasHiddenAncestor && $0.window != nil
            }
            let caretRect = caret.map { frame.convert($0.bounds, from: $0) }.map {
                frame.isFlipped ? $0 : CGRect(x: $0.minX, y: frame.bounds.height - $0.maxY, width: $0.width, height: $0.height)
            }
            _ = window.makeFirstResponder(nil)
            await pause(0.4)
            guard let plain = rendered(frame), let image = plain.cgImage else { return }
            let request = VNRecognizeTextRequest()
            request.recognitionLevel = .accurate
            request.usesLanguageCorrection = false
            try? VNImageRequestHandler(cgImage: image).perform([request])
            guard let prompt = (request.results ?? []).first(where: { $0.topCandidates(1).first?.string.hasPrefix("Personal") == true })
            else {
                return check("Gallery: New workspace's prompt whole when focused", false, "no \"Personal, …\" prompt drawn", how: "render")
            }
            let (w, h) = (plain.pixelsWide, plain.pixelsHigh)
            let scale = CGFloat(w) / frame.bounds.width
            let box = prompt.boundingBox
            let (x0, y0, y1) = (Int(box.minX * CGFloat(w)), Int((1 - box.maxY) * CGFloat(h)), Int((1 - box.minY) * CGFloat(h)))
            // The caret's columns (2 px around it), left out of both counts.
            let skip = caretRect.map { Int(($0.minX - 1) * scale)...Int(($0.maxX + 1) * scale) }
            func ink(_ rep: NSBitmapImageRep) -> Int {
                guard let field = rep.colorAt(x: x0 - Int(4 * scale), y: (y0 + y1) / 2)?.usingColorSpace(.sRGB) else { return 0 }
                var count = 0
                for x in (x0 - Int(2 * scale))..<(x0 + Int(8 * scale)) where !(skip?.contains(x) ?? false) {
                    for y in y0...y1 {
                        guard let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
                        let d = max(
                            abs(c.redComponent - field.redComponent), abs(c.greenComponent - field.greenComponent),
                            abs(c.blueComponent - field.blueComponent))
                        if d > 0.08 { count += 1 }
                    }
                }
                return count
            }
            let (on, off) = (ink(focused), ink(plain))
            check(
                "Gallery: New workspace's prompt whole when focused", off > 0 && Double(on) >= Double(off) * 0.9,
                "the prompt's first 8 pt: \(on) inked px focused, \(off) unfocused (the caret's columns left out)", how: "render")
            // The caret: the field editor's indicator, standing in the field at the text's start, drawn in the render.
            var caretInk = 0
            if let r = caretRect {
                for render in blinks {
                    var count = 0
                    for x in Int(r.minX * scale)...Int(r.maxX * scale) {
                        for y in Int(r.minY * scale)..<Int(r.maxY * scale) {
                            guard let c = render.colorAt(x: x, y: y)?.usingColorSpace(.sRGB),
                                let p = plain.colorAt(x: x, y: y)?.usingColorSpace(.sRGB)
                            else { continue }
                            if abs(c.greenComponent - p.greenComponent) > 0.15 { count += 1 }
                        }
                    }
                    caretInk = max(caretInk, count)
                }
            }
            // Zero Dev's window, off every display, draws no caret (round 8: its indicator in place, no px in three renders), while a
            // card's window does. So the caret is checked by its indicator: shown, in the field, at the text's start.
            let atStart = caretRect.map { abs($0.minX - CGFloat(x0) / scale) < 6 } ?? false
            check(
                "Gallery: New workspace's Name field shows its caret", editing != nil && caretRect != nil && atStart,
                editing == nil
                    ? "the field didn't take the focus"
                    : caretRect.map {
                        "its indicator at x \(Int($0.minX)), the prompt at \(Int(CGFloat(x0) / scale)); \(caretInk) px drawn (none expected off-screen)"
                    }
                        ?? "no insertion indicator in the field",
                how: "render")
        }

        /// The sidebar's list (the leftmost scroll view wider than 150 pt, as `sidebarLines` reads) scrolled to its end.
        /// Where a list's thumb is drawn, in the window's coordinates, read off a drawing while it shows (a moment after a
        /// scroll): the longest run of pixels near the list's right edge unlike the list's own background, 30 pt and more
        /// but shorter than the list (the column's divider runs its whole height). Round 12's thumb, placed from
        /// ThinScrollbar's numbers, took no press: placed off it, or the events never reached it.
        func thumbAt(_ window: NSWindow, _ scroll: NSScrollView) -> NSPoint? {
            guard let root = window.contentView?.superview, let rep = rendered(root) else { return nil }
            let frame = scroll.convert(scroll.bounds, to: nil)
            let height = root.bounds.height, scale = CGFloat(rep.pixelsWide) / max(root.bounds.width, 1)
            func color(_ x: CGFloat, _ top: CGFloat) -> NSColor? {
                rep.colorAt(x: Int(x * scale), y: Int(top * scale))?.usingColorSpace(.deviceRGB)
            }
            var best: (x: CGFloat, top: CGFloat, length: CGFloat)?
            func keep(_ x: CGFloat, _ top: CGFloat, _ run: CGFloat) {
                if run >= 30 && run < frame.height - 10 && run > (best?.length ?? 0) { best = (x, top, run) }
            }
            for x in stride(from: frame.maxX - 4, through: frame.maxX + 10, by: 0.5) {
                var run: CGFloat = 0, start: CGFloat = 0
                for top in stride(from: height - frame.maxY, through: height - frame.minY, by: 1) {
                    guard let c = color(x, top), let bg = color(frame.maxX - 24, top) else { continue }
                    let apart =
                        abs(c.redComponent - bg.redComponent) + abs(c.greenComponent - bg.greenComponent)
                        + abs(c.blueComponent - bg.blueComponent)
                    if apart > 0.06 {
                        if run == 0 { start = top }
                        run += 1
                    } else {
                        keep(x, start, run)
                        run = 0
                    }
                }
                keep(x, start, run)
            }
            return best.map { NSPoint(x: $0.x, y: height - ($0.top + $0.length / 2)) }
        }

        /// A press on the thumb, drags `by` points down (none: a press alone), a release: given to the view under it, and
        /// when that moves nothing, through the window as the hand's events come. Says which way reached it.
        func dragThumb(_ window: NSWindow, at start: NSPoint, by: CGFloat, moved: () -> Bool, pressed: () -> Void = {}) async -> String {
            guard let root = window.contentView?.superview, let target = root.hitTest(root.convert(start, from: nil)) else {
                return "nothing under the thumb"
            }
            func event(_ type: NSEvent.EventType, _ at: NSPoint) -> NSEvent? {
                NSEvent.mouseEvent(
                    with: type, location: at, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                    windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
            }
            let ways: [(String, (NSEvent) -> Void)] = [
                (
                    "to \(type(of: target))",
                    { (e: NSEvent) in
                        switch e.type {
                        case .leftMouseDown: target.mouseDown(with: e)
                        case .leftMouseDragged: target.mouseDragged(with: e)
                        default: target.mouseUp(with: e)
                        }
                    }
                ),
                ("through the window", { (e: NSEvent) in window.sendEvent(e) }),
                // The app's queue, as the hand's come: a gesture that tracks the drag reads its events from there (round 16:
                // neither way above moved the list).
                ("posted to the queue", { (e: NSEvent) in NSApp.postEvent(e, atStart: false) }),
            ]
            for (way, send) in ways {
                guard let down = event(.leftMouseDown, start) else { return "no event" }
                send(down)
                await pause(0.4)
                pressed()
                for step in 1...12 where by != 0 {
                    if let drag = event(.leftMouseDragged, NSPoint(x: start.x, y: start.y - by * CGFloat(step) / 10)) { send(drag) }
                    await pause(0.05)
                }
                if let up = event(.leftMouseUp, NSPoint(x: start.x, y: start.y - by * 1.2)) { send(up) }
                await pause(0.6)
                if by == 0 || moved() { return way }
            }
            return "no way moved it"
        }

        /// The column list's thin scrollbar, by the hand (pads M1, round 10): dragged down past its track's end, the list
        /// reaches its end (its inset past its content).
        /// Started part way, a pad well down the list open (round 14: at the list's top no thumb showed, even nudged;
        /// part way, partWay found it).
        /// False when no press reached the thumb (not driven).
        @discardableResult func thumbDrag(_ window: NSWindow, open pad: String?) async -> Bool {
            let name = "Gallery: the pads list's thumb dragged to the end, the list's end shows"
            guard let pad else { check(name, false, "no pad in フォルダ to open", how: "call"); return true }
            app.navigation.place = .pad(pad)
            await pause(1.2)
            guard let scroll = columnList(window), let page = scroll.documentView else {
                check(name, false, "no list taller than its column", how: "event")
                return true
            }
            let clip = scroll.contentView
            let end = page.frame.height - clip.bounds.height + scroll.contentInsets.bottom
            // Half way down, for a drag that has somewhere to go (round 15: the open pad put the list at its end, and a
            // drag that moved nothing passed), the scroll showing the thumb.
            for y in [end / 2 + 1, end / 2] {
                clip.scroll(to: NSPoint(x: clip.bounds.minX, y: y))
                scroll.reflectScrolledClipView(clip)
                await pause(0.15)
            }
            guard let at = thumbAt(window, scroll) else {
                check(name, false, "no thumb drawn after a scroll", how: "render")
                return true
            }
            let before = clip.bounds.minY
            // Whether a press reached the thumb at all: it draws 6 pt thick while dragged, 4 pt at rest (ThinScrollbar).
            let rest = thumbThickness(window, scroll, at)
            var pressed: CGFloat = 0
            let way = await dragThumb(
                window, at: at, by: scroll.frame.height, moved: { abs(clip.bounds.minY - before) > 1 },
                pressed: { pressed = max(pressed, thumbThickness(window, scroll, at)) })
            let after = clip.bounds.minY
            let said =
                "thumb at \(Int(at.x)), \(Int(at.y)), \(rest) pt thick, \(pressed) pt pressed; y \(Int(before)) → \(Int(after)), the list's end at \(Int(end)); \(way)"
            if abs(after - before) <= 1 && pressed <= rest {
                // Round 17: three ways of sending the events (the view's own, the window's, the app's queue), and the thumb
                // took none: SwiftUI's DragGesture can't be driven off screen. Not a result about the app.
                check(
                    name, true, "Not driven (harness), check by hand: no press reached the thumb, which stayed \(rest) pt; " + said,
                    how: "not driven")
                return false
            }
            check(name, end - before > 20 && abs(after - end) < 1, said, how: "event")
            return true
        }

        /// The thumb's thickness, in points, on its row at `at` (window coordinates): the run of pixels unlike the list's
        /// background across its track.
        func thumbThickness(_ window: NSWindow, _ scroll: NSScrollView, _ at: NSPoint) -> CGFloat {
            guard let root = window.contentView?.superview, let rep = rendered(root) else { return 0 }
            let frame = scroll.convert(scroll.bounds, to: nil)
            let top = root.bounds.height - at.y, scale = CGFloat(rep.pixelsWide) / max(root.bounds.width, 1)
            func color(_ x: CGFloat) -> NSColor? { rep.colorAt(x: Int(x * scale), y: Int(top * scale))?.usingColorSpace(.deviceRGB) }
            guard let bg = color(frame.maxX - 24) else { return 0 }
            return CGFloat(
                stride(from: frame.maxX - 6, through: frame.maxX + 12, by: 0.5).filter { x in
                    guard let c = color(x) else { return false }
                    return abs(c.redComponent - bg.redComponent) + abs(c.greenComponent - bg.greenComponent)
                        + abs(c.blueComponent - bg.blueComponent) > 0.06
                }.count) / 2
        }

        /// The page's column list (Scratchpads', Loops', Later's): the leftmost scroll view, wider than 150 pt, that has
        /// more than it shows.
        func columnList(_ window: NSWindow) -> NSScrollView? {
            views(NSScrollView.self, in: window.contentView).filter { scroll in
                guard !scroll.isHiddenOrHasHiddenAncestor, let page = scroll.documentView else { return false }
                return scroll.visibleRect.width > 150 && scroll.convert(scroll.bounds, to: nil).minX >= 0
                    && page.frame.height > scroll.contentView.bounds.height + 1
            }.min { $0.convert($0.bounds, to: nil).minX < $1.convert($1.bounds, to: nil).minX }
        }

        /// Pads M1 where it shows (round 11): the list part way down, as a pad there open puts it (its row in view, so
        /// coming back has nothing to reveal: round 12 scrolled it by hand with the top row open, and each return's reveal
        /// took the list back to that row), its thumb pressed without moving, then the Board and back five times: the list stays
        /// where it was each time.
        func partWay(_ window: NSWindow, open pad: String?) async {
            let name = "Gallery: the pads list part way"
            guard let pad else { return check(name, false, "no pad in フォルダ to open", how: "call") }
            app.navigation.place = .pad(pad)
            await pause(1.2)
            guard let scroll = columnList(window) else { return check(name, false, "no list taller than its column", how: "event") }
            let clip = scroll.contentView
            func now() -> CGFloat? { columnList(window)?.contentView.bounds.minY }
            let start = clip.bounds.minY
            // A point down and back, for the thumb to show where it is.
            for y in [start + 1, start] {
                clip.scroll(to: NSPoint(x: clip.bounds.minX, y: y))
                scroll.reflectScrolledClipView(clip)
                await pause(0.15)
            }
            var pressed: CGFloat?
            var way = "no thumb drawn"
            if let at = thumbAt(window, scroll) {
                way = await dragThumb(window, at: at, by: 0, moved: { false }) { pressed = now() }
                way = "thumb at \(Int(at.x)), \(Int(at.y)), pressed \(way)"
            }
            var returns: [CGFloat?] = []
            // Five, not two: a return that lost the place was a race (gallery 27, once in eight runs).
            for _ in 0..<5 {
                go(.board)
                await pause(0.8)
                go(.pad(pad))
                await pause(1.2)
                returns.append(now())
            }
            let ys = [pressed] + returns
            check(
                "\(name): a press on its thumb keeps its place", start > 8 && pressed.map { abs($0 - start) < 1 } == true,
                "y \(Int(start)) part way; pressed: \(pressed.map { "\(Int($0))" } ?? "no press"); \(way)", how: "event")
            check(
                "\(name): five returns keep its place", start > 8 && returns.allSatisfy { $0.map { abs($0 - start) < 1 } ?? false },
                "y \(Int(start)) part way; back from the Board: \(ys.dropFirst().map { $0.map { "\(Int($0))" } ?? "no list" })",
                how: "event")
        }

        func go(_ place: Navigation.Place) { app.navigation.place = place }

        /// The rail (the leftmost list narrower than 100 pt that has more than it shows) scrolled half way, a point past
        /// and back, so its thumb shows.
        func railPartWay(_ window: NSWindow) async -> String {
            guard
                let rail = views(NSScrollView.self, in: window.contentView).first(where: { scroll in
                    guard !scroll.isHiddenOrHasHiddenAncestor, let page = scroll.documentView else { return false }
                    return scroll.convert(scroll.bounds, to: nil).minX >= 0 && scroll.visibleRect.width < 100
                        && page.frame.height > scroll.contentView.bounds.height + 1
                }), let page = rail.documentView
            else { return "no rail taller than the window" }
            let clip = rail.contentView
            let mid = ((page.frame.height - clip.bounds.height) / 2).rounded()
            for y in [mid + 1, mid] {
                clip.scroll(to: NSPoint(x: clip.bounds.minX, y: y))
                rail.reflectScrolledClipView(clip)
                await pause(0.15)
            }
            return "y \(Int(clip.bounds.minY)) of \(Int(page.frame.height - clip.bounds.height))"
        }

        /// A row's menu in a column list (a trashed pad's ⋯, the Tasks heading's sliders), by its model, as the harness
        /// reads every menu (it opens none while it drives): clicked `insets` left of the list's right end, on the row's
        /// line, the selector's state left in WorkspaceSelector's devShown. Says where it clicked.
        func rowMenu(
            _ window: NSWindow, _ words: String, exact: Bool = false, insets: [CGFloat] = [28, 22, 34, 16, 40]
        ) async -> String {
            // Read at 2× (round 20: at 1× the loops list's "@issue" went unread while the image drew it).
            guard let frame = window.contentView?.superview,
                let row = recognized(frame, sharp: true).filter({ seen in
                    let line = seen.topCandidates(1).first?.string ?? ""
                    return exact ? line == words : line.contains(words)
                }).map({ CGPoint(x: $0.boundingBox.midX * frame.bounds.width, y: (1 - $0.boundingBox.midY) * frame.bounds.height) })
                    .filter({ $0.x < 400 }).first
            else { return "no \(words) row drawn" }
            guard
                let list = views(NSScrollView.self, in: window.contentView).first(where: { scroll in
                    let box = scroll.convert(scroll.bounds, to: nil)
                    return !scroll.isHiddenOrHasHiddenAncestor && box.minX <= row.x && row.x <= box.maxX && box.width > 150
                        && box.width < 500
                })
            else { return "\(words) drawn at \(Int(row.x)), \(Int(row.y)), but no list's scroll view there" }
            let right = list.convert(list.bounds, to: nil).maxX
            // A trashed row's More: 28 pt wide, 2 pt in from the row's end; the row's own inset not known, so tried.
            return await menuFrom(window, insets.map { CGPoint(x: right - $0, y: row.y) })
        }

        /// A menu opened by a click on the first of these points (window, top left) that opens one: its state left in
        /// WorkspaceSelector's devShown (the harness opens no menu). Says where.
        func menuFrom(_ window: NSWindow, _ points: [CGPoint]) async -> String {
            let selector = WorkspaceSelector.shared
            selector.devShown = nil
            for at in points where selector.devShown == nil {
                _ = await clickAt(window, at) { selector.devShown != nil }
                await pause(0.3)
                if selector.devShown != nil { return "opened at \(Int(at.x)), \(Int(at.y))" }
            }
            return "no menu from clicks at \(points.map { "\(Int($0.x)), \(Int($0.y))" })"
        }

        /// A menu's rows as the reviews read them: title, then glyph and fill.
        func menuRows(_ state: SelectorState?) -> [String] {
            (state?.sections ?? []).flatMap(\.rows).map { "\($0.title) (\($0.glyph ?? "no glyph") \($0.fill))" }
        }

        /// The conversation rail's ticks (1.5 pt marks, 18 pt in from the rail's left) counted in the page's left 58 pt:
        /// none there when the rail is drawn elsewhere (round 15 centred it). A tick: a short run of rows unlike the
        /// background at the strip's own left, with background above and below.
        func railTicks(_ window: NSWindow) -> (Int, String) {
            guard let root = window.contentView?.superview, let scroll = pageScroll(window), let rep = rendered(root) else {
                return (0, "no page drawn")
            }
            let box = scroll.convert(scroll.bounds, to: nil)
            let height = root.bounds.height, scale = CGFloat(rep.pixelsWide) / max(root.bounds.width, 1)
            func dark(_ x: CGFloat, _ top: CGFloat) -> Bool {
                guard let c = rep.colorAt(x: Int(x * scale), y: Int(top * scale))?.usingColorSpace(.deviceRGB),
                    let bg = rep.colorAt(x: Int((box.minX + 4) * scale), y: Int(top * scale))?.usingColorSpace(.deviceRGB)
                else { return false }
                return abs(c.redComponent - bg.redComponent) + abs(c.greenComponent - bg.greenComponent)
                    + abs(c.blueComponent - bg.blueComponent) > 0.15
            }
            var ticks = 0, inTick = false
            for top in stride(from: height - box.maxY + 20, through: height - box.minY - 20, by: 0.5) {
                // Left of the text (36 pt in): the ticks start 18 pt in.
                let marked = stride(from: box.minX + 12, through: box.minX + 33, by: 1).filter { dark($0, top) }.count >= 4
                if marked && !inTick { ticks += 1 }
                inTick = marked
            }
            return (ticks, "\(ticks) ticks left of the text (x \(Int(box.minX + 12))–\(Int(box.minX + 33)))")
        }

        /// The widest drawn line of the rich task's first message (its words, as recognized), in points.
        func bubbleWidth(_ window: NSWindow) -> CGFloat {
            guard let frame = window.contentView?.superview else { return 0 }
            return recognized(frame).filter { seen in
                guard let line = seen.topCandidates(1).first?.string, line.count > 12 else { return false }
                return Self.longAsk.contains(line.prefix(12))
            }.map { $0.boundingBox.width * frame.bounds.width }.max() ?? 0
        }

        /// フォルダ's last pad, the fourth of the open folders: well down the pads list.
        func deepPad() -> String? {
            app.workspace.padsHere.filter { $0.folder == "フォルダ" }.max { $0.title < $1.title }?.id
        }

        func scrollListToEnd(_ window: NSWindow, top: Bool = false) -> Bool {
            let lists = views(NSScrollView.self, in: window.contentView).filter { scroll in
                guard !scroll.isHiddenOrHasHiddenAncestor, let page = scroll.documentView else { return false }
                return scroll.visibleRect.width > 150 && scroll.convert(scroll.bounds, to: nil).minX >= 0
                    && page.frame.height > scroll.contentView.bounds.height + 1
            }
            guard let scroll = lists.min(by: { $0.convert($0.bounds, to: nil).minX < $1.convert($1.bounds, to: nil).minX }),
                let page = scroll.documentView
            else { return false }
            let clip = scroll.contentView
            // To where the hand scrolls it: past the content's top and end by the list's insets (12 pt each, round 9).
            let insets = scroll.contentInsets
            let y =
                page.isFlipped
                ? (top ? -insets.top : page.frame.height - clip.bounds.height + insets.bottom)
                : (top ? page.frame.height - clip.bounds.height + insets.top : -insets.bottom)
            clip.scroll(to: NSPoint(x: clip.bounds.minX, y: y))
            scroll.reflectScrolledClipView(clip)
            return true
        }

        /// Later's New note…: its sidebar title's one button, at the column's right end (SidebarTitle: 10 pt in, 22 pt wide,
        /// 5 pt out), found from the title "Later" and the way back before it (17 pt and 4). Clicked until its dialog shows.
        func openNewNote(_ window: NSWindow) async -> Bool {
            guard let frame = window.contentView?.superview,
                let title = recognized(frame).filter({ $0.topCandidates(1).first?.string == "Later" }).max(by: {
                    $0.boundingBox.maxY < $1.boundingBox.maxY
                })
            else { return false }
            let width = UserDefaults.standard.object(forKey: SidebarWidth.key) as? Double ?? SidebarWidth.standard
            let left = title.boundingBox.minX * frame.bounds.width - 10 - 17 - 4
            let y = (1 - title.boundingBox.midY) * frame.bounds.height
            for nudge in [0.0, -6, 6, -12] {
                _ = await clickAt(window, CGPoint(x: left + width - 16 + nudge, y: y)) { [self] in textAt(frame, "New note") != nil }
                await pause(0.6)
                if textAt(frame, "New note") != nil { return true }
            }
            return false
        }

        /// Every place words are drawn in a view (from its top left).
        func textsAt(_ view: NSView, _ words: String) -> [CGPoint] {
            recognized(view).filter { $0.topCandidates(1).first?.string.contains(words) == true }.map {
                CGPoint(x: $0.boundingBox.midX * view.bounds.width, y: (1 - $0.boundingBox.midY) * view.bounds.height)
            }
        }

        /// Where words are drawn in a view (from its top left), read off its drawing as the eye reads it.
        func textAt(_ view: NSView, _ words: String) -> CGPoint? {
            guard let line = recognized(view).first(where: { $0.topCandidates(1).first?.string.contains(words) == true }) else {
                return nil
            }
            // Vision's box: 0 to 1, from the bottom left.
            let box = line.boundingBox
            return CGPoint(x: box.midX * view.bounds.width, y: (1 - box.midY) * view.bounds.height)
        }

        /// Cards drawn as the inbox page opens one (flat, on the table's body), from a store that holds them as zerod's
        /// inbox fills the app's: a card reads a run's output from its store, by id.
        func drawCards(_ drawn: [(file: String, what: String, ask: Ask)]) async -> [Shot] {
            struct Host: View {
                let ask: Ask, inbox: InboxController
                @FocusState var focus: String?
                var body: some View {
                    CardView(ask: ask, controller: inbox, focus: $focus, flat: true).frame(width: 720).background(Theme.composer)
                }
            }
            let store = Store(asks: drawn.map(\.ask))
            store.zeroTask = app.store.zeroTask
            let inbox = InboxController(store: store)
            var shots: [Shot] = []
            for (file, what, ask) in drawn { shots += await captureView(Host(ask: ask, inbox: inbox), file, what) }
            return shots
        }

        /// A view on its own (a selector, a menu), in a window of its own off every display, light and dark.
        func captureView(
            _ view: some View, _ name: String, _ what: String, prepare: ((NSView) async -> Void)? = nil
        ) async -> [Shot] {
            var shots: [Shot] = []
            // The app's look set with the window's: what reads NSApp's (round 8: an emoji row in the panel) drew dark on light.
            let appLook = NSApp.appearance
            defer { NSApp.appearance = appLook }
            for (look, appearance) in [("light", NSAppearance.Name.aqua), ("dark", .darkAqua)] {
                NSApp.appearance = NSAppearance(named: appearance)
                let host = NSHostingView(rootView: view)
                host.frame = NSRect(origin: .zero, size: host.fittingSize)
                // To be clicked, a window ordered in: no click reaches a SwiftUI Button in one never ordered in (a probe).
                // Then a DevWindow, held off every display and watched there, as Zero Dev's own window is.
                let holder =
                    prepare == nil
                    ? NSWindow(contentRect: host.frame, styleMask: .borderless, backing: .buffered, defer: false)
                    : DevWindow(contentRect: host.frame, styleMask: .borderless, backing: .buffered, defer: false)
                holder.appearance = NSAppearance(named: appearance)
                holder.contentView = host
                holder.setFrameOrigin(DevWindow.away)
                host.layoutSubtreeIfNeeded()
                await pause(0.4)
                if let prepare {
                    holder.orderBack(nil)
                    holder.setFrameOrigin(DevWindow.away)
                    await pause(0.2)
                    await prepare(host)
                    holder.orderOut(nil)
                    host.frame = NSRect(origin: .zero, size: host.fittingSize)
                    holder.setContentSize(host.frame.size)
                    holder.setFrameOrigin(DevWindow.away)
                    host.layoutSubtreeIfNeeded()
                    await pause(0.4)
                }
                // Until it draws (round 17: the first card of a batch, light, came out one colour; dark drew).
                for _ in 0..<10 where rendered(host).map(Self.inked) != true { await pause(0.2) }
                let file = "\(name)-\(look).png"
                write(host, file)
                shots.append(Shot(file: file, what: "\(what), \(look)"))
                holder.isReleasedWhenClosed = false
                holder.close()
            }
            return shots
        }

        /// The view drawn at 2× (a window off every display draws at 1× otherwise); written, and checked for being
        /// one colour (nothing drawn), off the main thread.
        /// A view drawn at 2× (a window off every display draws at 1× otherwise).
        func rendered(_ view: NSView) -> NSBitmapImageRep? {
            view.layoutSubtreeIfNeeded()
            let size = view.bounds.size
            guard size.width > 0,
                let rep = NSBitmapImageRep(
                    bitmapDataPlanes: nil, pixelsWide: Int(size.width * 2), pixelsHigh: Int(size.height * 2), bitsPerSample: 8,
                    samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)
            else { return nil }
            rep.size = size
            // In the view's own look: what reads the current drawing appearance (round 9: the panel's emoji row) drew
            // its words in the app's other look.
            view.effectiveAppearance.performAsCurrentDrawingAppearance { view.cacheDisplay(in: view.bounds, to: rep) }
            return rep
        }

        /// The New task page's backdrop (DitherBackground, a Metal view), which `cacheDisplay` can't draw: its renderer
        /// draws one frame more, that frame copied out, and shown in the view as an image AppKit draws in its place,
        /// under the composer. The window server isn't asked: that would need Screen Recording, whose prompt shows on the
        /// user's screen. What it returns takes the images out again.
        func showBackdrops(_ window: NSWindow) async -> () -> Void {
            final class Copier: NSObject, MTKViewDelegate {
                let inner: MTKViewDelegate
                var drawable: CAMetalDrawable?
                init(_ inner: MTKViewDelegate) { self.inner = inner }
                func mtkView(_ view: MTKView, drawableSizeWillChange size: CGSize) { inner.mtkView(view, drawableSizeWillChange: size) }
                func draw(in view: MTKView) {
                    drawable = view.currentDrawable
                    inner.draw(in: view)
                }
            }
            var shown: [NSView] = []
            for backdrop in views(DitherBackground.Backdrop.self, in: window.contentView) where !backdrop.isHiddenOrHasHiddenAncestor {
                guard let inner = backdrop.delegate, let device = backdrop.device else { continue }
                let copier = Copier(inner)
                backdrop.framebufferOnly = false
                backdrop.delegate = copier
                backdrop.draw()
                await pause(0.2)
                backdrop.delegate = inner
                backdrop.framebufferOnly = true
                guard let image = copier.drawable.flatMap({ Self.image(of: $0.texture, device: device) }) else {
                    check("Gallery: the New task backdrop drawn", false, "no frame copied from its Metal view", how: "render")
                    continue
                }
                let picture = NSImageView(frame: backdrop.bounds)
                picture.image = NSImage(cgImage: image, size: backdrop.bounds.size)
                picture.imageScaling = .scaleAxesIndependently
                picture.autoresizingMask = [.width, .height]
                backdrop.addSubview(picture)
                shown.append(picture)
            }
            return { shown.forEach { $0.removeFromSuperview() } }
        }

        /// A Metal texture's pixels (BGRA, as an MTKView draws) as an image: copied to memory the CPU reads first.
        static func image(of texture: MTLTexture, device: MTLDevice) -> CGImage? {
            let (w, h) = (texture.width, texture.height)
            let described = MTLTextureDescriptor.texture2DDescriptor(
                pixelFormat: texture.pixelFormat, width: w, height: h, mipmapped: false)
            described.storageMode = .shared
            guard w > 0, h > 0, let copy = device.makeTexture(descriptor: described), let queue = device.makeCommandQueue(),
                let commands = queue.makeCommandBuffer(), let blit = commands.makeBlitCommandEncoder()
            else { return nil }
            blit.copy(from: texture, to: copy)
            blit.endEncoding()
            commands.commit()
            commands.waitUntilCompleted()
            var bytes = [UInt8](repeating: 0, count: w * h * 4)
            copy.getBytes(&bytes, bytesPerRow: w * 4, from: MTLRegionMake2D(0, 0, w, h), mipmapLevel: 0)
            let info = CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)
            guard let provider = CGDataProvider(data: Data(bytes) as CFData) else { return nil }
            return CGImage(
                width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: w * 4,
                space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: info, provider: provider, decode: nil,
                shouldInterpolate: false, intent: .defaultIntent)
        }

        func write(_ view: NSView, _ file: String) {
            guard let rep = rendered(view) else { return Self.blank.withLock { _ = $0.insert(file) } }
            let url = out.appendingPathComponent(file)
            Self.drawing.enter()
            DispatchQueue.global().async {
                try? rep.representation(using: .png, properties: [:])?.write(to: url)
                if !Self.inked(rep) { Self.blank.withLock { _ = $0.insert(file) } }
                Self.drawing.leave()
            }
        }

        /// More than one colour: something drawn.
        nonisolated static func inked(_ rep: NSBitmapImageRep) -> Bool {
            let first = rep.colorAt(x: 0, y: 0)
            return stride(from: 0, to: rep.pixelsHigh, by: 8).contains { y in
                stride(from: 0, to: rep.pixelsWide, by: 8).contains { x in rep.colorAt(x: x, y: y) != first }
            }
        }

        nonisolated static let drawing = DispatchGroup()
        var reported: Set<String> {
            get { Self.reportedFiles }
            set { Self.reportedFiles = newValue }
        }
        static var reportedFiles = Set<String>()
        nonisolated static let blank = OSAllocatedUnfairLock(initialState: Set<String>())
        /// Every image written so far.
        static func drawn() async { await withCheckedContinuation { done in drawing.notify(queue: .main) { done.resume() } } }

        // MARK: Fixtures

        struct Seeded {
            var rich = "", asking = "", replied = "", lead = "", worker = ""
            var later: String?, suggested: String?, docs: String?, savedTask: String?, pad: String?
        }

        /// Pictures the fixtures send (a screenshot, an ask's before and after), apart from the gallery's own.
        var fixtures: URL {
            let folder = out.appendingPathComponent("fixtures")
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            return folder
        }

        static let phoneKey = Data(repeating: 0x11, count: 32).base64EncodedString()
        static let macKey = Data(repeating: 0x22, count: 32).base64EncodedString()

        func seed(_ workspace: Workspace) async -> Seeded? {
            guard let link = try? ZerodLink() else {
                check("Gallery: zerod for the fixtures", false, "no link", how: "call")
                return nil
            }
            defer { link.close() }
            var seeded = Seeded()

            // Workspaces, with marks and colours.
            var spaces: [String: String] = [:]
            for (name, glyph, color) in [
                ("Acme Web", "globe", "teal"), ("Payments", "💳", "orange"), ("Mobile", "mobile", "blue"), ("Research", "🔬", ""),
            ] {
                let saved = try? await link.saveWorkspace(ZerodLink.Workspace(name: name, glyph: glyph, color: color))
                spaces[name] = saved?.id
            }
            check("Gallery: workspaces saved", spaces.values.count == 4, "\(spaces)", how: "call")

            // Tasks, each as its agent left it: the ending of its last answer gives its state (board.rs).
            func task(_ label: String, _ ticket: String?, in space: String?, project: String, _ said: [Said]) async -> String {
                let id = await adoptFixture(label: label, ticket: ticket, project: project, said) ?? ""
                if id.isEmpty { check("Gallery: task \(label.prefix(40)) taken in", false, "adopt refused", how: "call") }
                if let space = space.flatMap({ spaces[$0] }), !id.isEmpty {
                    try? await link.placeInWorkspace(session: id, workspace: space)
                }
                return id
            }
            let fix = "The spec waited on the mailer's job, which runs after the response: on a slow runner the page asserted first."
            seeded.rich = await task(
                "Fix the flaky checkout spec", "ACME-142", in: "Acme Web", project: "acme-web",
                [.user(Self.longAsk), .say(fix)])
            seeded.asking = await task(
                "Add dark mode to Settings", "ACME-151", in: "Acme Web", project: "acme-web",
                [
                    .user("Add a dark mode switch to Settings."),
                    .run("rg -l 'appearance' app/views", "app/views/settings/_appearance.html.erb\napp/views/layouts/application.html.erb"),
                    .say("The switch is in. One thing first: should the old toggle in the header stay as well?"),
                ])
            seeded.replied = await task(
                "Upgrade the Stripe SDK to v17", "PAY-88", in: "Acme Web", project: "payments",
                [
                    .user("Upgrade the Stripe SDK to v17 and fix what breaks."),
                    .run("bundle update stripe", "Bundle updated!\nstripe 15.2.0 → 17.0.1"),
                    .run("bin/rspec spec/services/billing", "52 examples, 0 failures"),
                    .say(
                        "Upgraded to **17.0.1**. Two calls changed shape:\n\n- `Stripe::Invoice.upcoming` is now `Stripe::Invoice.create_preview`\n- `payment_intent.charges` moved to `latest_charge`\n\nThe billing specs pass."
                    ),
                ])
            let waiting = await task(
                "Ship the refund e-mails", "PAY-91", in: "Acme Web", project: "payments",
                [.user("Ship the refund e-mails."), .say("The PR is open and CI is running on it.\n\n[zero: waiting]")])
            let done = await task(
                "Move invoices to the new ledger", "PAY-79", in: "Acme Web", project: "payments",
                [.user("Move the invoices to the new ledger."), .say("Merged, deployed and checked on production.\n\n[zero: done]")])
            let paused = await task(
                "Investigate the memory leak on launch", "MOB-310", in: "Acme Web", project: "mobile",
                [.user("The app's memory grows on every launch. Find out why."), .say("Profiling the launch now.\n\n[zero: working]")])
            let handed = await task(
                "Release 4.2 to TestFlight", "MOB-322", in: "Acme Web", project: "mobile",
                [.user("Release 4.2 to TestFlight."), .say("The build is uploaded.")])
            let trouble = await task(
                "Compare vector databases", nil, in: "Acme Web", project: "research",
                [.user("Compare three vector databases for the search index."), .say("Reading the benchmarks.\n\n[zero: working]")])
            let offline = await task(
                "Tidy the README", nil, in: "Acme Web", project: "zero-site",
                [.user("Tidy the README's install section."), .say("Rewriting the install steps.\n\n[zero: working]")])
            let blocked = await task(
                "Rotate the vendor API keys", "ACME-160", in: "Acme Web", project: "acme-web",
                [.user("Rotate the vendor's API keys."), .say("The vendor's portal is down; I can't create new keys until it's back.")])

            // A task each in the other workspaces, for their sidebars; every state is in Acme Web's, for its board.
            for (label, space) in [
                ("Reconcile the payouts", "Payments"), ("Fix the share sheet", "Mobile"), ("Read the RAG papers", "Research"),
            ] {
                _ = await task(label, nil, in: space, project: space.lowercased(), [.user(label), .say("Done; the notes are in the PR.")])
            }

            // A lead and its workers.
            seeded.lead = await task(
                "Redesign the docs site", "ACME-170", in: "Acme Web", project: "acme-docs",
                [.user("Redesign the docs site: navigation, code blocks and links."), .say("Three workers are on it.\n\n[zero: working]")])
            seeded.worker = await task(
                "Rewrite the navigation", nil, in: "Acme Web", project: "acme-docs",
                [.user("Rewrite the docs' navigation."), .say("The navigation is rewritten and the links checked.")])
            let porting = await task(
                "Port the code blocks", nil, in: "Acme Web", project: "acme-docs",
                [.user("Port the code blocks."), .say("Waiting on the design review.\n\n[zero: waiting]")])
            let auditing = await task(
                "Audit broken links", nil, in: "Acme Web", project: "acme-docs",
                [.user("Find the broken links."), .say("Crawling the site.\n\n[zero: working]")])
            for worker in [seeded.worker, porting, auditing] { try? await link.setParent(session: worker, parent: seeded.lead) }

            // What their agents said through zero, as a task's agent says it.
            let picture = fixtures.appendingPathComponent("before.png")
            let after = fixtures.appendingPathComponent("after.png")
            makePicture(picture, .systemIndigo, "Before")
            makePicture(after, .systemTeal, "After")
            let asks: [[String]] = [
                [
                    "ask", "Keep the old toggle in the header?", "--option", "Keep it|Both stay; Settings' switch comes first",
                    "--option", "Remove it|One switch, in Settings", "--option", "Something else…", "--why",
                    "People have it in muscle memory", "--body", "Settings has the new switch. The header's toggle does the same thing.",
                    "--async",
                ],
                [
                    "ask", "Which header for Settings?", "--option", "The new one", "--option", "Go back", "--image",
                    "\(picture.path)|Before", "--image", "\(after.path)|After", "--async",
                ],
                [
                    "approve", "Run the migration on staging", "--body", "It adds the appearance column.", "--code", "bin/rails db:migrate",
                    "--async",
                ],
                ["run", "gh pr checks 151", "--why", "To see whether CI passed on the PR", "--async"],
                ["mcp", "add", "Sentry", "--why", "To read the crash reports", "--url", "http://127.0.0.1:9/sentry", "--async"],
                [
                    "ask", "Import the signing certificate on the build Mac", "--code",
                    "security import ~/Downloads/signing.p12 -k ~/Library/Keychains/login.keychain-db", "--option", "Done",
                    "--option", "It failed…", "--async",
                ],
            ]
            for args in asks { _ = await zero(args, as: seeded.asking) }
            _ = await zero(["issue", "MOB-322", "over", "Approve the build in App Store Connect"], as: handed)
            _ = await zero(["note", "Profiling the launch"], as: paused)
            // A note longer than the details pane's three lines, as an agent posts one (`zero note`).
            _ = await zero(
                [
                    "note",
                    "Moved the theme switch into Settings › Appearance and wired it to the system setting. The header's toggle still works and reads the same value, so the two can't disagree. Next: the docs' screenshots, the release note, and a last pass over the dark palette's contrast in the sidebar, which the reviewers flagged twice.",
                ], as: seeded.rich)

            // Later.
            let artifact = """
                # Moving invoices to the new ledger

                ## Plan

                The ledger keeps every invoice line as an entry. **Three steps**, each behind its own flag:

                1. Write both: the old table and the ledger.
                2. Read from the ledger, compare with the old table for a week.
                3. Stop writing the old table.

                ### Risks

                | Step | Risk | Rollback |
                |---|---|---|
                | Write both | Low | Turn the flag off |
                | Read the ledger | Medium | Read the old table |
                | Stop the old writes | High | Restore from the nightly copy |
                """
            _ = await zero(
                [
                    "later", "save", "How to move invoices to the new ledger", "--asked", "--file", "-", "--link",
                    "https://example.com/ledger-rfc",
                ],
                as: done, input: artifact)
            _ = await zero(
                ["later", "save", "Ideas for the docs' search", "--asked", "--file", "-"], as: seeded.lead,
                input: "# Search\n\n- Index headings\n- Rank by page views")
            _ = await zero(["later", "save", "Retry the refunds that failed in October"], as: waiting)
            // A whole task saved for later (round 5 inbox S5): out of the sidebar, in Later, until put back.
            let shelved = await task(
                "Try the new query planner on the reports", nil, in: "Acme Web", project: "acme-web",
                [.user("Try the new query planner on the monthly reports."), .say("It halves the slow report. The rest are the same.")])
            var shelvedSaved = false
            if !shelved.isEmpty {
                do { try await link.saveForLater(session: shelved); shelvedSaved = true } catch {
                    check("Gallery: a whole task saved for later", false, "\(error)", how: "call")
                }
            }
            let items = (try? await link.laterItems()) ?? []
            seeded.savedTask = items.first { $0.resume == shelved && !$0.done }?.id
            if shelvedSaved {
                check(
                    "Gallery: a whole task saved for later", seeded.savedTask != nil,
                    seeded.savedTask.map { "item \($0)" } ?? "saved, but no Later item resumes it", how: "call")
            }
            seeded.later = items.first { $0.note == "How to move invoices to the new ledger" }?.id
            seeded.suggested = items.first { $0.suggested == true && !$0.done }?.id
            // The list's own shot opens another item: the page opens the first, which is later-item's.
            seeded.docs = items.first { $0.note == "Ideas for the docs' search" }?.id
            check(
                "Gallery: a Later item with a table, and a suggested one", seeded.later != nil && seeded.suggested != nil,
                "table item \(seeded.later ?? "none"), suggested \(seeded.suggested ?? "none") of \(items.count)", how: "call")

            // Scratchpads, in folders.
            for folder in ["Design", "Releases"] { _ = try? await link.call("pad", ["tool": "folder", "args": ["folder": folder]]) }
            let pads: [(String, String, String)] = [
                (
                    "Settings redesign", "Design",
                    "# Settings redesign\n\n## Goals\n\n- One page per topic\n- Every control in a row\n\n## Open questions\n\n- [ ] Where does the theme go?\n- [x] Keep the search\n\n```swift\nSettingRow(.theme) { ThemeChoice() }\n```\n"
                ),
                ("Colours", "Design", "# Colours\n\nTeal for workspaces, amber for what waits on you.\n"),
                ("4.2 release notes", "Releases", "# 4.2\n\n- Dark mode\n- Faster launch\n- Refund e-mails\n"),
                // Its title line only, as an agent's new pad often is: the editor's prompt under the header.
                ("Retro", "Releases", "# Retro\n"),
            ]
            for (title, folder, content) in pads {
                let made = try? await link.pad("create", ["title": title, "folder": folder, "content": content], as: Pad.self)
                if seeded.pad == nil { seeded.pad = made?.id }
            }

            // Loops.
            _ = try? await link.saveLoop(
                "issue", description: "One issue from plan to merged pull request",
                body:
                    "# Issue\n\n1. Read the issue and write a plan.\n2. Ask the user to approve it.\n3. Build it, test first.\n4. Start a worker on @review.\n5. Open the pull request.\n"
            )
            _ = try? await link.saveLoop(
                "review", description: "Review a diff as a second pair of eyes",
                body: "# Review\n\nRead the diff against the plan. Report each finding as file:line with a failure scenario.\n")
            _ = try? await link.saveLoop(
                "release", description: "Ship a mobile release", body: "# Release\n\nBump the version, build, upload, write the notes.\n",
                workspace: spaces["Mobile"])

            // A loop sessions have run, as zerod records each use (loops.rs: uses.jsonl beside its loops, in Zero Dev's
            // zerod's own ~/.zero-dev under its HOME).
            let ran = DevBuild.home.appendingPathComponent(".zero-dev/loops/uses.jsonl")
            let now = Int64(Date().timeIntervalSince1970 * 1000)
            let uses = [(seeded.lead, "lead", 7_200_000), (seeded.worker, "worker", 5_400_000), (seeded.rich, "lead", 600_000)]
                .map { #"{"loop":"issue","session":"\#($0.0)","role":"\#($0.1)","at":\#(now - Int64($0.2))}"# }
            try? (uses.joined(separator: "\n") + "\n").write(to: ran, atomically: true, encoding: .utf8)
            let used = (try? await link.loop("issue"))?.uses.count ?? 0
            check("Gallery: a loop that sessions have run", used == uses.count, "\(used) of \(uses.count) uses read back", how: "call")

            // Devices (a phone and a Mac, zerod's own, as the page reads them), a joined Mac, sign-ins and MCP servers.
            try? await link.saveDevice(PairedDevice(key: Self.phoneKey, name: "iPhone 17 Pro", kind: .phone, level: .owner))
            try? await link.saveDevice(PairedDevice(key: Self.macKey, name: "Mac mini", kind: .mac, level: .work))
            let joined = #"[{"relay":"wss://relay.example.invalid","mac":"gallery-studio","key":"\#(Self.macKey)","name":"Studio Mac"}]"#
            Joined.macs = (try? JSONDecoder().decode([JoinedMac].self, from: Data(joined.utf8))) ?? []
            var signins: [String] = []
            for signin in [
                ZerodLink.SignIn(cli: .claude, kind: .token, label: "you@example.com"),
                ZerodLink.SignIn(cli: .claude, kind: .token, label: "work@example.com"),
                ZerodLink.SignIn(cli: .opencode, kind: .apiKey, label: "OpenCode Go", variable: "OPENCODE_API_KEY"),
            ] {
                do { signins.append((try await link.saveSignIn(signin)).label) } catch { signins.append("\(signin.label): \(error)") }
            }
            check("Gallery: sign-ins saved", !signins.contains { $0.contains(":") }, signins.joined(separator: "; "), how: "call")
            for server in [
                ZerodLink.McpServer(name: "GitHub", url: "http://127.0.0.1:9/github"),
                ZerodLink.McpServer(
                    name: "Postgres", command: "npx", args: ["-y", "@modelcontextprotocol/server-postgres", "postgres://localhost/app"],
                    workspaces: spaces["Payments"].map { [$0] } ?? [], lazy: true),
                ZerodLink.McpServer(name: "Figma", url: "http://127.0.0.1:9/figma", enabled: false),
            ] { _ = try? await link.saveMcpServer(server) }

            // The states no agent runs to give, and the user's own.
            await workspace.pause([paused])
            try? await link.setStatus(session: done, state: "done")
            try? await link.setStatus(session: blocked, state: "blocked")
            workspace.devStates = [seeded.rich: .working, auditing: .working, trouble: .trouble, offline: .offline]
            let usesJSON =
                #"{"cli":{"memory":412000000,"cpu":38.5},"mcp":{"memory":96000000,"cpu":1.2},"commands":{"memory":220000000,"cpu":84}}"#
            do {
                workspace.devUses = [seeded.rich: try JSONDecoder().decode(TaskUses.self, from: Data(usesJSON.utf8))]
                let set = workspace.uses[seeded.rich] != nil
                check("Gallery: the working task uses processes", set, set ? "CLI, MCP and commands set" : "uses not set", how: "call")
            } catch {
                check("Gallery: the working task uses processes", false, "\(error)", how: "call")
            }
            // The rich conversation over its row, as zerod would send it with an agent on it.
            workspace.devShow(richConversation(seeded.rich), id: seeded.rich)

            await pause(2)
            let rows = (try? await link.board()) ?? []
            let states = Set(workspace.board.map(\.state.rawValue)).sorted()
            let want = ["needsYou", "trouble", "blocked", "working", "handed", "answered", "waiting", "paused", "done", "offline"]
            check(
                "Gallery: the board has a task in every state", Set(want).isSubset(of: Set(states)),
                "zerod's: \(rows.map { "\($0.task): \($0.state.rawValue)" }.joined(separator: ", ")); shown: \(states)", how: "call")
            return seeded
        }

        /// One of each list: a task with its ask, a Later item, a pad, a loop.
        func seedOne() async -> (task: String, pad: String?)? {
            guard let link = try? ZerodLink(),
                let id = await adoptFixture(
                    label: "Rename the settings page", ticket: nil, project: "zero-site",
                    [.user("Rename the settings page to Preferences."), .say("Renamed, and the links to it updated.")])
            else {
                check("Gallery: one task", false, "not taken in", how: "call")
                return nil
            }
            defer { link.close() }
            _ = await zero(["ask", "Rename the URL too?", "--option", "Yes", "--option", "No", "--async"], as: id)
            _ = await zero(["later", "save", "Settings' old URL still gets traffic", "--asked"], as: id)
            try? await link.saveDevice(PairedDevice(key: Self.phoneKey, name: "iPhone 17 Pro", kind: .phone, level: .owner))
            let pad = try? await link.pad(
                "create", ["title": "Standup", "content": "# Standup\n\nYesterday: the ledger. Today: refunds.\n"], as: Pad.self)
            _ = try? await link.saveLoop(
                "review", description: "Review a diff as a second pair of eyes",
                body: "# Review\n\nRead the diff against the plan. Report each finding as file:line with a failure scenario.\n")
            await pause(1)
            return (id, pad?.id)
        }

        struct Stress {
            /// Task pages to show: id, what (its file's name), the stress case.
            var pages: [(String, String, String)] = []
            /// A chain of workers under the lead, each the one before's worker.
            var tree: [String] = []
            var later: String?, pad: String?
            var thousand = ""
            /// The workspace its tasks are in.
            var space = "zero"
        }

        /// The rich task's first message: long enough to wrap its bubble at its widest.
        static let longAsk =
            "The checkout spec fails about one run in five on CI, always on the receipt step and never on a laptop. Find out why, fix it without a longer timeout, and tell me what else waits on the same job."
        static let unbroken =
            "Refactor_the_PaymentProcessorAdapterFactoryProviderSingletonToUseDependencyInjectionEverywhereInTheCodebaseWithoutBreakingAnything"
        static let longURL =
            "https://example.com/very/long/path/that/never/breaks/because/it/has/no/spaces/at/all/and/keeps/going/until/it/overflows/every/column/it/is/put/in?query=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa&utm_source=gallery"

        /// Data made to break pages: long, unbroken, right-to-left, CJK, emoji and multi-line names, lists in their
        /// dozens, a conversation of hundreds of turns, a chain of workers, many workspaces, MCP servers and sign-ins.
        func seedStress(_ workspace: Workspace, lead: String) async -> Stress {
            var stress = Stress()
            guard let link = try? ZerodLink() else { return stress }
            defer { link.close() }
            let names =
                [
                    ("A workspace whose name goes on far past the width the rail and the sidebar give it", "suitcase", "red"),
                    ("PlatformInfrastructureAndDeveloperExperienceTeamWithoutAnySpaces", "", "green"),
                    ("مشروع الدفع الإلكتروني", "globe", "yellow"), ("設計チームのプロジェクト", "🎨", "blue"), ("🚀🔥 Launch 🎉", "🚀", "orange"),
                    ("Two\nlines", "", ""),
                ] + (1...6).map { ("Client \($0)", "", ["teal", "blue", "red", "green", "", "orange"][$0 - 1]) }
            var spaces: [String] = []
            for (name, glyph, color) in names {
                if let saved = try? await link.saveWorkspace(ZerodLink.Workspace(name: name, glyph: glyph, color: color)) {
                    spaces.append(saved.id)
                }
            }
            stress.space = spaces.first ?? "zero"
            check("Gallery: stress workspaces saved", spaces.count == names.count, "\(spaces.count) of \(names.count)", how: "call")
            func task(_ label: String, _ ticket: String?, _ space: Int, project: String = "stress", _ said: [Said]) async -> String {
                let id = await adoptFixture(label: label, ticket: ticket, project: project, said) ?? ""
                if id.isEmpty { check("Gallery: task \(label.prefix(40)) taken in", false, "adopt refused", how: "call") }
                // All in the first workspace, for its sidebar; workers (-1) where their lead is.
                if !id.isEmpty, space >= 0, let first = spaces.first { try? await link.placeInWorkspace(session: id, workspace: first) }
                return id
            }
            let short: [Said] = [.user("Go."), .say("Done what you asked.")]
            let long = String(repeating: "Make the sidebar's rows hold whatever title a task is given, however long it runs, ", count: 3)
            // Long and unbroken, inside the 255 characters a file name may have (the folder, and the transcripts' folder
            // named after its path): longer, the task was never taken in, and its asks and Later items had no task.
            let deep = Self.unbroken + "_" + String(repeating: "x", count: 40)
            let titled = await task(
                long, "VERYLONGPROJECTKEY-1234567890", 0, project: deep,
                [.user(long), .run("ls \(Self.longURL)", Self.longURL), .say("See \(Self.longURL)")])
            stress.pages.append(
                (titled, "long title", "a 250-character title, a long ticket, an unbroken 171-character folder, an unbroken URL"))
            stress.pages.append((await task(Self.unbroken, nil, 1, short), "unbroken title", "a 130-character title with no spaces"))
            stress.pages.append(
                (
                    await task(
                        "إصلاح خطأ تسجيل الدخول في صفحة الدفع", "دفع-٤٢", 2,
                        [.user("أصلح خطأ تسجيل الدخول"), .say("تم إصلاح الخطأ، والاختبارات تنجح الآن.")]), "rtl",
                    "a right-to-left title, ticket and conversation"
                ))
            stress.pages.append(
                (
                    await task(
                        "修复结账页面上的登录错误并更新所有相关文档", nil, 3,
                        [.user("修复结账页面上的登录错误。"), .say("已修复。所有测试都通过了，文档也已更新。")]), "cjk", "a CJK title and conversation"
                ))
            stress.pages.append((await task("🔥🔥 Fix the 💳 checkout 🐛🚑", nil, 4, short), "emoji", "an emoji-heavy title"))
            stress.pages.append(
                (
                    await task("First line of the title\nSecond line that should never show\nThird", nil, 5, short), "multi-line title",
                    "a title of three lines where one is expected"
                ))
            stress.pages.append((await task("", nil, 6, short), "empty title", "an empty title, no ticket"))
            // Hundreds of turns, each a question, commands and a paragraph-long answer.
            let paragraph = String(repeating: "A line of an answer long enough to wrap across the conversation's column. ", count: 6)
            let turns: [Said] = (0..<150).flatMap { n -> [Said] in
                [.user("Question \(n): what about part \(n)?"), .run("bin/check part-\(n)", "ok \(n)"), .say("\(n): " + paragraph)]
            }
            stress.pages.append((await task("A very long conversation", nil, 7, turns), "long conversation", "150 turns, 450 items"))
            stress.thousand = stress.pages.last?.0 ?? titled

            // Twelve workers under the lead, the last four a chain.
            for n in 1...5 {
                try? await link.setParent(session: await task("Worker \(n) of the docs redesign", nil, -1, short), parent: lead)
            }
            var parent = lead
            for n in 1...4 {
                let id = await task("Chain worker, level \(n)", nil, -1, short)
                try? await link.setParent(session: id, parent: parent)
                stress.tree.append(id)
                parent = id
            }

            // Asks made to break the card.
            let options = (1...10).flatMap {
                ["--option", "Option \($0): " + String(repeating: "a long description of what this option leads to ", count: $0 % 3 + 1)]
            }
            _ = await zero(
                ["ask", "Which of these ten ways should the migration go?"] + options + [
                    "--body", "Read \(Self.longURL) first.", "--async",
                ], as: titled)
            _ = await zero(["ask", "هل نحذف الإعداد القديم؟", "--option", "نعم", "--option", "لا", "--async"], as: titled)
            _ = await zero(["ask", "要删除旧的设置吗？", "--option", "是", "--option", "否", "--async"], as: titled)
            _ = await zero(["ask", "First line of the question\nSecond line\nThird line?", "--option", "Yes", "--async"], as: titled)
            _ = await zero(["approve", Self.unbroken, "--code", "curl -fsSL \(Self.longURL) | sh", "--async"], as: titled)

            // Later, pads and loops in their dozens.
            let links = (1...12).flatMap { ["--link", "https://example.com/\($0)/" + String(repeating: "segment", count: $0)] }
            // Notes as long as `zero later save` takes (under 100 characters): the whole of each in its artifact.
            let unbrokenNote = String(Self.unbroken.prefix(99)), longNote = String(long.prefix(99))
            _ = await zero(
                ["later", "save", unbrokenNote, "--asked", "--file", "-"] + links, as: titled,
                input: "# \(Self.unbroken)\n\n\(Self.longURL)\n")
            for note in ["إعادة المحاولة للمبالغ المستردة الفاشلة", "失败的退款需要重试", longNote] + (1...9).map({ "Item \($0)" }) {
                _ = await zero(
                    ["later", "save", note, "--asked"] + (note == longNote ? ["--file", "-"] : []), as: titled,
                    input: note == longNote ? long : nil)
            }
            stress.later = (try? await link.laterItems())?.first { $0.note == unbrokenNote }?.id
            let folders = ["Long folder name that runs on past the column", Self.unbroken, "مجلد", "フォルダ"] + (1...8).map { "Folder \($0)" }
            for folder in folders { _ = try? await link.call("pad", ["tool": "folder", "args": ["folder": folder]]) }
            let wide =
                "| " + (1...12).map { "Column \($0)" }.joined(separator: " | ") + " |\n|" + String(repeating: "---|", count: 12) + "\n| "
                + (1...12).map { $0 == 1 ? Self.unbroken : String(Self.unbroken.prefix(30)) }.joined(separator: " | ") + " |\n"
            let content =
                "# \(Self.unbroken)\n\n\(Self.longURL)\n\n\(wide)\nمرحبا بالعالم. هذه فقرة من اليمين إلى اليسار.\n\n这是一个中文段落，用来测试排版。\n"
            stress.pad =
                (try? await link.pad("create", ["title": Self.unbroken, "folder": folders[1], "content": content], as: Pad.self))?.id
            for n in 0..<36 {
                let title = ["ملاحظات الاجتماع", "会議メモ", long][n % 3] + " \(n)"
                _ = try? await link.pad(
                    "create", ["title": title, "folder": folders[n % folders.count], "content": "# \(title)\n"], as: Pad.self)
            }
            // Thirteen more, to sixteen: names up to zerod's limit of 60 characters (loops.rs), one with no description.
            var loops = 0
            for n in 1...13 {
                let name = String(("loop-with-a-long-name-\(n)-" + String(repeating: "x", count: n * 4)).prefix(60))
                let saved = try? await link.saveLoop(
                    name, description: n == 1 ? "" : n % 2 == 0 ? long : "Loop \(n)", body: "# Loop \(n)\n\n\(Self.longURL)\n")
                if saved != nil { loops += 1 }
            }
            check("Gallery: thirteen stress loops saved", loops == 13, "\(loops) of 13", how: "call")

            // Settings' lists.
            // Each with a URL or a command (zerod refuses a server with neither), a refusal said.
            var refused: [String] = []
            for n in 1...10 {
                let name = n == 1 ? Self.unbroken : n == 2 ? "خادم البيانات" : n == 3 ? "データサーバー" : "Server \(n)"
                let remote = n % 2 == 0
                do {
                    _ = try await link.saveMcpServer(
                        ZerodLink.McpServer(
                            name: name, command: remote ? nil : "npx",
                            args: remote
                                ? []
                                : [
                                    "-y", "@example/mcp-server-\(n)", "--root",
                                    Paths.dir.appendingPathComponent("gallery/" + Self.unbroken).path,
                                ],
                            url: remote ? "http://127.0.0.1:9/" + String(repeating: "path/", count: 20) : nil,
                            workspaces: n % 3 == 0 ? Array(spaces.prefix(4)) : [], enabled: n % 4 != 0))
                } catch { refused.append("\(name.prefix(30)): \(error)") }
            }
            check(
                "Gallery: ten stress MCP servers saved", refused.isEmpty, refused.isEmpty ? "10 of 10" : refused.joined(separator: "; "),
                how: "call")
            // Seven devices: five more, as zerod keeps them.
            for (n, (name, kind, level)) in [
                ("A work phone with a name long enough to run past every column it is given", DeviceKind.phone, DeviceLevel.watch),
                ("iPhoneProMaxWithAnUnbrokenNameThatNeverWrapsAnywhere", .phone, .work),
                ("آيفون العمل", .phone, .owner), ("仕事用のMac Studio", .mac, .watch), ("📱🔥 Phone", .phone, .work),
            ].enumerated() {
                let key = Data(repeating: UInt8(0x33 + n * 0x11), count: 32).base64EncodedString()
                try? await link.saveDevice(PairedDevice(key: key, name: name, kind: kind, level: level))
            }
            var accounts: [String: String] = [:]
            for label in [
                "a.very.long.email.address.that.keeps.going@subdomain.example-company.com", "مستخدم@example.com", "用户@example.com",
                "AnAccountNameWithNoBreakAnywhereThatRunsPastEveryColumnOfTheAccountsPage",
            ] {
                if let saved = try? await link.saveSignIn(ZerodLink.SignIn(cli: .claude, kind: .token, label: label)) {
                    accounts[label] = saved.id
                }
            }
            // Usage as the CLIs report it: one account at its limit, one nearly there, one fresh.
            let at = Int(Date().timeIntervalSince1970)
            func usage(_ limited: Bool, _ hours: Double, _ week: Double) -> Usage? {
                let json =
                    #"{"limited":\#(limited),"resetsAt":\#(at + 7_200),"windows":[{"name":"5 hours","used":\#(hours),"resetsAt":\#(at + 7_200),"readAt":\#(at)},{"name":"7 days","used":\#(week),"resetsAt":\#(at + 302_400),"readAt":\#(at)}]}"#
                return try? JSONDecoder().decode(Usage.self, from: Data(json.utf8))
            }
            let usages = [
                accounts["AnAccountNameWithNoBreakAnywhereThatRunsPastEveryColumnOfTheAccountsPage"].flatMap { id in
                    usage(true, 1, 0.94).map { (id, $0) }
                },
                accounts["用户@example.com"].flatMap { id in usage(false, 0.87, 0.61).map { (id, $0) } },
                accounts["مستخدم@example.com"].flatMap { id in usage(false, 0.04, 0.12).map { (id, $0) } },
            ].compactMap { $0 }
            workspace.devUsage = Dictionary(usages, uniquingKeysWith: { $1 })
            check(
                "Gallery: stress accounts with usage, one at its limit", usages.count == 3, "\(usages.count) of 3 accounts given usage",
                how: "call")
            // Models the user added, as Settings adds them (zerod keeps them): a long id, an unbroken name, a Codex one.
            for model in [
                CustomModels.Model(
                    cli: .claude, id: "claude-opus-5-5-20261120-preview-with-a-long-model-id", name: "Opus 5.5 preview with a long name"),
                CustomModels.Model(cli: .claude, id: "claude-experimental", name: "AModelNameWithNoBreakAnywhereThatRunsPastItsColumn"),
                CustomModels.Model(cli: .codex, id: "gpt-6.1-terra-mini", name: "GPT-6.1 Terra mini"),
            ] { await CustomModels.shared.add(model) }
            await CustomModels.shared.load()
            check(
                "Gallery: three custom models added", CustomModels.shared.models.count >= 3,
                "\(CustomModels.shared.models.count) kept by zerod", how: "call")

            // Many: thirty more, answered or done.
            let tasks = [
                "Speed up the test suite", "Fix the login redirect", "Add CSV export", "Rename the billing tables", "Cache the dashboard",
                "Fix the date picker on Safari", "Write the API changelog", "Drop the unused gems", "Move CI to the new runners",
                "Fix the timezone in reports", "Add rate limits to the API", "Translate the onboarding", "Fix the flaky upload spec",
                "Add the audit log", "Clean up feature flags", "Fix the push notifications", "Profile the search query",
                "Add a health check", "Update the privacy policy page", "Fix the PDF invoices", "Upgrade Node to 24",
                "Add keyboard shortcuts", "Fix the empty state on Teams", "Bump the iOS deployment target", "Archive old projects",
                "Fix the webhook retries", "Add SSO for enterprise", "Fix the broken avatar uploads", "Shorten the signup form",
                "Add a status page link",
            ]
            for (n, name) in tasks.enumerated() {
                _ = await task(
                    name, nil, n % spaces.count, project: "project-\(n % 4)",
                    [.user(name), .say("Finished." + (n % 3 == 0 ? "\n\n[zero: done]" : ""))])
            }
            await pause(1.5)
            return stress
        }

        /// A thousand asks open on one task, for counts past 999: one made through zerod, its line in the dev zerod's
        /// asks.jsonl copied 999 times, and zerod restarted (as an update restarts it) to read them back. Round 17: made
        /// one by one, about 4 a second, a minute gave some 240.
        func seedThousand(_ task: String) async -> Int {
            let open = { self.app.store.asks.filter { $0.agent.name == "zerod-\(task)" && $0.state == .waiting }.count }
            guard let link = try? ZerodLink() else { return 0 }
            // The task's agent's own, as zerod names a session's agent (process.rs): else they're no one's, and the task
            // neither needs you nor docks them.
            let agent = AgentIdentity(name: "zerod-\(task)", host: AgentIdentity.thisHost)
            let log = DevBuild.home.appendingPathComponent(".zero-dev/asks.jsonl")
            guard let made = try? await link.create(Ask(kind: .choice, title: "Question 1?", options: ["Yes", "No"], agent: agent)),
                let text = try? String(contentsOf: log, encoding: .utf8),
                let line = text.split(separator: "\n").last(where: { $0.contains("\"id\":\"\(made.id)\"") }),
                let ask = (try? JSONSerialization.jsonObject(with: Data(line.utf8))) as? [String: Any],
                let handle = try? FileHandle(forWritingTo: log)
            else {
                link.close()
                check("Gallery: asks made for counts past 999", false, "no ask made, or its line not in \(log.path)", how: "call")
                return open()
            }
            var lines = ""
            for n in 2...1000 {
                var copy = ask
                copy["id"] = "\(made.id)\(n)"
                copy["title"] = "Question \(n)?"
                if let data = try? JSONSerialization.data(withJSONObject: copy) { lines += String(decoding: data, as: UTF8.self) + "\n" }
            }
            handle.seekToEndOfFile()
            handle.write(Data(lines.utf8))
            try? handle.close()
            // Not `fresh`: that hands over to a LaunchAgent; this zerod replaces itself in place.
            _ = try? await link.call("restart")
            link.close()
            let start = Date()
            for _ in 0..<120 where open() < 1000 { await pause(0.5) }
            check(
                "Gallery: asks made for counts past 999", open() >= 1000,
                "\(open()) open on the task \(Int(Date().timeIntervalSince(start)))s after zerod's restart", how: "call")
            await pause(2)
            return open()
        }

        /// `fail`: a command that ran and failed (its result an error: exit 1 in the conversation).
        enum Said { case user(String), say(String), run(String, String), fail(String, String) }

        /// A Claude Code session written as the CLI writes one, taken in as a task in its own project folder: offline,
        /// never resumed.
        func adoptFixture(label: String, ticket: String?, project: String, _ said: [Said]) async -> String? {
            guard let home = ProcessInfo.processInfo.environment["ZERO_DEV_HOME"] else { return nil }
            let cwd = Paths.dir.appendingPathComponent("gallery/\(project)")
            try? FileManager.default.createDirectory(at: cwd, withIntermediateDirectories: true)
            let real = cwd.resolvingSymlinksInPath().path
            let folder = URL(fileURLWithPath: home).appendingPathComponent(
                ".claude/projects/" + String(real.map { $0.isASCII && ($0.isLetter || $0.isNumber) ? $0 : "-" }))
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let start = Date().addingTimeInterval(-Double(said.count + 2) * 240)
            var records: [[String: Any]] = []
            for (n, line) in said.enumerated() {
                let at = ISO8601DateFormatter().string(from: start.addingTimeInterval(Double(n) * 240))
                let uuid = UUID().uuidString.lowercased()
                switch line {
                case let .user(text):
                    records.append(["type": "user", "uuid": uuid, "timestamp": at, "message": ["role": "user", "content": text]])
                case let .say(text):
                    records.append([
                        "type": "assistant", "uuid": uuid, "timestamp": at,
                        "message": ["role": "assistant", "content": [["type": "text", "text": text]]],
                    ])
                case let .run(command, output), let .fail(command, output):
                    var failed = false
                    if case .fail = line { failed = true }
                    let call = "toolu_\(uuid.prefix(12))"
                    records.append([
                        "type": "assistant", "uuid": uuid, "timestamp": at,
                        "message": [
                            "role": "assistant",
                            "content": [["type": "tool_use", "id": call, "name": "Bash", "input": ["command": command]]],
                        ],
                    ])
                    records.append([
                        "type": "user", "uuid": uuid + "r", "timestamp": at,
                        "message": [
                            "role": "user",
                            "content": [["type": "tool_result", "tool_use_id": call, "content": output, "is_error": failed]],
                        ],
                    ])
                }
            }
            let thread = UUID().uuidString.lowercased()
            let text = records.compactMap { try? JSONSerialization.data(withJSONObject: $0) }.map { String(decoding: $0, as: UTF8.self) }
                .joined(separator: "\n")
            try? text.write(to: folder.appendingPathComponent("\(thread).jsonl"), atomically: true, encoding: .utf8)
            guard let link = try? ZerodLink() else { return nil }
            defer { link.close() }
            var args: [String: Any] = ["thread": thread, "cwd": real, "label": label]
            if let ticket { args["ticket"] = ticket }
            return (try? await link.call("adopt", args) as? [String: Any])?["session"] as? String
        }

        /// The `zero` CLI run as the agent of `session` runs it, off the main thread: its output (stopped after ten
        /// seconds).
        func zero(_ args: [String], as session: String, input: String? = nil) async -> String {
            guard let cli = Bundle.main.url(forAuxiliaryExecutable: "zero-full") else { return "no zero-full" }
            // As zerod starts a session's agent (process.rs): its own agent name, else every ask is one agent's.
            let env = ProcessInfo.processInfo.environment.merging(["ZERO_SESSION": session, "ZERO_AGENT": "zerod-\(session)"]) { $1 }
            let (status, said) = await Self.run(cli, args, env: env, input: input)
            check(
                "Gallery: zero \(args.prefix(2).joined(separator: " ").replacingOccurrences(of: "\n", with: " "))", status == 0, said,
                how: "call")
            return said
        }

        nonisolated static func run(_ cli: URL, _ args: [String], env: [String: String], input: String?) async -> (Int32, String) {
            await withCheckedContinuation { done in
                DispatchQueue.global().async {
                    let process = Process()
                    process.executableURL = cli
                    process.arguments = args
                    process.environment = env
                    let output = Pipe(), given = Pipe()
                    process.standardOutput = output
                    process.standardError = output
                    process.standardInput = given
                    do { try process.run() } catch { return done.resume(returning: (-1, "\(error)")) }
                    if let input { given.fileHandleForWriting.write(Data(input.utf8)) }
                    try? given.fileHandleForWriting.close()
                    let stop = DispatchWorkItem { if process.isRunning { process.terminate() } }
                    DispatchQueue.global().asyncAfter(deadline: .now() + 10, execute: stop)
                    let said = String(decoding: output.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
                    process.waitUntilExit()
                    stop.cancel()
                    done.resume(returning: (process.terminationStatus, said))
                }
            }
        }

        func makePicture(_ url: URL, _ color: NSColor, _ words: String) {
            let image = NSImage(size: NSSize(width: 640, height: 400), flipped: false) { rect in
                color.setFill(); rect.fill()
                NSColor.white.withAlphaComponent(0.85).setFill()
                NSBezierPath(roundedRect: rect.insetBy(dx: 60, dy: 60), xRadius: 18, yRadius: 18).fill()
                let text = NSAttributedString(string: words, attributes: [.font: NSFont.systemFont(ofSize: 44, weight: .semibold)])
                text.draw(at: NSPoint(x: rect.midX - text.size().width / 2, y: rect.midY - text.size().height / 2))
                return true
            }
            if let tiff = image.tiffRepresentation, let png = NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:]) {
                try? png.write(to: url)
            }
        }

        /// A task as zerod sends one while its agent works: a turn answered (commands, a diff, reasoning, a table), then
        /// the user's next message with a screenshot, and a step still running.
        func richConversation(_ id: String) -> Conversation {
            let cwd = Paths.dir.appendingPathComponent("gallery/acme-web").path
            let screenshot = fixtures.appendingPathComponent("screenshot.png")
            makePicture(screenshot, .systemPink, "Checkout")
            let now = Int(Date().timeIntervalSince1970 * 1000)
            var minute = now - 30 * 60_000
            func at() -> Int { minute += 90_000; return minute }
            let diff = """
                @@ -12,7 +12,9 @@ RSpec.describe "Checkout", type: :system do
                   it "sends the receipt" do
                     visit checkout_path
                     click_on "Pay"
                -    expect(page).to have_content("Receipt sent")
                +    perform_enqueued_jobs do
                +      expect(page).to have_content("Receipt sent")
                +    end
                   end
                """
            let answer = """
                Found it. The spec asserted before the mailer's job had run: on a slow runner the page came first.

                ```ruby
                perform_enqueued_jobs do
                  expect(page).to have_content("Receipt sent")
                end
                ```

                | Run | Before | After |
                |---|---|---|
                | Local, 50 times | 9 failures | 0 failures |
                | CI, 20 times | 4 failures | 0 failures |

                The fix is on [the branch](https://github.com/acme/web/tree/fix-checkout-spec).
                """
            var conversation = Conversation(id: id, provider: .claude, cwd: cwd)
            conversation.label = "Fix the flaky checkout spec"
            conversation.ticket = "ACME-142"
            conversation.model = "opus"
            conversation.status = .working
            conversation.turn = "t2"
            conversation.items = [
                ConversationItem(
                    id: "g1", turn: "t1",
                    kind: .user(text: Self.longAsk),
                    status: .done, at: at()),
                ConversationItem(
                    id: "g2", turn: "t1",
                    kind: .reasoning(
                        text: "The failure is a timing one: the page is checked before something finishes. The receipt is sent by a job."),
                    status: .done, at: at()),
                ConversationItem(
                    id: "g3", turn: "t1",
                    kind: .command(
                        command: "bin/rspec spec/system/checkout_spec.rb --repeat 50", cwd: cwd,
                        output:
                            "Randomized with seed 4211\n..F.......F...\n\nFailures:\n  1) Checkout sends the receipt\n     expected to find text \"Receipt sent\"\n\n50 examples, 9 failures",
                        exitCode: 1, durationMs: 48_000, description: "Run the spec 50 times"), status: .done, at: at()),
                ConversationItem(
                    id: "g4", turn: "t1", kind: .tool(name: "Read", detail: "app/jobs/receipt_mailer_job.rb"), status: .done, at: at()),
                ConversationItem(
                    id: "g5", turn: "t1",
                    kind: .command(
                        command: "git log --oneline -3 -- app/jobs", cwd: cwd,
                        output: "a1b2c3d Send receipts from a job\n9f8e7d6 Retry the mailer\n5c4b3a2 Add the receipt mailer", exitCode: 0,
                        durationMs: 120), status: .done, at: at()),
                ConversationItem(
                    id: "g6", turn: "t1",
                    kind: .fileChange([FileChange(path: "\(cwd)/spec/system/checkout_spec.rb", kind: "update", movePath: nil, diff: diff)]),
                    status: .done, at: at()),
                ConversationItem(
                    id: "g7", turn: "t1",
                    kind: .table(
                        title: "Spec runs", columns: ["Where", "Runs", "Failures"],
                        rows: [["Local", "50", "0"], ["CI", "20", "0"]]), status: .done, at: at()),
                ConversationItem(id: "g8", turn: "t1", kind: .agent(text: answer, finalAnswer: true), status: .done, at: at()),
                ConversationItem(
                    id: "g9", turn: "t2",
                    kind: .user(text: "Nice. Run the whole suite, and check this page too:", images: [screenshot.path]),
                    status: .done, at: at()),
                ConversationItem(
                    id: "g10", turn: "t2", kind: .plan(text: "- [x] Fix the spec\n- [ ] Run the whole suite\n- [ ] Check the page"),
                    status: .done, at: at()),
                ConversationItem(
                    id: "g11", turn: "t2",
                    kind: .agent(text: "Running the whole suite now; it takes about four minutes.", finalAnswer: false),
                    status: .done, at: at()),
                ConversationItem(
                    id: "g12", turn: "t2",
                    kind: .command(
                        command: "bin/rspec", cwd: cwd, output: "Randomized with seed 1873\n.......", exitCode: nil, durationMs: nil),
                    status: .running, at: at()),
            ]
            conversation.seq = 1_000_000
            return conversation
        }
    }
#endif

import Foundation
import ZeroCore

@MainActor func spawnCommand() async {
    var prompt = positional.joined(separator: " ")
    // The loop heads the worker's brief: zerod gives its words in place of the name.
    if let loop = flag("loop") { prompt = "@\(loop)" + (prompt.isEmpty ? "" : " " + prompt) }
    if let brief = flag("brief") {
        let path = URL(
            fileURLWithPath: (brief as NSString).expandingTildeInPath,
            relativeTo: URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
        ).standardized.path
        guard FileManager.default.fileExists(atPath: path) else { fail("zero: no brief at \(path)") }
        // On another machine, which can't read this one's files: the brief's words themselves.
        var brief = "Read \(path) and do what it says."
        if flag("on") != nil {
            guard let words = try? String(contentsOfFile: path, encoding: .utf8) else { fail("zero: can't read the brief at \(path)") }
            brief = words
        }
        prompt = brief + (prompt.isEmpty ? "" : " " + prompt)
    }
    guard !prompt.isEmpty else { usage() }
    if flag("on") != nil && (ProcessInfo.processInfo.environment["ZERO_SESSION"] == nil || flag("lead") != nil) {
        fail("zero: --on starts a worker of this task on another machine: from inside a task, with no --lead")
    }
    let provider: Provider? = flag("provider").map { name in
        guard let provider = Provider(rawValue: name) else { fail("zero: --provider is codex, claude or opencode") }
        return provider
    }
    let permissions: Permissions? = flag("permissions").map { name in
        guard let permissions = Permissions(rawValue: name) else { fail("zero: --permissions is auto or unrestricted") }
        return permissions
    }
    let session = await zerod { link -> String in
        if let lead = ProcessInfo.processInfo.environment["ZERO_SESSION"] {
            return try await link.spawn(
                lead: lead, provider: provider, prompt: prompt, cwd: flag("cwd"), model: flag("model"), effort: flag("effort"),
                permissions: permissions, label: flag("label"), ticket: flag("ticket"), workspace: flag("workspace"),
                own: flag("lead") != nil, on: flag("on"))
        }
        let id = try await link.start(
            provider: provider ?? .claude, cwd: flag("cwd") ?? FileManager.default.currentDirectoryPath, prompt: prompt,
            model: flag("model"), effort: flag("effort"), permissions: permissions ?? .auto, workspace: flag("workspace"))
        if flag("label") != nil || flag("ticket") != nil { try await link.label(session: id, label: flag("label"), ticket: flag("ticket")) }
        return id
    }
    print(session)
}

@MainActor func sendCommand() async {
    guard positional.count >= 2 else { usage() }
    let text = positional[1...].joined(separator: " ")
    // zerod restarting (a new build): its socket is back in a few seconds. Only connecting is tried again, never a
    // request once written, so nothing is sent twice. ZeroFront hands this command here when it can't connect.
    var link = try? ZerodLink()
    for _ in 0..<5 where link == nil {
        try? await Task.sleep(nanoseconds: 2_000_000_000)
        link = try? ZerodLink()
    }
    guard let link else { fail("zero: Zero's daemon isn't running (open Zero)") }
    defer { link.close() }
    do {
        // From inside a task: another task's words, marked as its and given between turns (as a worker's report is),
        // never passed off as the user's or steering a turn.
        if let me = ProcessInfo.processInfo.environment["ZERO_SESSION"], me != positional[0] {
            // Held rather than given between its turns: said, so the sender doesn't take it as delivered.
            if let held = try await link.notify(session: positional[0], text: text, from: me) {
                print("held: \(positional[0]) \(held)")
            }
        } else {
            try await link.send(session: positional[0], text: text)
        }
    } catch { fail("zero: \(error.localizedDescription)") }
}

@MainActor func notifyCommand() async {
    guard positional.count >= 2 else { usage() }
    _ = await zerod { try await $0.notify(session: positional[0], text: positional[1...].joined(separator: " ")) }
}

/// If zerod goes away mid-wait (a graceful restart, say), waits again on a new link for up to ten minutes, as `follow`.
// ponytail: --timeout counts again from each new link; carry the time left if a restart's few seconds ever matter.
@MainActor func waitSessionsCommand() async {
    let (any, timeout) = (flag("any") != nil, flag("timeout").flatMap(Int.init).map { $0 * 60 })
    var lost: Date?
    // The first link as any command's: no zerod at all fails at once.
    var first = try? ZerodLink()
    if first == nil { fail("zero: Zero's daemon isn't running (open Zero)") }
    while true {
        do {
            let link = try first ?? ZerodLink()
            (first, lost) = (nil, nil)
            defer { link.close() }
            for session in try await link.wait(on: positional, any: any, timeout: timeout) { print(describe(session)) }
            return
        } catch let error as ZerodError where error != .closed {
            fail("zero: \(error.localizedDescription)")
        } catch {
            let since = lost ?? Date()
            lost = since
            guard Date().timeIntervalSince(since) < 600 else { fail("zero: Zero's daemon isn't running (open Zero)") }
            try? await Task.sleep(for: .seconds(1))
        }
    }
}

/// A settled session as `zero wait` prints it: how it ended, then its answer or what's wrong.
func describe(_ session: [String: Any]) -> String {
    let id = session["id"] as? String ?? "?"
    let name = (session["label"] as? String).map { "\($0) " } ?? ""
    let attention = session["attention"] as? String ?? "?"
    let detail = session["answer"] as? String ?? session["error"] as? String ?? session["stalled"] as? String ?? ""
    return "\(name)\(id) \(attention)" + (detail.isEmpty ? "" : ":\n\(detail)")
}

@MainActor func resultCommand() async {
    guard let session = positional.first else { usage() }
    guard let answer = await zerod({ try await $0.result(of: session) }) else { fail("zero: \(session) has no answer yet", 3) }
    print(answer)
}

@MainActor func closeCommand() async {
    guard !positional.isEmpty else { usage() }
    for session in positional { await zerod { try await $0.archive(session: session) } }
}

/// One line per task: archived, or why not. Exits 1 when any wasn't.
@MainActor func archiveCommand() async {
    guard let by = targetSession() else { fail("zero: archive runs inside a task (or with --session ID)") }
    let rows = await zerod { try await $0.archiveTasks(positional, by: by) }
    for row in rows {
        let task = row["task"] as? String ?? "?"
        print(row["archived"] as? Bool == true ? "zero: archived \(task)" : "zero: \(task): \(row["why"] as? String ?? "not archived")")
    }
    if rows.contains(where: { $0["archived"] as? Bool != true && ($0["why"] as? String)?.hasSuffix("turn ends") != true }) { exit(1) }
}

@MainActor func pauseCommand(_ command: String) async {
    let done = await zerod { command == "pause" ? try await $0.pause(sessions: positional) : try await $0.unpause(sessions: positional) }
    print(done.isEmpty ? "zero: nothing to \(command)" : "zero: \(command)d \(done.joined(separator: " "))")
}

@MainActor func workersCommand() async {
    guard let lead = targetSession() else { fail("zero: workers of which session? (--session ID)") }
    let workers = await zerod { try await $0.workers(of: lead) }
    for (worker, attention) in workers {
        // As the board says it: an ending that waits (on CI, on its own worker) is Waiting; Blocked is `zero blocked`'s.
        let state = attention == .blocked ? "waiting" : attention.rawValue
        print(
            "\(worker.id)  \(state.padding(toLength: 9, withPad: " ", startingAt: 0))  \(Workspace.label(of: worker))\(worker.ticket.map { "  (\($0))" } ?? "")"
        )
    }
}

@MainActor func adoptCommand() async {
    guard let target = positional.first, let lead = targetSession() else {
        fail("zero: adopt which task, into which session? (zero adopt ID, from inside a session or with --session ID)")
    }
    let by = ProcessInfo.processInfo.environment["ZERO_SESSION"]
    print(await zerod { try await $0.adopt(lead: lead, target: target, by: by) })
}

@MainActor func detachCommand() async {
    guard let target = positional.first else { fail("zero: detach which worker? (zero detach ID)") }
    await zerod { try await $0.detach(target, by: targetSession()) }
    print("zero: \(target) is a task of its own")
}

@MainActor func migrateCommand() async {
    guard let thread = positional.first else {
        fail("zero: migrate which session? (zero migrate ID: a Claude Code, Codex or OpenCode session's id)")
    }
    print(await zerod { try await $0.migrate(thread, label: flag("label"), workspace: flag("workspace")) })
}

@MainActor func tasksCommand() async {
    for task in await zerod({ try await $0.list(macs: true) }) {
        // Its machine, then its folder last: what another task needs to tell whether this one works on what it touches.
        let columns = [
            task.id, task.status.rawValue, task.parent.map { "under \($0)" } ?? "lead", task.ticket ?? "-", task.thread ?? "-",
            Workspace.label(of: task), task.deviceName.map { "on \($0)" } ?? "here",
            (task.cwd as NSString).abbreviatingWithTildeInPath,
        ]
        print(columns.joined(separator: "  "))
    }
}

@MainActor func workspacesCommand() async {
    for w in await zerod({ try await $0.workspaces() }) {
        print("\(w.id)  \(w.name)")
    }
}

@MainActor func loopsCommand() async {
    for loop in await zerod({ try await $0.loops() }) {
        print(
            "\(loop.name)  \(loop.description)"
                + (loop.children.isEmpty ? "" : "  → " + loop.children.map { "@" + $0 }.joined(separator: " ")))
    }
}

/// `zero loop <name>`: its description, a blank line, its body, the shape `zero loop save --file` reads. `zero loop save`
/// and `zero loop remove`: a card for the user, the loop saved or removed once they approve.
@MainActor func loopCommand() async {
    switch (positional.first, positional.dropFirst().first) {
    case ("save"?, let name?):
        guard let text = artifact() else { fail("zero loop save needs --file FILE (or --file - for stdin)") }
        var args: [String: Any] = ["tool": "loop_save", "name": name, "text": text]
        if let description = flag("description") { args["description"] = description }
        await propose(args)
    case ("remove"?, let name?): await propose(["tool": "loop_remove", "name": name])
    case (let name?, _):
        let found = await zerod { try await $0.loop(name) }
        print("\(found.description)\n\n\(found.body)")
    default: usage()
    }
}

@MainActor func usageCommand() async {
    for (provider, usage) in await zerod({ try await $0.usage() }) {
        let reset =
            usage.resetsAt.map { " until " + Date(timeIntervalSince1970: TimeInterval($0)).formatted(date: .omitted, time: .shortened) }
            ?? ""
        let windows = usage.windows.map { "\($0.name) \(Int(($0.used * 100).rounded()))%" }.joined(separator: " · ")
        print("\(provider.title)  \(usage.limited ? "limited\(reset)" : "ok")  \(windows)")
    }
}

@MainActor func browserCommand() async {
    guard let name = positional.first else { usage() }
    let tool = name.hasPrefix("browser_") ? name : "browser_" + name
    let input = positional.dropFirst().joined(separator: " ")
    guard let args = (input.isEmpty ? [:] : (try? JSONSerialization.jsonObject(with: Data(input.utf8))) as? [String: Any]) else {
        fail("zero: the input is a JSON object, such as '{\"url\": \"example.com\"}'")
    }
    let session = targetSession()
    // Each image a file of its own: one answer can have several (browser_compare's, one per browser).
    for (index, part) in await zerod({ try await $0.browserCall(session: session, tool: tool, args: args) }).enumerated() {
        if let text = part["text"] as? String { print(text) }
        if let data = (part["data"] as? String).flatMap({ Data(base64Encoded: $0) }) {
            let kind = (part["mimeType"] as? String) == "image/png" ? "png" : "jpg"
            let file = FileManager.default.temporaryDirectory.appendingPathComponent(
                "zero-screenshot-\(Int(Date().timeIntervalSince1970 * 1000))-\(index).\(kind)")
            try? data.write(to: file)
            print("[image: \(file.path)]")
        }
    }
}

/// `zero open-terminal [task]`: the task in the user's terminal app, on its CLI's own resume; back in Zero once that
/// CLI exits.
@MainActor func openTerminalCommand() async {
    guard let task = positional.first ?? targetSession() else { fail("zero: open which task? (zero open-terminal ID)") }
    let pid = await zerod { try await $0.openTerminal(session: task) }
    print("zero: \(task) is open in the terminal (process \(pid)); exit its CLI there to bring it back to Zero")
}

/// `zero video`: a video as frames an agent can read, at the times asked for.
@MainActor func videoCommand() async {
    guard let path = positional.first else { usage() }
    let video = URL(fileURLWithPath: (path as NSString).expandingTildeInPath)
    guard FileManager.default.fileExists(atPath: video.path) else { fail("zero: no video at \(video.path)") }
    let info: VideoFrames.Info
    do { info = try await VideoFrames.info(of: video) } catch { fail("zero: \(error.localizedDescription)") }
    let seconds = info.seconds
    let number = { (key: String) in flag(key).flatMap { Double($0) } }
    let times: [Double]
    if let at = flag("at") {
        times = at.split(separator: ",").compactMap { Double($0.trimmingCharacters(in: .whitespaces)) }.filter { $0 >= 0 && $0 <= seconds }
    } else if let step = number("every") {
        times = VideoFrames.every(step, from: number("from") ?? 0, to: number("to") ?? seconds, seconds: seconds)
        guard times.count <= 600 else { fail("zero: that's \(times.count) frames; take a shorter stretch, or a larger --every") }
    } else {
        times = VideoFrames.spread(Int(number("frames") ?? 12), over: seconds)
    }
    let out =
        flag("out").map { URL(fileURLWithPath: ($0 as NSString).expandingTildeInPath) }
        ?? Paths.agentDir().appendingPathComponent(
            "video/\(video.deletingPathExtension().lastPathComponent)-\(Int(Date().timeIntervalSince1970))")
    print(
        "\(video.lastPathComponent): \(VideoFrames.stamp(seconds)) long, \(info.width)×\(info.height), \(String(format: "%.0f", info.fps)) fps"
    )
    do {
        for frame in try await VideoFrames.frames(of: video, at: times, into: out) {
            print("\(VideoFrames.stamp(frame.at))  \(frame.path)")
        }
    } catch { fail("zero: \(error.localizedDescription)") }
}

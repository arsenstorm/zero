import Foundation
import Observation

/// The asks of one zerod session, observed on their own: an ask changing in one task redraws the steps and cards of
/// that task's pages, not every page's.
@MainActor @Observable
public final class SessionAsks {
    public fileprivate(set) var asks: [Ask] = []
}

/// A run's output as it streams, observed on its own: a chunk redraws the terminal showing it, not every view that
/// reads the asks.
@MainActor @Observable
final class AskOutput {
    var text: String
    init(_ text: String) { self.text = text }
}

/// The app's copy of zerod's inbox (crates/zerod/src/inbox.rs): every ask, oldest first, kept current from zerod's
/// events, and what the inbox window does to them sent back as requests. The state machine, the log, runs and delivery
/// are zerod's; what the user picks shows at once and zerod's own account of it follows.
///
/// The history (every ask ever, nearly all answered) isn't observed by itself: views read the indexes of what's live
/// (`open`, `twins`, `byAgent`, a session's asks), each set only when it changes, and a run's output by its own.
@MainActor @Observable
public final class Store {
    @ObservationIgnored private var history: [Ask] = []
    /// Bumped when an ask comes, changes or goes (not as a run's output streams): what reading `asks` observes.
    private var revision = 0
    /// Every ask, oldest first. Reading it redraws on any ask's change: views drawn often read the indexes instead.
    public var asks: [Ask] {
        _ = revision
        return history
    }
    /// The asks not yet answered, declined or expired.
    public private(set) var open: [Ask] = []
    /// How many open asks wait on each ask for the same run (`sameAs`).
    public private(set) var twins: [String: Int] = [:]
    /// Each agent's asks but the expired, oldest first, and the agents in the order they first asked.
    public private(set) var byAgent: [String: [Ask]] = [:]
    public private(set) var agentOrder: [String] = []
    /// Each agent as its latest ask names it.
    private var identities: [String: AgentIdentity] = [:]
    @ObservationIgnored private var sessions: [String: SessionAsks] = [:]
    @ObservationIgnored private var outputs: [String: AskOutput] = [:]
    /// Agents whose session is not running, by zerod's last look.
    public private(set) var offline: Set<String> = []
    /// Agents zerod can type into.
    public private(set) var reachable: Set<String> = []
    public private(set) var connected = false

    @ObservationIgnored public var onCreate: ((Ask) -> Void)?
    @ObservationIgnored public var onChange: ((Ask) -> Void)?
    @ObservationIgnored public var onOutput: ((Ask, String) -> Void)?
    @ObservationIgnored public var onRemove: ((String) -> Void)?

    /// Where agents start and what they can run as, for the composer and the model picker.
    @ObservationIgnored public let adapters: [AgentAdapter]
    @ObservationIgnored private var link: ZerodLink?
    @ObservationIgnored private var settings: (takeBack: Double, ttl: Int)?

    /// `asks` to start from, for previews; a connected store gets zerod's.
    public init(asks: [Ask] = [], adapters: [AgentAdapter] = [ZerodSpawner()]) {
        self.adapters = adapters
        history = asks
        reindex()
    }

    // The connection.

    /// Starts zerod if it isn't running, follows its inbox, and connects again whenever the connection drops: it waits
    /// on the connection closing, not on a timer.
    public func connect() async {
        while true {
            if let fresh = await ZerodLink.connect() {
                let (closed, close) = AsyncStream.makeStream(of: Void.self)
                fresh.onClose = { close.finish() }
                fresh.onInbox = { [weak self] message in Task { @MainActor in self?.receive(message) } }
                link = fresh
                if let settings { try? await fresh.configure(takeBack: settings.takeBack, ttl: settings.ttl) }
                if (try? await fresh.followInbox()) != nil {
                    connected = true
                    for await _ in closed {}
                } else {
                    // Closed before its handler was set, or zerod refused: let it go and try again.
                    fresh.close()
                }
                link = nil; connected = false
            }
            try? await Task.sleep(for: .seconds(2))
        }
    }

    /// The app's agents moved to another Mac, or back: the inbox follows the new one's (its asks replace these).
    public func moved() { link?.close() }

    func receive(_ message: ZerodLink.InboxMessage) {
        switch message {
        case let .asks(all, offline, reachable):
            history = all
            for ask in all { refreshOutput(ask) }
            changed()
            (self.offline, self.reachable) = (offline, reachable)
        case let .ask(ask):
            if let i = history.firstIndex(where: { $0.id == ask.id }) {
                history[i] = ask
                refreshOutput(ask)
                changed()
            } else {
                history.append(ask)
                refreshOutput(ask)
                changed()
                onCreate?(ask)
            }
            onChange?(ask)
        case let .output(id, chunk):
            guard let i = history.lastIndex(where: { $0.id == id }) else { return }
            history[i].output += chunk
            outputs[id]?.text += chunk
            onOutput?(history[i], chunk)
        case let .removed(id):
            history.removeAll { $0.id == id }
            outputs[id] = nil
            changed()
            onRemove?(id)
        case let .agents(offline, reachable):
            if offline != self.offline { self.offline = offline }
            if reachable != self.reachable { self.reachable = reachable }
        }
    }

    /// An ask came, changed or went: what reads the history redraws, and each index is set again where it differs.
    private func changed() {
        revision &+= 1
        reindex()
    }

    // ponytail: rebuilt from the whole history on each change (a few thousand asks, well under a millisecond); make it
    // incremental if the history grows by orders of magnitude.
    private func reindex() {
        var open: [Ask] = [], twins: [String: Int] = [:], byAgent: [String: [Ask]] = [:], order: [String] = []
        var identities: [String: AgentIdentity] = [:], bySession: [String: [Ask]] = [:]
        for ask in history {
            identities[ask.agent.name] = ask.agent
            if let session = ask.session, sessions[session] != nil { bySession[session, default: []].append(ask) }
            guard ask.state != .expired else { continue }
            if byAgent[ask.agent.name] == nil { order.append(ask.agent.name) }
            byAgent[ask.agent.name, default: []].append(ask)
            guard !ask.state.isFinal else { continue }
            open.append(ask)
            if let original = ask.sameAs { twins[original, default: 0] += 1 }
        }
        if !Self.same(open, self.open) { self.open = open }
        if twins != self.twins { self.twins = twins }
        if byAgent.count != self.byAgent.count || byAgent.contains(where: { !Self.same($0.value, self.byAgent[$0.key] ?? []) }) {
            self.byAgent = byAgent
        }
        if order != agentOrder { agentOrder = order }
        if identities != self.identities { self.identities = identities }
        for (session, box) in sessions where !Self.same(box.asks, bySession[session, default: []]) {
            box.asks = bySession[session, default: []]
        }
    }

    /// Equal but for their output, which streams on its own (`output(of:)`): an index isn't set again for it.
    private static func same(_ a: [Ask], _ b: [Ask]) -> Bool {
        a.count == b.count
            && zip(a, b).allSatisfy { x, y in
                var x = x
                x.output = y.output
                return x == y
            }
    }

    /// A session's asks (every state), oldest first: reading them redraws only when one of this session's changes.
    public func asks(of session: String) -> [Ask] {
        if let box = sessions[session] { return box.asks }
        let box = SessionAsks()
        box.asks = history.filter { $0.session == session }
        sessions[session] = box
        return box.asks
    }

    /// A run's output so far: reading it redraws as it streams, and nothing else does.
    public func output(of id: String) -> String {
        if let box = outputs[id] { return box.text }
        let box = AskOutput(history.last { $0.id == id }?.output ?? "")
        outputs[id] = box
        return box.text
    }

    /// zerod's whole account of an ask carries its output so far.
    private func refreshOutput(_ ask: Ask) {
        if let box = outputs[ask.id], box.text != ask.output { box.text = ask.output }
    }

    /// The take-back window and default expiry (seconds); sent again on every connect. `refused`: zerod didn't take a
    /// change of them, and why (sent unchanged, as every change of the app's settings sends them, it isn't said).
    public func configure(takeBack: Double, ttl: Int, refused: ((String) -> Void)? = nil) {
        let differs = settings.map { $0.takeBack != takeBack || $0.ttl != ttl } ?? false
        settings = (takeBack, ttl)
        request { link in
            do { try await link.configure(takeBack: takeBack, ttl: ttl) } catch {
                if differs { refused?(error.localizedDescription) }
                throw error
            }
        }
    }

    /// A request with nothing to wait for; a failure is only logged.
    private func request(_ body: @escaping (ZerodLink) async throws -> Void) {
        guard let link else { return Log.write("zerod isn't connected") }
        Task {
            do { try await body(link) } catch { Log.write("zerod refused: \(error.localizedDescription)") }
        }
    }

    private func linked() throws -> ZerodLink {
        guard let link else { throw AdapterError("Zero's daemon isn't running") }
        return link
    }

    // Agents.

    public func identity(of agent: String) -> AgentIdentity? { identities[agent] }

    /// Zero's own tasks as the workspace knows them now, by their agent name ("zerod-<id>"): the task's name, and what
    /// it runs on ("Opus 5.5"). The inbox's own record of them is only the label they asked under.
    @ObservationIgnored public var zeroTask: ((String) -> (name: String, runs: String)?)?

    /// Compiled once: the control bar names every dot on every redraw.
    private static let processName = try! NSRegularExpression(pattern: #"^(claude|shell)-\d+$"#)

    /// The name to show for an agent: the user's own name for it, else the task's name (Zero's own), else the
    /// runtime's label, else `label` (the one an ask was asked under), else the key. A task of Zero's is never its key:
    /// one gone from the board with no label is an ended task.
    public func displayName(of agent: String, label asked: String? = nil) -> String {
        if let name = names[agent] { return name }
        if let task = zeroTask?(agent) { return task.name }
        let identity = identity(of: agent)
        if let label = identity?.label ?? asked { return label }
        if agent.hasPrefix("zerod-") { return "Ended task" }
        // A process number means nothing to the user; until the session's title is known, say where it works.
        if Self.processName.firstMatch(in: agent, range: NSRange(location: 0, length: (agent as NSString).length)) != nil,
            let folder = identity?.cwd.map({ ($0 as NSString).lastPathComponent }), !folder.isEmpty
        {
            return "Claude in \(folder)"
        }
        return agent
    }

    /// Names the user gave agents; they win over the runtime's labels, which change as a session's title does.
    public private(set) var names: [String: String] = UserDefaults.standard.dictionary(forKey: "agentNames") as? [String: String] ?? [:]

    /// Gives the agent a name of the user's; an empty one goes back to the runtime's label.
    public func rename(_ agent: String, to name: String) {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        names[agent] = trimmed.isEmpty ? nil : trimmed
        UserDefaults.standard.set(names, forKey: "agentNames")
    }

    /// True when zerod can deliver text into this agent's session.
    public func canMessage(_ agent: String) -> Bool { reachable.contains(agent) }

    /// True when removing the agent would also stop a process: Zero can reach it and it is running.
    public func canStop(_ name: String) -> Bool { reachable.contains(name) && !offline.contains(name) }

    public var spawners: [AgentAdapter] { adapters.filter(\.canSpawn) }

    /// Starts a new agent through an adapter and puts the first prompt in its timeline, so it is in the bar at once
    /// with what the user asked of it.
    public func spawn(
        prompt: String, adapter: AgentAdapter, target: SpawnChoice, runtime: SpawnChoice, model: SpawnChoice?,
        settings: [String: String] = [:], started: (String) -> Void = { _ in }
    ) async throws -> AgentIdentity {
        let link = try linked()
        var identity = try await adapter.spawn(prompt: prompt, target: target, runtime: runtime, model: model, settings: settings)
        identity.label = identity.label ?? Self.gist(of: prompt)
        var item = Ask(kind: .message, title: "Message", body: prompt, agent: identity)
        item.status = "sent"
        receive(.ask(try await link.create(item)))
        started(identity.name)
        return identity
    }

    /// The first line of a prompt, cut to five words, as an agent's label; nil when it is too short to name anything.
    nonisolated public static func gist(of prompt: String) -> String? { TaskName.gist(of: prompt) }

    public func switchModel(of agent: String, to model: SpawnChoice?, level: String?) async throws {
        try await linked().switchModel(of: agent, model: model?.id, effort: level)
    }

    /// Delivers the user's words to the agent's session, starting it again first when it is not running. The message
    /// joins the timeline once it has arrived; a failure throws and leaves nothing behind.
    public func message(_ text: String, to agent: String) async throws {
        let link = try linked()
        try await link.message(try await Self.there(text), to: agent)
    }

    /// Takes the agent out of the bar and, unless its process is already gone, stops it, keeping its session.
    public func closeAgent(_ name: String, stop: Bool = true) { request { try await $0.close(agent: name, stop: stop) } }

    // Asks.

    public func ask(_ id: String) -> Ask? { asks.first { $0.id == id } }

    /// `keepID` keeps the caller's id unless it is already taken.
    public func create(_ ask: Ask, keepID: Bool = false) {
        request { [weak self] link in
            let made = try await link.create(ask, keep: keepID)
            await MainActor.run { self?.receive(.ask(made)) }
        }
    }

    /// Picks option `index` (0-based).
    public func choose(_ id: String, option index: Int) {
        guard let ask = ask(id), ask.state == .waiting, index < ask.options.count else { return }
        stage(id, answer: ask.options[index], choice: index)
        request { try await $0.choose(id, option: index) }
    }

    /// Picks a text option and supplies the text: the answer reads "label: text", or just the label if empty.
    /// `unsent`: its images couldn't reach the joined Mac, so it wasn't sent (the ask waits again), and why.
    public func answer(_ id: String, option index: Int, text: String, unsent: ((String) -> Void)? = nil) {
        guard let ask = ask(id), ask.state == .waiting, index < ask.options.count else { return }
        let label = ask.options[index].trimmingCharacters(in: CharacterSet(charactersIn: "…. "))
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        stage(id, answer: trimmed.isEmpty ? label : "\(label): \(trimmed)", choice: index)
        request { [weak self] link in
            guard let text = await self?.there(text, for: id, unsent: unsent) else { return }
            // Taken back while its images were on their way: not sent after all.
            guard self?.ask(id)?.state == .pending else { return }
            try await link.answer(id, option: index, text: text)
        }
    }

    /// Typed reply. On a run card, text can only be a decline reason.
    public func reply(_ id: String, text: String, unsent: ((String) -> Void)? = nil) {
        guard let ask = ask(id), ask.state == .waiting else { return }
        stage(id, answer: text, choice: nil)
        request { [weak self] link in
            guard let text = await self?.there(text, for: id, unsent: unsent) else { return }
            guard self?.ask(id)?.state == .pending else { return }
            try await link.reply(id, text: text)
        }
    }

    /// A reply's pasted images (PastedImages, in this Mac's attachments) as the agents' Mac reads them: this Mac's as
    /// they are; on a joined Mac's, each sent there first (as the composer's are) and its path there instead.
    static func there(_ text: String) async throws -> String {
        guard Joined.current != nil else { return text }
        let (words, images) = PastedImages.split(text, folder: Paths.dir.appendingPathComponent("attachments").path)
        guard !images.isEmpty else { return text }
        var sent: [String] = []
        for image in images {
            let name = (image as NSString).lastPathComponent
            sent.append(try await ZerodLink.Upload.send(URL(fileURLWithPath: image), name: name, over: { try? ZerodLink.open() }) { _ in })
        }
        return PastedImages.join(words, sent)
    }

    /// The same for an ask's answer: one that can't go waits again, said through `unsent`, rather than naming files
    /// the other Mac doesn't have.
    private func there(_ text: String, for id: String, unsent: ((String) -> Void)?) async -> String? {
        do { return try await Self.there(text) } catch {
            guard ask(id)?.state == .pending else { return nil }
            update(id) {
                $0.state = .waiting; $0.answer = nil; $0.choice = nil
            }
            unsent?("Couldn't send an image to the other Mac: \(error.localizedDescription)")
            return nil
        }
    }

    @discardableResult
    public func takeBack(_ id: String) -> Bool {
        guard let ask = ask(id), ask.state == .pending else { return false }
        update(id) {
            $0.state = .waiting; $0.answer = nil; $0.choice = nil
        }
        request { _ = try await $0.takeBack(id) }
        return true
    }

    public func dismiss(_ id: String) {
        guard let ask = ask(id), ask.state.isFinal else { return }
        history.removeAll { $0.id == id }
        outputs[id] = nil
        changed()
        request { try await $0.dismiss(id) }
    }

    public func cancelRun(_ id: String) { request { try await $0.cancelRun(id) } }

    /// Takes back an open ask: the user answered it some other way. Nobody is told.
    public func withdraw(_ id: String, reason: String?) { request { try await $0.withdraw(id, reason: reason) } }

    /// Types an answer again into the session of an agent that asked with --async, after a failed delivery.
    public func deliverAnswer(_ id: String) { request { try await $0.deliver(id) } }

    /// Shown pending at once, as zerod will report it.
    private func stage(_ id: String, answer: String, choice: Int?) {
        update(id) {
            $0.state = .pending; $0.answer = answer; $0.choice = choice
        }
    }

    private func update(_ id: String, _ change: (inout Ask) -> Void) {
        guard let i = history.firstIndex(where: { $0.id == id }) else { return }
        change(&history[i])
        changed()
        onChange?(history[i])
    }
}

/// Starts agents as zerod sessions: in one of Zero's folders, as Claude Code, Codex or OpenCode. zerod runs them with
/// the CLI's own sign-in; Zero never handles provider credentials.
public struct ZerodSpawner: AgentAdapter {
    public let name = "Zero"
    public init() {}

    public func canReach(_ agent: AgentIdentity) -> Bool { agent.runtime == "zerod" }
    public func send(_ text: String, to agent: AgentIdentity) async throws { throw AdapterError("zerod delivers to its own sessions") }

    public var canSpawn: Bool { true }

    public func spawnTargets() async throws -> [SpawnChoice] {
        let home = NSHomeDirectory()
        // Last, a new folder of the task's own: zerod makes it for a start with no folder ("").
        return Projects.folders.map { path in
            SpawnChoice(
                id: path, name: Projects.name(of: path), detail: path.replacingOccurrences(of: home, with: "~"), icon: "folder",
                provider: name)
        } + [SpawnChoice(id: "", name: "New folder in ~/Zero", detail: nil, icon: "folder-plus", provider: name)]
    }

    public func spawnRuntimes() async throws -> [SpawnChoice] {
        [
            (Provider.claude, "Claude", "claude", "Anthropic"), (.codex, "Codex", "openai", "OpenAI"),
            (.opencode, "OpenCode", "opencode", "OpenCode"),
        ]
        .filter { Programs.onPath($0.0.rawValue) }
        .map { SpawnChoice(id: "zerod:" + $0.0.rawValue, name: $0.1, detail: $0.0.rawValue, icon: $0.2, provider: $0.3) }
    }

    public func spawnModels(for runtime: SpawnChoice) -> [SpawnChoice] { AgentModels.spawnModels(for: runtime) }
    public func refreshModels() async -> Bool { await AgentModels.refresh() }

    public func spawn(prompt: String, target: SpawnChoice, runtime: SpawnChoice, model: SpawnChoice?, settings: [String: String])
        async throws -> AgentIdentity
    {
        guard let provider = Provider(rawValue: String(runtime.id.dropFirst("zerod:".count))) else {
            throw AdapterError("zerod can't run \(runtime.name)")
        }
        let link = try ZerodLink.open()
        defer { link.close() }
        let session = try await link.start(
            provider: provider, cwd: target.id, prompt: prompt, model: model.flatMap { $0.id.isEmpty ? nil : $0.id },
            effort: settings["reasoning"].flatMap { $0.isEmpty ? nil : $0 })
        var identity = AgentIdentity(name: "zerod-" + session, host: AgentIdentity.thisHost, cwd: target.id)
        identity.runtime = "zerod"
        identity.ref = session
        return identity
    }
}

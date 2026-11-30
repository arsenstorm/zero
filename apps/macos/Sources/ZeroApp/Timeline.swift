import AppKit
import SwiftUI
import ZeroCore

// A conversation read as Codex shows one: your messages, then each turn's work folded into "Worked for 2m 37s ›" with
// only its answer in full. Hovering a message shows when it was sent (the last one's always shows), a copy button and
// a menu. A rail on the left has a tick for each of your messages, bright for those on screen; hovering one previews
// it, clicking goes there.

/// One block of the timeline, drawn again only when the block itself (or the folder its links use) changed: the quote
/// and save actions don't count.
struct BlockRow: View, Equatable {
    let block: TimelineBlock
    let cwd: String
    /// A turn's work: its answer is on screen under it; a message has come after it.
    var answered = false
    var followed = false
    /// A message of yours: what its CLI said of it, on its time's row.
    var delivery: DeliveryMark? = nil
    /// The conversation's last message: its time always shows.
    var last = false
    let quote: (String) -> Void
    let save: (String) -> Void
    /// Going back to a message of yours (RewindBar).
    var rewind: (ConversationItem) -> Void = { _ in }
    @Environment(\.playback) private var playback

    static func == (a: BlockRow, b: BlockRow) -> Bool {
        a.block == b.block && a.cwd == b.cwd && a.answered == b.answered && a.followed == b.followed && a.delivery == b.delivery
            && a.last == b.last
    }

    var body: some View {
        switch block {
        case let .user(item):
            if case let .user(text, _) = item.kind {
                if let given = ConversationItem.from(text) {
                    // Not yours: a worker's report, or Zero's word. Read as such, on the left, folded past a few lines.
                    GivenMessage(from: given.from, text: given.text, cwd: cwd)
                } else {
                    MessageBlock(
                        text: text, date: item.date, mine: true, quote: quote, save: save, rewind: { rewind(item) }, delivery: delivery,
                        last: last
                    ) {
                        ItemView(item: item, cwd: cwd)
                    }
                }
            }
        case let .answer(item):
            // Zero's ending isn't shown: it's the task's state, in the sidebar, the pane and the board.
            if case let .agent(said, _) = item.kind, case let text = ZeroEnding.split(said).0, !text.isEmpty {
                let readout = playback?.readout(item.id)
                MessageBlock(
                    text: text, date: item.date, mine: false, quote: quote, save: save,
                    stamped: (readout?.done ?? true) && item.status != .running, last: last
                ) {
                    // Being read out (Playback), or its last words fading: carried on from where the live words were.
                    if let readout {
                        StreamingText(readout: readout, text: text, cwd: cwd, growing: item.status == .running)
                    } else {
                        MarkdownText(text, cwd: cwd, size: 14.5)
                    }
                }
            }
        case let .work(_, items, start, end, live):
            WorkBlock(items: items, start: start, end: end, live: live, answered: answered, followed: followed, cwd: cwd)
        case let .step(item):
            ItemView(item: item, cwd: cwd)
        }
    }
}

/// "2m 37s", "45s", "1h 3m".
func workedFor(_ seconds: TimeInterval) -> String { Took.length(seconds) }

/// A turn's work: open while it goes ("Working for 12s", every step under it), folded once the answer comes ("Worked
/// for 2m 37s ›"), unless you say otherwise. A turn that only thought says "Thinking", then "Thought for 8s", as Codex
/// does; one that did nothing at all says nothing.
struct WorkBlock: View {
    /// Posted as you send a message: the turns before it fold.
    static let fold = Notification.Name("zero.foldWork")
    /// Posted with an item's id as a link or an ask goes to it: the work holding it opens.
    static let unfold = Notification.Name("zero.unfoldWork")
    let items: [ConversationItem]
    let start: Date?
    let end: Date?
    let live: Bool
    /// Its answer is on screen under it: being read out, from its first words (Playback's moment, not zerod's turn end).
    var answered = false
    /// A message has come after it: yours sent, or one queued that zerod sent on, moved in from the queue's strip.
    var followed = false
    let cwd: String
    /// Opened by you: every step and note listed. Only your click opens it (a turn going live again as Zero restarts
    /// opened it by itself, when its openness followed its state); your next message folds it.
    @State private var expanded = false
    /// A step gone to from a link or an ask (WorkBlock.unfold): washed a moment, alone of the turn's steps.
    @State private var lit: String?
    /// Its words have been the last thing long enough to be its answer, not a note between steps: its notes fold away
    /// and the answer reads on from the heading (WorkBlock's task).
    @State private var answering = false
    @Environment(\.playback) private var playback
    private var open: Bool { expanded }
    @Environment(\.advisorName) private var advisorName
    /// How many times it asked its advisor (Claude Code's `--advisor`) and had an answer: a failed call isn't advice.
    private var advised: Int {
        items.filter { if case let .tool(name, _) = $0.kind { ToolNames.isAdvisor(name) && $0.status != .failed } else { false } }.count
    }
    /// Steps of substance: reading, running, editing. Thought alone isn't work, nor its words.
    private var worked: Bool {
        items.contains { if case .reasoning = $0.kind { false } else if case .agent = $0.kind { false } else { true } }
    }
    /// Answering with no steps, its words streaming in: the header it ends with (none, or "Thought for…") already,
    /// not "Working for…" taken away as the answer lands.
    private var speaking: Bool { live && !worked && items.last.map { if case .agent = $0.kind { true } else { false } } == true }
    /// The words the agent is writing now, the last of its items.
    private var streamingWords: String? {
        guard let last = items.last, case let .agent(said, _) = last.kind, case let text = ZeroEnding.split(said).0, !text.isEmpty else {
            return nil
        }
        return text
    }
    /// Folded, what it has said shows (and a failure, as said), not its steps: while it works, until its answer comes;
    /// over, when it ended with no answer to stand in for them.
    private var showsNotes: Bool { live ? !answering : !answered }

    /// What it said, in order, the words still being written left out, and any failure as said.
    private var said: [(item: ConversationItem, text: String)] {
        let done = live && streamingWords != nil ? Array(items.dropLast()) : items
        return done.compactMap { item in
            switch item.kind {
            case let .agent(text, _):
                let words = ZeroEnding.split(text).0
                return words.isEmpty ? nil : (item, words)
            case .notice(_, error: true): return (item, "")
            default: return nil
            }
        }
    }

    /// How far below what's above them its words sit beyond the block's spacing: as far as they'll be once they're a
    /// step (the steps' wider spacing, or their gap under the heading) or a note (none).
    private func lead(steps: [ConversationItem]) -> CGFloat {
        if open { return steps.isEmpty ? Self.first : 2 }
        return showsNotes && !said.isEmpty ? 0 : Self.first
    }

    /// Your next message going (or come): the page moves for it anyway, so the turn folds. Sent from the composer, at
    /// once, as the page lifts the message; come from the queue's strip, eased, as the page glides.
    private func foldForNextMessage(animated: Bool) {
        guard !live, expanded else { return }
        withAnimation(animated ? Motion.animation(.easeOut(duration: 0.2)) : nil) { expanded = false }
    }

    /// Between its heading, steps and notes, and above its answer (LiftStack.Headed).
    static let spacing: CGFloat = 10
    /// The first thing under the heading, note or step, this far further down: a step's line has room above its words
    /// and a note's text has none, so a first note sat too close.
    static let first: CGFloat = 4
    /// Between its opened steps; a fold of quiet turns spaces its rows so too, and the conversation's gap after it shows
    /// where it ends.
    static let stepSpacing: CGFloat = 12

    var body: some View {
        VStack(alignment: .leading, spacing: Self.spacing) {
            // Its heading holds its place from the turn's start to its end ("Thinking…", "Thought for…" as its words
            // start, "Working for…" from its first step): taken away as words started and put back with the first step,
            // it pushed the words down.
            Button {
                ConversationView.folded = Date()
                expanded.toggle()
            } label: {
                HStack(spacing: 6) {
                    if speaking {
                        // As it'll read once answered: how long it thought, until its words began.
                        Text(Took.text("Thought", start.flatMap { start in items.last?.date.map { $0.timeIntervalSince(start) } }))
                    } else if live, !worked {
                        Thinking()
                    } else if live {
                        TimelineView(.periodic(from: .zeroBeat, by: 1)) { context in
                            Text(start.map { "Working for " + workedFor(context.date.timeIntervalSince($0)) } ?? "Working")
                        }
                    } else {
                        let verb = worked ? "Worked" : "Thought"
                        Text(Took.text(verb, start.flatMap { start in end.map { $0.timeIntervalSince(start) } }))
                    }
                    // Its advisor asked: said on the line itself, folded or not, so it's never a claim to take on trust.
                    if advised > 0 {
                        HStack(spacing: 4) {
                            NucleoIcon(ToolNames.advisorIcon, size: 12)
                            Text(ToolNames.advisor(advisorName) + (advised == 1 ? "" : " \(advised)×"))
                        }
                        .font(.system(size: 12))
                        .foregroundStyle(.primary.opacity(0.75))
                        .padding(.horizontal, 7)
                        // Its pill reaches past the line rather than making it taller: nothing moves as it comes.
                        .background(Capsule().fill(Theme.choice).padding(.vertical, -3))
                    }
                    if !items.isEmpty { NucleoIcon("chevron-down", size: 10).rotationEffect(.degrees(open ? 0 : -90)) }
                }
                // Figures of one width: the count ticks without the chevron after it shifting.
                .font(.system(size: 13).monospacedDigit()).foregroundStyle(.secondary)
                .contentShape(Rectangle())
                // On its words and chevron, by the pointer: on the full-width row, it showed at the row's middle.
                .tip(open ? "Hide the steps" : "Show every step")
            }
            .buttonStyle(.plain)
            .disabled(items.isEmpty)
            .frame(maxWidth: .infinity, alignment: .leading)
            // The words streaming in aren't a step: they're read out below, fading in, open or folded.
            let steps = live && streamingWords != nil ? Array(items.dropLast()) : items
            let lead = lead(steps: steps)
            if open, !steps.isEmpty {
                VStack(alignment: .leading, spacing: Self.stepSpacing) {
                    // Each step knows when the next began (a thought's length); the last, when the turn ended.
                    ForEach(Array(steps.enumerated()), id: \.element.id) { index, item in
                        StepOrAsk(item: item, cwd: cwd, until: index + 1 < items.count ? items[index + 1].date : (live ? nil : end))
                            .background {
                                RoundedRectangle(cornerRadius: 8).fill(Theme.choice).padding(.horizontal, -8).padding(.vertical, -4)
                                    .opacity(lit == item.id ? 1 : 0).allowsHitTesting(false)
                            }
                    }
                }
                .padding(.top, 4)
            }
            // Folded, what it has said, each staying where it was; its steps aren't listed, only the one running now
            // (below). Its answer come, the notes fold away and the answer stands in their place.
            if !open, showsNotes {
                ForEach(Array(said.enumerated()), id: \.element.item.id) { index, note in
                    Group {
                        if note.text.isEmpty {
                            ItemView(item: note.item, cwd: cwd)
                        } else if let readout = playback?.readout(note.item.id) {
                            StreamingText(readout: readout, text: note.text, cwd: cwd)
                        } else {
                            MarkdownText(note.text, cwd: cwd, size: 14.5)
                        }
                    }
                    .padding(.top, index == 0 ? Self.first : 0)
                    .transition(.opacity)
                }
            }
            if live {
                // Open, every step is above, the words being written among them; this is what's still to say.
                if let last = items.last, let text = streamingWords {
                    // What it's saying, as the words stream in, at Zero's own steady pace. Where they'll be once they
                    // are a step (a note, a step after it) or the answer (the turn over): nothing moves either way.
                    // As tall as the answer they become (its row takes no room: MessageBlock).
                    Group {
                        if let readout = playback?.readout(last.id) {
                            StreamingText(readout: readout, text: text, cwd: cwd)
                        } else {
                            MarkdownText(text, cwd: cwd, size: 14.5)
                        }
                    }
                    .padding(.top, lead)
                    // The answer's row's room (MessageBlock), there already: it was in a frame as the turn ended.
                    .padding(.bottom, MessageBlock<EmptyView>.room)
                } else {
                    // Where it is: its latest step, quietly, on one line of fixed height whatever kind of step it is;
                    // under it "Thinking…", always holding its place and shown only between steps (or before the
                    // first). A step starting or ending changes words, never the height, so nothing below jumps.
                    if !open {
                        Group {
                            // A failure shows as said, above: not again here.
                            if let last = items.last, !{ if case .notice(_, true) = last.kind { true } else { false } }() {
                                StepLine(item: last)
                            }
                        }
                        .frame(maxWidth: .infinity, minHeight: 22, maxHeight: 22, alignment: .leading)
                    }
                    // Between steps, until its words start to stream (before any step, the heading breathes): not
                    // under a step still running, which says so itself. Its place kept, so nothing below moves.
                    if worked { Thinking().opacity(items.last?.status == .running ? 0 : 1) }
                }
            }
        }
        // Ended, its answer under it where its words were read out while it was live: they were `spacing` under what's
        // above plus the lead, and the answer is `spacing` under this block (LiftStack.Headed).
        .padding(.bottom, live ? 0 : lead(steps: items))
        // A message after it (one queued, sent on by zerod as the turn ended, moving in): as for one you send.
        .onChange(of: followed) { _, now in if now { foldForNextMessage(animated: true) } }
        // Its words still the last thing a moment and a half after they started (an answer, not a note between steps,
        // which a step follows at once): its notes fold away and the answer reads on from the heading. A step coming
        // after all (it was a note), they're back.
        .task(id: streamingWords == nil ? nil : items.last?.id) {
            guard live, streamingWords != nil else {
                if live, answering { withAnimation(.easeOut(duration: 0.2)) { answering = false } }
                return
            }
            try? await Task.sleep(for: .seconds(1.5))
            guard !Task.isCancelled, live, streamingWords != nil, playback?.held != true else { return }
            if !answering { withAnimation(.easeOut(duration: 0.2)) { answering = true } }
        }
        .onReceive(NotificationCenter.default.publisher(for: WorkBlock.fold)) { _ in foldForNextMessage(animated: false) }
        .onReceive(NotificationCenter.default.publisher(for: WorkBlock.unfold)) { note in
            guard let item = note.object as? String, items.contains(where: { $0.id == item }) else { return }
            expanded = true
            Task {
                // Once the page has scrolled to it, it alone, a moment.
                try? await Task.sleep(for: .milliseconds(Motion.reduced ? 0 : 300))
                withAnimation(.easeOut(duration: 0.2)) { lit = item }
                try? await Task.sleep(for: .seconds(1.4))
                withAnimation(.easeOut(duration: 0.6)) { if lit == item { lit = nil } }
            }
        }
    }
}

/// A step, or, when it was the agent asking you through Zero (zero run, ask, approve), that ask's card in its place:
/// what the step is, answered there as in the inbox. Reads the inbox itself, so the card keeps up with the answer.
struct StepOrAsk: View {
    let item: ConversationItem
    let cwd: String
    let until: Date?
    @Environment(\.askInbox) private var inbox
    @Environment(\.askSession) private var session

    var body: some View {
        if let inbox, let session, let ask = AgentAskCard.made(by: item, in: inbox.store.asks(of: session), session: session) {
            // A line: its card, to answer it by, is above the composer.
            AgentAskCard(ask: ask, inbox: inbox, compact: true).agentProof()
        } else {
            ItemView(item: item, cwd: cwd, until: until)
        }
    }
}

/// Other tasks by their ids: a message from one names it, and opens it. Always equal: its closures read the workspace
/// and navigation, which don't change, and a new one each time the task page redrew redrew every message reading it.
struct TaskLink: Equatable {
    let name: (String) -> String?
    let open: (String) -> Void
    static func == (a: TaskLink, b: TaskLink) -> Bool { true }
}

extension EnvironmentValues {
    @Entry var taskLink: TaskLink? = nil
    /// The conversation on screen as it plays (what's shown, what's being read out).
    @Entry var playback: Playback? = nil
    /// The inbox, and the session whose chat this is: what a step that asked shows its card from.
    @Entry var askInbox: InboxController? = nil
    @Entry var askSession: String? = nil
    /// The task's advisor as people say it ("Fable"): what its steps say they asked.
    @Entry var advisorName: String? = nil
}

/// "Thinking…", breathing, while the agent works with nothing new to show: never mistaken for stuck.
struct Thinking: View {
    var text = "Thinking…"
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    // The pulse runs in Core Animation, as the spinner does: a SwiftUI animation that never ends has the window's
    // whole layout worked out again every frame, the conversation with it, for as long as the agent thinks.
    var body: some View {
        Text(text).font(.system(size: 13)).foregroundStyle(.secondary)
            .overlay { if !reduceMotion { PulseLayer() } }
            .compositingGroup()
    }
}

/// Fades what's under it in and out, forever, on the render server: nothing of SwiftUI's runs per frame.
private struct PulseLayer: NSViewRepresentable {
    func makeNSView(context: Context) -> PulseView { PulseView() }
    func updateNSView(_ view: PulseView, context: Context) {}
}

final class PulseView: NSView {
    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
    }
    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        guard window != nil, let layer, layer.animation(forKey: "pulse") == nil else { return }
        // A veil in the card's colour, coming and going over the words: the words seem to dim and brighten.
        layer.backgroundColor = Theme.cardColor.cgColor
        let pulse = CABasicAnimation(keyPath: "opacity")
        pulse.fromValue = 0
        pulse.toValue = 0.65
        pulse.duration = 0.9
        pulse.autoreverses = true
        pulse.repeatCount = .infinity
        pulse.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
        pulse.isRemovedOnCompletion = false
        // A slow fade needs no more than 30 frames a second (the display's 120 composited the window four times as often).
        pulse.preferredFrameRateRange = CAFrameRateRange(minimum: 20, maximum: 30, preferred: 30)
        layer.opacity = 0
        layer.add(pulse, forKey: "pulse")
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        effectiveAppearance.performAsCurrentDrawingAppearance { layer?.backgroundColor = Theme.cardColor.cgColor }
    }
}

/// Words Zero gave the session, not yours: a worker's report to its lead ("Worker ENG-9790 finished: …"), or a watched
/// command's end. One quiet line, as a step is drawn: the icon and the report's first line; a click opens the whole
/// of it under, and closes it again. The report's closing note on how to reply (zerod's, for the agent) stays folded.
/// Turns Zero started that changed nothing for the user (TimelineRow.quiet): one row, opened in place to read them.
struct QuietTurns<Content: View>: View {
    let turns: Int
    /// Whose each one was: a task's session id, or "zero".
    var senders: [String] = []
    @Binding var open: Bool
    @ViewBuilder let content: () -> Content
    @Environment(\.taskLink) private var link

    /// Who they were from, as an event in the conversation: "ENG-1 playground reported back" (then " · nothing needed",
    /// kept whole while this is cut at its end).
    private var from: String {
        var names: [String] = []
        for sender in senders {
            let name = sender == "zero" ? "Zero" : link?.name(sender) ?? "A task"
            if !names.contains(name) { names.append(name) }
        }
        let words: String
        switch names.count {
        case 0: words = turns == 1 ? "An update" : "\(turns) updates"
        // Zero doesn't report back (tasks do): its own are notes.
        case 1 where senders.allSatisfy({ $0 == "zero" }): words = turns == 1 ? "A note from Zero" : "\(turns) notes from Zero"
        case 1: words = names[0] + (turns == 1 ? " reported back" : " reported back \(turns) times")
        case 2: words = "\(turns) updates from \(names[0]) and \(names[1])"
        default: words = "\(turns) updates from \(names[0]) and others"
        }
        return words
    }

    /// `from` without its names, when they don't fit: cut, a name lost its end ("and ot…").
    private var count: String { turns == 1 ? "An update" : "\(turns) updates" }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            // A turn's heading, as WorkBlock's: what happened, and a chevron to open it.
            Button {
                ConversationView.folded = Date()
                open.toggle()
            } label: {
                HStack(spacing: 6) {
                    // Tasks' reports: theirs, in the pixel family. Zero's alone have no icon.
                    if senders.contains(where: { $0 != "zero" }) { PixelIcon("px-robot-smile").padding(.trailing, 2) }
                    HStack(spacing: 0) {
                        ViewThatFits(in: .horizontal) {
                            Text(from).lineLimit(1).fixedSize()
                            Text(count).lineLimit(1).truncationMode(.tail)
                        }
                        Text(" · nothing needed").fixedSize()
                    }
                    NucleoIcon("chevron-down", size: 10).rotationEffect(.degrees(open ? 0 : -90))
                }
                .font(.system(size: 13)).foregroundStyle(.secondary)
                .frame(height: 20)
                .contentShape(Rectangle())
                .tip(open ? "Hide them" : "Show what they said")
            }
            .buttonStyle(.plain)
            .frame(maxWidth: .infinity, alignment: .leading)
            // Opened, its turns sit under the heading as a "Worked for" block's steps do, apart from the next row.
            if open {
                VStack(alignment: .leading, spacing: WorkBlock.stepSpacing) { content() }
                    .padding(.top, WorkBlock.spacing + WorkBlock.first)
            }
        }
    }
}

struct GivenMessage: View {
    let from: String
    let text: String
    let cwd: String
    @State private var open = false
    @Environment(\.taskLink) private var link
    @Environment(\.askInbox) private var inbox

    /// Another task's message, not a worker's report (which says whose it is): the task's name, opening it.
    private var sender: String? {
        guard from != "zero", !text.hasPrefix("Worker "), let link else { return nil }
        return link.name(from)
    }

    /// A worker's report, its name set apart from what it says ("Chain worker, level 2" · "stopped: …").
    private var worker: (name: String, says: String)? {
        guard from != "zero", link != nil else { return nil }
        return AgentIcons.worker(text)
    }

    /// Zero's word that this task was moved under a lead ("Moved under" and the lead's name), or that the lead took a
    /// worker on ("Took on" and the worker's name); the rest (the id, what to do now) is the agent's.
    private var moved: (says: String, name: String, id: String)? {
        guard from == "zero", link != nil else { return nil }
        if let lead = NoticeText.moved(text) { return ("Moved under", lead.name, lead.id) }
        if let worker = NoticeText.adopted(text) { return ("Took on", worker.name, worker.id) }
        return nil
    }

    /// The name at the line's start, opening its task: the sender's, the worker's, or the one a move names.
    private var named: (name: String, id: String)? {
        if let sender { return (sender, from) }
        if let worker { return (worker.name, from) }
        return moved.map { ($0.name, $0.id) }
    }

    /// What zerod joined into one message, a row each: its parts, each with its own sender (`ConversationItem.parts`),
    /// and Zero's words about several asks, each read on its own. Nothing after the first is ever hidden.
    private var pieces: [ConversationItem.GivenPart] { ConversationItem.givenRows(from: from, text: text) }

    var body: some View {
        let each = pieces
        if each.count > 1 {
            // The gap a fold's rows have, so joined or not, two rows stand the same distance apart.
            VStack(alignment: .leading, spacing: WorkBlock.stepSpacing) {
                ForEach(each.indices, id: \.self) { GivenMessage(from: each[$0].from, text: each[$0].text, cwd: cwd) }
            }
        } else {
            row
        }
    }

    private var row: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .top, spacing: 8) {
                Group {
                    // An agent's words (a worker's report, another task's message, its own wake-up) in the pixel
                    // family; Zero's own in the UI's.
                    if let icon = AgentIcons.given(from: from, text: text) {
                        PixelIcon(icon)
                    } else {
                        // An ask's or a run's outcome by its kind's icon, as Earlier and the hover card give it.
                        NucleoIcon(parts.map { $0.command ? "terminal" : "circle-question" } ?? "circle-info", size: 14)
                            .frame(width: 14, height: 16)
                    }
                }
                .foregroundStyle(.secondary)
                // Another task's: its name, then what it says, on one line whatever their lengths, each cut short as
                // needed (the name at its full width squeezed the words beside it into a column of lines). Opened, the
                // whole report is below, first line and all, and the line holds just the name: no height changes.
                if let moved { Text(moved.says).foregroundStyle(.secondary).lineLimit(1).fixedSize() }
                if let named, let link {
                    Button(named.name) { link.open(named.id) }.buttonStyle(.plain).fontWeight(.medium).lineLimit(1)
                        .truncationMode(.tail)
                        // As wide as the name, at most 360 (beyond, it truncates): at the frame's whole width a short
                        // name left a hole before its words.
                        .frame(maxWidth: 360, alignment: .leading).fixedSize()
                        .tip("Open \(named.name)")
                }
                if moved != nil {
                    Spacer(minLength: 0)
                } else {
                    fold
                }
            }
            // Opened, what follows its heading: the heading itself is the row above, said once. Events on what's
            // followed as cards of their own (their text is written for the agent).
            if open, !rest.isEmpty || sender != nil {
                let followed = from == "zero" ? FollowEvents.parse(report) : []
                Group {
                    if followed.isEmpty {
                        MarkdownText(sender != nil ? report : rest, cwd: cwd, size: 13.5, compact: true)
                    } else {
                        FollowedEvents(groups: followed)
                    }
                }
                .padding(.leading, 22)
            }
        }
        .font(.system(size: 12))
    }

    /// The row's words and its chevron, opening the rest under.
    private var fold: some View {
        Button {
            ConversationView.folded = Date()
            open.toggle()
        } label: {
            // The chevron 6 pt after the words, as every fold's; the row still the whole width to click.
            HStack(alignment: .top, spacing: 6) {
                if !(open && sender != nil) {
                    if let parts, parts.command {
                        // A command monospaced, cut at its end; what came of it whole, as Earlier's row reads.
                        HStack(spacing: 0) {
                            Text(parts.name).font(.system(size: 12, design: .monospaced)).lineLimit(1).truncationMode(.tail)
                            Text(" · " + parts.outcome).lineLimit(1).fixedSize()
                        }
                        .foregroundStyle(.secondary)
                    } else {
                        Text(first).foregroundStyle(.secondary).lineLimit(open ? nil : 1).truncationMode(.tail)
                    }
                }
                if !rest.isEmpty || sender != nil {
                    // The line's height (and the info icon's), so on the words' first line's middle, as every fold's.
                    NucleoIcon("chevron-down", size: 10).rotationEffect(.degrees(open ? 0 : -90)).foregroundStyle(.secondary)
                        .frame(height: 16)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    /// Zero's word about an ask, in its parts (`NoticeText.parts`): its name, a command or not, and what came of it.
    private var parts: (name: String, command: Bool, outcome: String)? {
        from == "zero" ? NoticeText.parts(text, ask: { inbox?.store.ask($0) }) : nil
    }

    /// Its first line, as words: the heading of the folded row. Without a closing colon: folded, it read as if the
    /// line after it were what it introduces.
    private var first: String {
        if from == "zero", let headline = NoticeText.headline(text, ask: { inbox?.store.ask($0) }) { return headline }
        let line = worker?.says ?? text.split(whereSeparator: \.isNewline).first.map(String.init) ?? text
        let words = line.replacingOccurrences(of: "**", with: "").replacingOccurrences(of: "`", with: "")
        return words.hasSuffix(":") ? String(words.dropLast()) : words
    }

    /// The report after its first line, which heads the folded row.
    private var rest: String {
        guard let end = report.firstIndex(where: \.isNewline) else { return "" }
        return report[end...].trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// The report without its closing note to the agent on how to reply.
    private var report: String {
        guard let note = text.range(of: "\n\n(It is session ") else { return text }
        return String(text[..<note.lowerBound])
    }
}

/// Events on what a task follows, opened: a card a thing (its short name, its title opening it), its events under it,
/// each with its words and a link to it.
private struct FollowedEvents: View {
    let groups: [FollowEvents.Group]

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(groups.indices, id: \.self) { i in card(groups[i]) }
        }
    }

    private func card(_ group: FollowEvents.Group) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(group.name).foregroundStyle(.secondary).lineLimit(1).fixedSize()
                if !group.title.isEmpty { opening(group.title, group.url) }
                Spacer(minLength: 0)
            }
            ForEach(group.events.indices, id: \.self) { i in
                let event = group.events[i]
                VStack(alignment: .leading, spacing: 4) {
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Circle().fill(.secondary).frame(width: 5, height: 5).alignmentGuide(.firstTextBaseline) { $0[.bottom] + 3.5 }
                        Text(event.summary).lineLimit(2)
                        if event.mine { Text("Possibly yours").foregroundStyle(.secondary).lineLimit(1).fixedSize() }
                        Spacer(minLength: 8)
                        if let url = event.url { opening("View", url) }
                    }
                    if !event.body.isEmpty {
                        Text(event.body).foregroundStyle(.secondary).lineLimit(6).textSelection(.enabled).padding(.leading, 13)
                    }
                }
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.choice, in: RoundedRectangle(cornerRadius: 10))
    }

    /// What opens, as properties have it: medium weight on a dashed underline.
    @ViewBuilder private func opening(_ text: String, _ link: String?) -> some View {
        if let link, let url = URL(string: link) {
            Button {
                LinearLinks.open(url)
            } label: {
                TaskDetails.linked(text)
            }.buttonStyle(.plain).tip("Open " + link)
        } else {
            Text(text).fontWeight(.medium).lineLimit(1)
        }
    }
}

/// A message of yours or an answer, with what shows under it on hover: copy, a menu, and when it was sent.
struct MessageBlock<Content: View>: View {
    let text: String
    let date: Date?
    /// Yours: on the right, as your bubble is.
    let mine: Bool
    let quote: (String) -> Void
    let save: (String) -> Void
    /// Yours: back to just before it.
    var rewind: (() -> Void)? = nil
    /// Whether its time shows: not while its words are still being read out and fading in (its row keeps its room).
    var stamped = true
    /// Yours: what its CLI said of it, after its time, on the same row (so a change of state moves nothing).
    var delivery: DeliveryMark? = nil
    /// The conversation's last message: its time always shows; the others' on hover, as their actions do.
    var last = false
    @ViewBuilder let content: () -> Content
    @State private var hovered = false
    /// The row under it (copy, menu, time): its own room, kept whether shown or not, well clear of the words above
    /// (drawn in the gap below, 6 points under them, it read as part of the message), the timeline's gap under it.
    static var row: CGFloat { 16 }
    static var margin: CGFloat { 11 }
    /// What the row takes under the words: live words keep it too (WorkBlock), so they become an answer without moving.
    static var room: CGFloat { margin + row }
    /// Each action's tile, and the room between its icon (13) and the tile's edge.
    static var tile: CGFloat { 20 }
    static var inset: CGFloat { (tile - 13) / 2 }
    /// Its menu (copy, quote, save) in Zero's own look, hung from the dots.
    @State private var menuID = "message-" + UUID().uuidString
    @State private var menuAnchor = CGRect.zero
    private var menuSections: [SelectorSection] {
        ZeroContextMenu.sections([
            [
                MenuItem("Copy", "copy") { copy() }, MenuItem("Quote in reply", "quote") { quote(text) },
                MenuItem("Save to a scratchpad", "note-3") { save(text) },
            ]
        ])
    }

    /// Its row (time, copy, more) at the trailing edge: under yours, and under an answer that runs right to left, whose
    /// words start there.
    private var atEnd: Bool { mine || Bidi.rightToLeft(text) }

    /// Rewind (yours), copy, and more in a menu: shown on hover.
    private var actions: some View {
        HStack(spacing: 0) {
            if let rewind {
                Button(action: rewind) {
                    NucleoIcon("undo", size: 13).foregroundStyle(.secondary).frame(width: Self.tile, height: Self.tile)
                }
                .buttonStyle(Hovering(radius: 6)).tip("Rewind to here", shortcut: "⎋⎋")
            }
            CopyButton(text: text, size: Self.tile)
            Button {
                WorkspaceSelector.shared.toggle(menuID, kind: .menu, anchor: menuAnchor, rows: { menuSections })
            } label: {
                NucleoIcon("dots", size: 13).foregroundStyle(.secondary).frame(width: Self.tile, height: Self.tile)
            }
            .buttonStyle(Hovering(radius: 6)).tip("More")
            .onGeometryChange(for: CGRect.self) {
                $0.frame(in: .global)
            } action: {
                menuAnchor = $0
            }
        }
        .opacity(hovered || WorkspaceSelector.shared.open == menuID ? 1 : 0)
    }

    var body: some View {
        VStack(alignment: atEnd ? .trailing : .leading, spacing: 0) {
            content()
            // When it was sent, in line with the words' edge; copy and more after it (before it, under yours, so the
            // time is by the words' edge either way), a tile each with nothing between, so the icons sit evenly apart
            // and the time as far from them. They're always there and show on hover (and while their menu is open),
            // the last message's time always: nothing moves as the pointer passes.
            HStack(spacing: 0) {
                if atEnd { actions }
                let timeShown = stamped && (last || hovered || WorkspaceSelector.shared.open == menuID)
                if let date {
                    // Secondary, as times in lists are: tertiary read 1.7:1 on white, decoration not information.
                    Text(When.stamp(date)).font(.system(size: 11.5)).foregroundStyle(.secondary)
                        .padding(atEnd ? .leading : .trailing, Self.inset)
                        .opacity(timeShown ? 1 : 0)
                }
                if let delivery {
                    HStack(spacing: 0) {
                        Text(date == nil ? "" : " · ").foregroundStyle(.secondary).opacity(timeShown ? 1 : 0)
                        delivery
                    }
                    .font(.system(size: 11.5)).foregroundStyle(.secondary).lineLimit(1)
                }
                if !atEnd { actions }
            }
            .frame(height: Self.row)
            .padding(.top, Self.margin)
        }
        .frame(maxWidth: .infinity, alignment: atEnd ? .trailing : .leading)
        .contentShape(Rectangle())
        // The pointer moving onto it, not the page moving under a still pointer (following the end, a turn ending).
        .onContinuousHover { phase in
            switch phase {
            case .active: if Pointer.moved(), !hovered { hovered = true }
            case .ended: hovered = false
            }
        }
    }

    private func copy() {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }
}

/// Where the pointer was when a hovered view last heard of it: content moving under a still pointer finds it where it
/// was; the pointer moving, somewhere else.
@MainActor enum Pointer {
    private static var last: NSPoint?
    static func moved() -> Bool {
        let now = NSEvent.mouseLocation
        defer { last = now }
        return now != last
    }
}

/// A tick for each message of yours, down the left, as Codex has them: brighter for those on screen. Hovering grows the
/// tick under the pointer and, a little, its neighbours, dims the rest, and shows that message with the start of its
/// answer; a click goes there.
struct MessageRail: View, Equatable {
    typealias Mark = OutlineMark
    let marks: [Mark]
    let tracker: ScrollTracker
    /// Room at the left, between the page's edge and the ticks, that answers the pointer as the ticks do: the pointer
    /// can drift to the edge without leaving the rail.
    var inset: CGFloat = 0
    let go: (String) -> Void
    @State private var hovered: Int?
    /// The message under the pointer, by its index in `marks`: a tick standing for several is scrubbed through by
    /// moving within its zone.
    @State private var scrubbed: Int?
    /// The pointer is on the card: it stays, so its links can be clicked.
    @State private var onCard = false

    /// The same marks at the same inset draw the same rail: what's on screen is read from the tracker, inside.
    nonisolated static func == (a: MessageRail, b: MessageRail) -> Bool { a.marks == b.marks && a.inset == b.inset }

    /// How long a tick is, by how far it is from the one hovered.
    private static let lengths: [CGFloat] = [24, 17, 13]
    private static let rest: CGFloat = 10

    var body: some View {
        let visible = tracker.onScreen
        GeometryReader { space in
            // Ten points apart, down to seven when there are many; past that, each tick stands for a run of messages
            // rather than the ticks packing into a block. Moving within a tick's zone scrubs through its run.
            let room = space.size.height * 0.8
            let stride = max(1, Int((CGFloat(marks.count) * 7 / max(room, 1)).rounded(.up)))
            let groups: [Range<Int>] = Swift.stride(from: 0, to: marks.count, by: stride).map { $0..<min($0 + stride, marks.count) }
            let shown = groups.map { marks[$0.lowerBound] }
            let pitch = max(7, min(10, room / CGFloat(max(shown.count, 1))))
            let top = (space.size.height - pitch * CGFloat(shown.count)) / 2
            ZStack(alignment: .topLeading) {
                ForEach(Array(shown.enumerated()), id: \.element.id) { index, mark in
                    let distance = hovered.map { abs($0 - index) }
                    let length = distance.flatMap { $0 < Self.lengths.count ? Self.lengths[$0] : nil } ?? Self.rest
                    // Bright when any message of its run is on screen, not only its first.
                    let bright = hovered.map { $0 == index } ?? groups[index].contains { visible.contains(marks[$0].id) }
                    Capsule().fill(Color.primary.opacity(bright ? 0.85 : 0.25))
                        .frame(width: length, height: 1.5)
                        .offset(x: inset, y: top + pitch * (CGFloat(index) + 0.5) - 0.75)
                }
            }
            // The ticks ease to their lengths; the card (below) is instant.
            .animation(.easeOut(duration: 0.12), value: hovered)
            .frame(width: space.size.width, height: space.size.height, alignment: .topLeading)
            .contentShape(Rectangle())
            .onContinuousHover { phase in
                switch phase {
                case let .active(point):
                    let index = Int(((point.y - top) / pitch).rounded(.down))
                    let inside = point.y >= top - pitch && point.y <= top + pitch * CGFloat(shown.count) + pitch
                    hovered = inside ? min(max(index, 0), shown.count - 1) : nil
                    if let hovered {
                        // Where in the tick's zone: which of its run.
                        let group = groups[hovered]
                        let within = min(max((point.y - (top + pitch * CGFloat(hovered))) / pitch, 0), 0.999)
                        scrubbed = group.lowerBound + Int(within * CGFloat(group.count))
                    } else {
                        scrubbed = nil
                    }
                case .ended:
                    // A moment to cross to the card; it stays while the pointer's on it.
                    Task {
                        try? await Task.sleep(for: .milliseconds(200))
                        if !onCard { hovered = nil; scrubbed = nil }
                    }
                }
            }
            .onTapGesture { if let scrubbed, scrubbed < marks.count { go(marks[scrubbed].id) } }
            .overlay {
                // Not while a menu is open (Floating.menuOpen): back as it closes, the pointer still on it.
                if !Floating.shared.menuOpen, let hovered, hovered < shown.count, let scrubbed, scrubbed < marks.count {
                    // Centred on its tick, kept inside the view near its ends.
                    let y = min(max(top + pitch * (CGFloat(hovered) + 0.5), 60), space.size.height - 60)
                    let mark = marks[scrubbed]
                    // In the margin left of the conversation's column (ConversationView.column) where there's room, so it
                    // covers none of its words; never past the window's edge.
                    let page = tracker.geometry?.containerSize.width ?? 0
                    let margin = (page - min(ConversationView.column, page - 72)) / 2 - (inset + 40) - 12
                    let width = max(160, min(320, max(240, margin), page - (inset + 40) - 12))
                    preview(mark, width: width)
                        .fixedSize()
                        // Links in it open; anywhere else on it goes to the message, as its tick does.
                        .contentShape(RoundedRectangle(cornerRadius: 14))
                        .onTapGesture { go(mark.id) }
                        .onHover { inside in
                            onCard = inside
                            if !inside { self.hovered = nil; self.scrubbed = nil }
                        }
                        .position(x: inset + 40 + width / 2, y: y)
                }
            }
        }
        // Past the ticks, the rail reaches to where the card begins: the pointer crosses to it without leaving.
        .frame(width: inset + 40)
    }

    private func preview(_ mark: Mark, width: CGFloat) -> some View {
        let inline = { (text: String) in
            (try? AttributedString(markdown: text, options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace)))
                ?? AttributedString(text)
        }
        let firstLine = mark.text.split(separator: "\n").first.map(String.init) ?? mark.text
        return VStack(alignment: .leading, spacing: 5) {
            Text(firstLine).font(.system(size: 13.5, weight: .semibold)).lineLimit(1)
            if let answer = mark.answer {
                Text(inline(answer.replacingOccurrences(of: "\n", with: " "))).font(.system(size: 13)).foregroundStyle(.secondary)
                    .lineLimit(3)
            }
        }
        .padding(.horizontal, 14).padding(.vertical, 12)
        .frame(width: width, alignment: .leading)
        .modifier(MenuCard(radius: 12, linear: true))
    }
}

/// Where a conversation is scrolled to and which of its turns are on screen. Its own object, read only by what shows
/// them (the scrollbar, the way down, the rail), so scrolling redraws them and not every message.
@Observable final class ScrollTracker {
    var geometry: ScrollGeometry?
    /// The blocks on screen, by the message of yours each answers to.
    var seen: [String: String] = [:]
    /// Where each message of yours starts in the conversation's column (`column`'s space): which turns are on screen,
    /// read against the visible rect, for the rail. Scroll visibility alone reported none on a page opened at its end.
    var starts: [String: CGFloat] = [:]
    static let column = "conversationColumn"

    /// The turns on screen, by the message of yours each starts at: from `seen`, and from where they lie.
    var onScreen: Set<String> {
        var out = Set(seen.values)
        guard let visible = geometry?.visibleRect, !starts.isEmpty else { return out }
        let ordered = starts.sorted { $0.value < $1.value }
        for (index, start) in ordered.enumerated() {
            let end = index + 1 < ordered.count ? ordered[index + 1].value : .infinity
            if start.value < visible.maxY, end > visible.minY { out.insert(start.key) }
        }
        return out
    }
    /// The conversation's own height (without the room an answered card keeps): read when a card leaves, never by a
    /// view's body, so its every change redraws nothing.
    var columnHeight: CGFloat = 0
    /// The page is where it's meant to be (following the end, or holding a message just sent at the top), however far
    /// the end is while the room there grows ahead of the scroll: no way down then (it flashed for a few frames).
    var held = false
    /// Until when the page slides to its end (or a message just sent to the top): an instant scroll meanwhile cut the
    /// slide short, the page jumping instead.
    @ObservationIgnored var slideEnds = Date.distantPast
    /// The scroll view the conversation is in (ScrollHandle), which the glide to the end moves directly: through the
    /// conversation's ScrollPosition, each of its frames (60 a second while words stream in) re-ran the conversation's
    /// whole body. Unobserved: nothing draws from it.
    @ObservationIgnored weak var scroller: NSScrollView?
    /// Its clip view's origin was the offset SwiftUI read, when SwiftUI last read it: only then is it moved directly.
    @ObservationIgnored var scrollerAgrees = false
}

/// Finds the scroll view around the view it's in, for ScrollTracker.scroller.
struct ScrollHandle: NSViewRepresentable {
    let tracker: ScrollTracker

    final class Handle: NSView {
        weak var tracker: ScrollTracker?
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            tracker?.scroller = window == nil ? nil : enclosingScrollView
            // At its end it stops, as the composer does: no bounce past it.
            enclosingScrollView?.verticalScrollElasticity = .none
        }
    }

    func makeNSView(context: Context) -> Handle {
        let handle = Handle()
        handle.tracker = tracker
        return handle
    }

    func updateNSView(_ handle: Handle, context: Context) { handle.tracker = tracker }
}

/// Back to the latest, once it's well below what's on screen.
struct WayDown: View {
    let tracker: ScrollTracker
    /// Away from the end whatever the scroll says: a window jumped to, the latest not loaded.
    var away = false
    /// Said in words, a pill in the arrow's place: "Back to the ask", gone to a passage from one.
    var label: String? = nil
    let go: () -> Void

    /// Its height, the arrow's and the pill's.
    static let height: CGFloat = 32

    /// Whether it shows: away from the latest, or well above the end (not while held there). The page's fade reads it
    /// too, reaching up to the arrow while it shows (Feathered).
    static func shows(_ tracker: ScrollTracker, away: Bool) -> Bool {
        if away { return true }
        guard !tracker.held, let g = tracker.geometry else { return false }
        return g.contentSize.height + g.contentInsets.bottom - (g.contentOffset.y + g.containerSize.height) > 200
    }

    var body: some View {
        if Self.shows(tracker, away: away) {
            Button(action: go) {
                if let label {
                    HStack(spacing: 6) {
                        NucleoIcon("arrow-up", size: 12).rotationEffect(.degrees(180))
                        Text(label).font(.system(size: 12, weight: .medium))
                    }
                    .foregroundStyle(.primary)
                    .padding(.leading, 10).padding(.trailing, 12).frame(height: Self.height).background(
                        Theme.card, in: Capsule(style: .circular)
                    )
                    .overlay(Capsule(style: .circular).strokeBorder(Theme.stroke))
                } else {
                    NucleoIcon("arrow-up", size: 14).rotationEffect(.degrees(180)).foregroundStyle(.primary)
                        .frame(width: Self.height, height: Self.height).background(Theme.card, in: Circle())
                        .overlay(Circle().strokeBorder(Theme.stroke))
                }
            }
            .buttonStyle(.plain).tip(label == nil ? "Go to the latest" : "")
            .transition(.opacity)
        }
    }
}

/// A scrollbar as arsenstorm.com has one: a thin rounded thumb on no track, the full height of what scrolls; it
/// widens under the pointer and drags. Sideways (`.horizontal`), the same along the bottom edge.
struct ThinScrollbar: View {
    let tracker: ScrollTracker
    var axis: Axis = .vertical
    let scrollTo: (CGFloat) -> Void
    @State private var hovered = false
    @State private var dragFrom: CGFloat?
    /// Shown while scrolling and a moment after, as macOS's overlay scrollbars are; held while it's pointed at or dragged.
    @State private var shown = false
    @State private var hiding: Task<Void, Never>?

    var body: some View {
        let across = axis == .vertical
        GeometryReader { space in
            if let geometry = tracker.geometry {
                // What's on screen against the whole of it, insets and all, in ScrollPosition's points (from the content's
                // top, where the offset has the top inset in it): given the offset, a press jumped the list by its inset,
                // and the end was out of reach by both. Past either end (a bounce) counts as the end.
                let insets = geometry.contentInsets
                let before = across ? insets.top : insets.leading
                let after = across ? insets.bottom : insets.trailing
                let content = across ? geometry.contentSize.height : geometry.contentSize.width
                let total = content + before + after
                let visible = min(across ? geometry.containerSize.height : geometry.containerSize.width, total)
                if total > visible + 1 {
                    let track = (across ? space.size.height : space.size.width) - 8
                    let length = max(32, track * visible / total)
                    let room = total - visible
                    let scrolled = across ? geometry.contentOffset.y : geometry.contentOffset.x
                    let offset = min(max(scrolled + before, 0), room)
                    let along = 4 + (track - length) * offset / room
                    let thick: CGFloat = hovered || dragFrom != nil ? 6 : 4
                    Capsule().fill(Theme.thumb)
                        .frame(width: across ? thick : length, height: across ? length : thick)
                        .opacity(shown || hovered || dragFrom != nil ? 1 : 0)
                        .frame(width: across ? 12 : length, height: across ? length : 12)
                        .contentShape(Rectangle())
                        .position(
                            x: across ? space.size.width - 6 : along + length / 2, y: across ? along + length / 2 : space.size.height - 6
                        )
                        .onHover { inside in
                            withAnimation(.easeOut(duration: 0.12)) { hovered = inside }
                            if !inside { reveal() }
                        }
                        .gesture(
                            DragGesture(minimumDistance: 0)
                                .onChanged { drag in
                                    let start = dragFrom ?? offset
                                    if dragFrom == nil { dragFrom = start }
                                    let moved = (across ? drag.translation.height : drag.translation.width) * room / max(track - length, 1)
                                    scrollTo(min(max(start + moved, 0), room))
                                }
                                .onEnded { _ in
                                    dragFrom = nil; reveal()
                                })
                }
            }
        }
        .frame(width: across ? 12 : nil, height: across ? nil : 12)
        .onChange(of: across ? tracker.geometry?.contentOffset.y : tracker.geometry?.contentOffset.x) { reveal() }
    }

    /// Shown now, faded out once scrolling has stopped for a moment.
    private func reveal() {
        if !shown { withAnimation(.easeOut(duration: 0.12)) { shown = true } }
        hiding?.cancel()
        hiding = Task {
            try? await Task.sleep(for: .milliseconds(1200))
            guard !Task.isCancelled, !hovered, dragFrom == nil else { return }
            withAnimation(.easeOut(duration: 0.3)) { shown = false }
        }
    }
}

/// The chat's scrollbar on any scroll view: the system's hidden, this one drawn over the right edge, dragged to scroll.
struct ThinScrollbars: ViewModifier {
    /// How far past the scroll view's right edge the bar sits: a sidebar's runs in its padding, at the sidebar's edge.
    var outset: CGFloat = 0
    /// Where it's scrolled, kept by this name: back there on coming back to it (back and forward, or Zero reopened).
    var remember: String? = nil
    /// A scroll view that scrolls sideways (a pad's wide table): the bar along its bottom edge. Not remembered.
    var axis: Axis = .vertical
    /// The view's own position, when it scrolls itself as well (a sidebar revealing a row): one way to scroll it, not
    /// a ScrollViewReader beside this binding.
    var external: Binding<ScrollPosition>? = nil
    @State private var tracker = ScrollTracker()
    @State private var position = ScrollPosition()
    /// The remembered place, until the list is back at it: put back once its content reaches that far. Put back on the
    /// turn after it appeared, a list whose rows weren't laid out yet stayed at its top (gallery 27: 153, then -12).
    @State private var restoring: (y: Double, from: ScrollPosition)?
    private var bound: Binding<ScrollPosition> { external ?? $position }

    func body(content: Content) -> some View {
        content
            .scrollIndicators(.never)
            .scrollPosition(bound)
            .onScrollGeometryChange(for: ScrollGeometry.self, of: { $0 }) { _, now in
                tracker.geometry = now
                restore(now)
            }
            .overlay(alignment: axis == .vertical ? .trailing : .bottom) {
                if axis == .vertical {
                    ThinScrollbar(tracker: tracker) { bound.wrappedValue.scrollTo(y: $0) }.padding(.trailing, 2).offset(x: outset)
                } else {
                    ThinScrollbar(tracker: tracker, axis: .horizontal) { bound.wrappedValue.scrollTo(x: $0) }.padding(.bottom, 2)
                }
            }
            .onScrollPhaseChange { _, phase in
                // The user's own scroll: their place now, not the remembered one.
                let own: [ScrollPhase] = [.tracking, .interacting, .decelerating]
                if own.contains(phase) { restoring = nil }
                if phase == .idle { keep() }
            }
            .onDisappear(perform: keep)
            .onAppear {
                guard axis == .vertical, let remember, let y = ScrollMemory.offsets[remember], y > 0 else { return }
                restoring = (y, bound.wrappedValue)
                DispatchQueue.main.async { restore(tracker.geometry) }
                // A list shorter now than it was left (pads gone, a folder closed) never reaches it: as far as it goes,
                // then, rather than waiting on, to jump there when a folder opens later.
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
                    guard let wanted = restoring else { return }
                    restoring = nil
                    if bound.wrappedValue == wanted.from { bound.wrappedValue.scrollTo(y: wanted.y) }
                }
            }
    }

    /// Back to the remembered place once the content reaches it (before, the scroll stops short, at the top). Not
    /// when something else has scrolled it first (a reveal of the open row, the thumb): that place stands.
    private func restore(_ g: ScrollGeometry?) {
        guard let wanted = restoring, let g else { return }
        let reach = g.contentSize.height + g.contentInsets.top + g.contentInsets.bottom - g.containerSize.height
        if bound.wrappedValue != wanted.from {
            restoring = nil
        } else if reach >= wanted.y - 0.5 {
            restoring = nil
            DispatchQueue.main.async { bound.wrappedValue.scrollTo(y: wanted.y) }
        }
    }

    /// As a point `scrollTo(y:)` takes back: the offset with its top inset (a list's margin), or each return came
    /// back that much higher.
    private func keep() {
        // Not back at the remembered place yet: what shows isn't a place the user left it at.
        guard axis == .vertical, restoring == nil, let remember, let g = tracker.geometry else { return }
        ScrollMemory.offsets[remember] = max(0, g.contentOffset.y + g.contentInsets.top)
    }
}

extension View {
    /// The one scrollbar Zero has, the chat's, on this scroll view.
    func thinScrollbar(outset: CGFloat = 0, remember: String? = nil, position: Binding<ScrollPosition>? = nil) -> some View {
        modifier(ThinScrollbars(outset: outset, remember: remember, external: position))
    }

    /// The same bar on a scroll view that scrolls sideways, along its bottom edge.
    func thinScrollbar(_ axis: Axis) -> some View {
        modifier(ThinScrollbars(axis: axis))
    }
}

/// Where pages and conversations were scrolled to, kept across going back and forward and across Zero reopening.
enum ScrollMemory {
    /// A page's offset, by name.
    static var offsets: [String: Double] {
        get { UserDefaults.standard.dictionary(forKey: "scrollOffsets") as? [String: Double] ?? [:] }
        set { UserDefaults.standard.set(newValue, forKey: "scrollOffsets") }
    }

    /// A conversation's place: the block at the top of the screen, and the message of yours it answers (to load back
    /// to when it isn't loaded). None: at its end.
    static func place(in conversation: String) -> (block: String, turn: String)? {
        guard let kept = (UserDefaults.standard.dictionary(forKey: "chatScroll") as? [String: [String]])?[conversation], kept.count == 2
        else { return nil }
        return (kept[0], kept[1])
    }

    /// A message just sent, held at the top of the page with the room under it for its answer (the conversation's lift).
    static func lift(in conversation: String) -> String? {
        (UserDefaults.standard.dictionary(forKey: "chatLift") as? [String: String])?[conversation]
    }

    static func keepLift(_ id: String?, in conversation: String) {
        var all = UserDefaults.standard.dictionary(forKey: "chatLift") as? [String: String] ?? [:]
        guard all[conversation] != id else { return }
        all[conversation] = id
        UserDefaults.standard.set(all, forKey: "chatLift")
    }

    static func keep(_ place: (block: String, turn: String)?, in conversation: String) {
        var all = UserDefaults.standard.dictionary(forKey: "chatScroll") as? [String: [String]] ?? [:]
        all[conversation] = place.map { [$0.block, $0.turn] }
        UserDefaults.standard.set(all, forKey: "chatScroll")
    }
}

/// The same scrollbar for AppKit's scroll views (a pad's text, a command's output): the thumb only, in the chat's
/// zinc, thin until the pointer is on it.
final class ThinScroller: NSScroller {
    override class var isCompatibleWithOverlayScrollers: Bool { true }
    override class func scrollerWidth(for controlSize: NSControl.ControlSize, scrollerStyle: NSScroller.Style) -> CGFloat { 12 }
    private var hovered = false

    override func drawKnobSlot(in slotRect: NSRect, highlight flag: Bool) {}

    override func drawKnob() {
        let knob = rect(for: .knob)
        let width: CGFloat = hovered ? 6 : 4
        let bar = NSRect(x: knob.maxX - width - 2, y: knob.minY + 4, width: width, height: max(knob.height - 8, 24))
        NSColor(Theme.thumb).setFill()
        NSBezierPath(roundedRect: bar, xRadius: width / 2, yRadius: width / 2).fill()
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: bounds, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }
    override func mouseEntered(with event: NSEvent) { hovered = true; needsDisplay = true }
    override func mouseExited(with event: NSEvent) { hovered = false; needsDisplay = true }
}

/// Rows standing in for older messages while they're fetched: a message of yours and an answer, as bars.
/// The top of a conversation with more above it: nothing while idle, "Loading earlier…" while a page comes in. One
/// height either way, so nothing moves.
struct LoadingEarlier: View {
    let loading: Bool
    var body: some View {
        HStack(spacing: 8) {
            if loading {
                Spinner().frame(width: 12, height: 12)
                Text("Loading earlier…").font(.system(size: 12)).foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, minHeight: 24, maxHeight: 24)
    }
}

struct SkeletonTurns: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            ForEach(0..<2, id: \.self) { _ in
                RoundedRectangle(cornerRadius: 14).fill(Theme.chip).frame(width: 260, height: 36).frame(
                    maxWidth: .infinity, alignment: .trailing)
                VStack(alignment: .leading, spacing: 9) {
                    ForEach([0.92, 0.78, 0.86, 0.45], id: \.self) { fraction in
                        GeometryReader { space in
                            RoundedRectangle(cornerRadius: 4).fill(Theme.chip).frame(width: space.size.width * fraction, height: 10)
                        }
                        .frame(height: 10)
                    }
                }
            }
        }
        .opacity(0.7)
    }
}

/// A step as one line, for the working bar's latest: what it is, not its card (a command's box, cut to a line, was
/// half a box). Running, a spinner; done, a tick; failed, a cross. Drawn as the step's own row is (StepRow: its size,
/// tone and spacing), so opening the block changes nothing about the line.
struct StepLine: View {
    let item: ConversationItem
    @Environment(\.advisorName) private var advisorName

    var body: some View {
        HStack(spacing: 8) {
            Group {
                if case let .tool(name, _) = item.kind, ToolNames.isAdvisor(name), item.status == .done {
                    NucleoIcon(ToolNames.advisorIcon, size: 13).frame(width: 14, height: 16)
                } else {
                    StatusIcon(status: item.status)
                }
            }
            .allowsHitTesting(false)
            // Only a web page's link takes a click: the rest of the line is the step's state, read.
            if case let .tool(name, detail) = item.kind, !ToolNames.isAdvisor(name), ToolNames.link(detail) != nil {
                HStack(spacing: 0) {
                    Text(ToolNames.name(name) + "  ").fontWeight(.medium).lineLimit(1).allowsHitTesting(false)
                    ToolDetail(detail: detail)
                }
            } else {
                text.lineLimit(1).truncationMode(.tail).allowsHitTesting(false)
            }
        }
        .font(.system(size: 12))
        .foregroundStyle(.secondary)
    }

    @ViewBuilder private var text: some View {
        switch item.kind {
        case let .command(command, _, _, _, _, description):
            if description.isEmpty {
                Text("$ " + CommandText.line(command)).font(.system(size: 12, design: .monospaced))
            } else {
                Text(description)
            }
        case let .tool(name, detail) where ToolNames.isAdvisor(name):
            Text(ToolNames.advisor(advisorName)).fontWeight(.medium) + Text("  " + detail).foregroundStyle(.tertiary)
        case let .tool(name, detail):
            Text(ToolNames.name(name)).fontWeight(.medium) + Text("  " + ToolNames.detail(detail)).foregroundStyle(.tertiary)
        case let .fileChange(changes): Text("Edited " + changes.map { ($0.path as NSString).lastPathComponent }.joined(separator: ", "))
        case let .agent(text, _), let .reasoning(text), let .plan(text): Text(text.split(separator: "\n").first.map(String.init) ?? "")
        case let .notice(text, _): Text(text)
        case let .table(title, _, rows): Text(title.isEmpty ? "A table of \(rows.count)" : title)
        case let .user(text, _): Text((ConversationItem.from(text)?.text ?? text).split(separator: "\n").first.map(String.init) ?? "")
        }
    }
}

/// Words as they're read out, as Codex reveals them (measured from a recording): on Playback's clock, not as they
/// arrive, about 240 characters a second whatever the bursts, faster when much is waiting; each run the clock passes
/// fades in from nothing, linearly, over 700 ms, so the newest words are an even gradient a line or so long. Nothing
/// moves, blurs or scales; no pause at a wrap, a paragraph or a bullet.
struct StreamingText: View {
    let readout: Readout
    let text: String
    let cwd: String
    @Environment(\.linkTask) private var task
    /// Its item still arriving: read out the GPU way until it's whole, though reading catches up with it now and then
    /// (each catch-up was otherwise a switch to the finished text and back, the view and its layout made anew).
    var growing = false

    var body: some View {
        // Revealed by Core Animation (RevealText), this reads only whether it's done: not every tick.
        if RevealText.on, !readout.done || growing {
            RevealText(readout: readout, text: text, cwd: cwd)
        } else {
            drawn
        }
    }

    @ViewBuilder private var drawn: some View {
        let total = text.count
        let shown = min(readout.shown, total)
        if readout.done && shown >= total {
            // Styled here and now (its blocks are kept from reading it out, so it's quick): a long text is otherwise
            // styled off the main thread, and the answer just read out showed as raw Markdown meanwhile, the page
            // jumping as it went from one to the other.
            let _ = MarkdownText.render(
                text, size: 14.5, compact: false,
                links: MarkdownText.links(cwd: cwd, yours: false, task: task))
            MarkdownText(text, cwd: cwd, size: 14.5)
        } else {
            // Read here so the clock's tick redraws this, and only this.
            let _ = readout.now
            MarkdownText(String(text.prefix(shown)), cwd: cwd, size: 14.5).streaming(true)
                .fading(shown: shown, alpha: { [readout] in readout.alpha($0) })
        }
    }
}

extension Date {
    /// One beat for every once-a-second clock (Working for 12s, a command's time): started each from its own now, they
    /// ticked out of step, a separate update of the window each.
    static let zeroBeat = Date(timeIntervalSinceReferenceDate: 0)
}

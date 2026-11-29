import AppKit
import Observation
import SwiftUI
import ZeroCore

struct CardView: View {
    let ask: Ask
    @Bindable var controller: InboxController
    var focus: FocusState<String?>.Binding

    /// Flat: no card of its own (the inbox page, a task's status). It's the one thing being looked at, so it shows in
    /// full: its words and command unfolded, never dimmed.
    var flat = false
    /// Who asked, under the question: left out where that's already plain (a task's own status).
    var showsByline = true
    /// The agent's name in the byline: left out where the page is already that agent's (an agent's filter).
    var namesAgent = true
    /// Folds the card back to its row (the inbox page): an × at the header's end.
    var onFold: (() -> Void)?

    init(
        ask: Ask, controller: InboxController, focus: FocusState<String?>.Binding, flat: Bool = false, showsByline: Bool = true,
        namesAgent: Bool = true, onFold: (() -> Void)? = nil
    ) {
        self.ask = ask
        self.controller = controller
        self.focus = focus
        self.flat = flat
        self.showsByline = showsByline
        self.namesAgent = namesAgent
        self.onFold = onFold
        // A card already seen is shown as it is from its first frame, even in a view built afresh.
        _entered = State(initialValue: controller.seen.contains(ask.id))
    }

    private var selected: Bool { controller.selected == ask.id }
    /// A command it can't run here, for you to run yourself and say how it went: a two-step card.
    /// A command for you to run yourself (an agent's question with `--code`: another machine's shell, sudo), laid out as
    /// steps. An approval's command is the agent's own, to allow or not, so it's never this.
    private var manual: Bool { (ask.kind == .question || ask.kind == .choice) && ask.command != nil }

    /// A step's number in plain secondary words, never an option's key cap: pressing 1 picks the first option, not a step.
    private func step(_ number: Int, _ title: String) -> some View {
        HStack(spacing: 6) {
            Text("\(number).").foregroundStyle(.secondary).monospacedDigit()
            Text(title)
        }
        .font(.system(size: 13, weight: .semibold))
    }
    /// With several questions open, the waiting ones your keys won't answer step back; finished cards never dim.
    /// Flat (on the inbox page, in a task's status), it's the one being looked at: never dimmed.
    private var dimmed: Bool { !flat && ask.state == .waiting && !selected && controller.waitingCards > 1 }

    @State private var commandExpanded = false
    /// A call said in words (Ask.folded): shown on request.
    @State private var callShown = false
    /// The ask's context, unfolded.
    @State private var contextShown = false
    @State private var scriptExpanded = false
    /// False until the entrance has played; cards already seen start true.
    @State private var entered = false
    /// Heights of the command box and the options while waiting; the terminal takes exactly their space.
    private var commandHeight: CGFloat { controller.measured[ask.id]?.command ?? 36 }
    private var optionsHeight: CGFloat { controller.measured[ask.id]?.options ?? 126 }
    private static let collapsedLines = 8
    /// What a lost run's card says under its output, and Earlier under its pill: one set of words for both.
    static let lostLine = "Check what it did before running it again"

    /// The header carries who and why: agent, the agent's own title as context (`Ask.titleLine`), and the live state.
    private var context: String? { ask.titleLine }

    /// Where the command runs, when that isn't simply the agent's own folder.
    private var folder: String? { ask.cwd == ask.agent.cwd ? nil : ask.cwd }

    /// The text under the question: why a run or permission is wanted, an approval's detail, a question's --body.
    private var supporting: String? {
        switch ask.kind {
        case .run, .permission, .approve: ask.body
        case .question, .choice: ask.detail
        default: nil
        }
    }

    /// Under the question: the agent's name when cards from several agents share the inbox, and the context.
    private var byline: String? {
        let who =
            controller.agentFilter == nil && namesAgent ? controller.store.displayName(of: ask.agent.name, label: ask.agent.label) : nil
        // Other agents asking for this same run wait on this card.
        let twins = controller.store.twins[ask.id] ?? 0
        let also = twins > 0 ? "and \(twins) other agent\(twins == 1 ? "" : "s")" : nil
        let parts = [[who, also].compactMap { $0 }.joined(separator: " "), context].compactMap { $0?.isEmpty == false ? $0 : nil }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    private var commandIsLong: Bool {
        guard let command = ask.command else { return false }
        return command.split(separator: "\n", omittingEmptySubsequences: false).count > Self.collapsedLines || command.count > 400
    }

    var body: some View {
        if ask.kind == .message { messageBubble } else { card.opensPaths().agentProof() }
    }

    /// The user's message to the agent: a bubble on the right with a small time beside it, no header and no
    /// dismiss; delivery trouble shows underneath.
    private var messageBubble: some View {
        VStack(alignment: .trailing, spacing: 4) {
            // Yours are solid: black in light mode, white in dark, the text in the opposite.
            HuggingWidth(max: 260) {
                Text(ask.body).font(.system(size: 13)).foregroundStyle(Theme.onKnob).textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.horizontal, 14).padding(.vertical, 12)
            }
            .background(Theme.knob)
            .clipShape(RoundedRectangle(cornerRadius: 18))
            if ask.status == "starting" {
                Text("Starting…").font(.system(size: 12)).foregroundStyle(.tertiary).padding(.trailing, 6)
            }
        }
        .frame(maxWidth: .infinity, alignment: .trailing)
    }

    private var card: some View {
        Group {
            // Whether the task is done: the whole card in the done question's shades, a question still.
            if flat { cardContent.clipped() } else { cardContent.background(done ? Theme.doneSurface : .clear).card() }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
        .onHover { if $0, ask.state == .waiting { controller.select(ask.id) } }
        .onTapGesture { controller.select(ask.id) }
        // First showing: it joins at the bottom of the stack, so it rises 8 pt with a fade, as the stack grows (same
        // curve and length, InboxView). Seen cards appear as they are; under Reduce Motion it only fades.
        .offset(y: entered || Motion.reduced ? 0 : 8)
        .opacity(entered ? 1 : 0)
        .onAppear {
            if controller.seen.contains(ask.id) {
                entered = true
            } else {
                controller.seen.insert(ask.id)
                withAnimation(Motion.enter) { entered = true }
            }
        }
    }

    private var cardContent: some View {
        VStack(alignment: .leading, spacing: docked ? 10 : 12) {
            if ask.kind == .note { noteText } else { header }
            aboutLine
            // Why the agent wants it, or what it found, in its own words: six lines, the rest a click away.
            if let supporting, !supporting.isEmpty { supportingText(supporting) }
            if let pictures = ask.images, !pictures.isEmpty { picturesRow(pictures) }
            // The fold first, what it opens under it: the button stays under the pointer for the second click.
            if let more = ask.context, !more.isEmpty {
                foldButton(contextShown ? "Hide details" : "Show details", $contextShown)
                if contextShown {
                    // Headings at the text's size: an agent's # never outranks the question it supports.
                    MarkdownText(more, cwd: ask.agent.cwd ?? ask.cwd, size: 13, compact: true).environment(\.linkTask, task)
                        .padding(.horizontal, 10).padding(.vertical, 12).frame(maxWidth: .infinity, alignment: .leading)
                        .cardWell()
                }
            }
            discussion
            if showsTerminal {
                terminal
                if ask.state == .answered { ranRows }
            } else if let command = ask.command, ask.folded == true {
                // What it writes, as it will read there.
                if let preview = ask.preview, !preview.isEmpty {
                    MarkdownText(preview, cwd: ask.agent.cwd ?? ask.cwd, size: 13).environment(\.linkTask, task)
                        .padding(.horizontal, 10).padding(.vertical, 12).frame(maxWidth: .infinity, alignment: .leading)
                        .cardWell()
                }
                foldButton(callShown ? "Hide the call" : "Show the call", $callShown)
                if callShown { commandBox(command) }
            } else if let command = ask.command {
                commandBlock(command)
            }
            if showsOptions { options }
            footer
        }
        // A reply hugs its text like a chat bubble, up to about 65% of the column, and sits left.
        .modifier(BubbleWidth(hug: ask.kind == .note, max: 220))
        .opacity(dimmed ? 0.55 : 1) // 0.45 left light-mode text with too small an L gap to read
        .padding(.horizontal, flat ? 16 : 14).padding(.vertical, ask.kind == .note ? 12 : 14)
    }

    /// A run that has started (or finished) shows its terminal in place of the command; its options stay under it.
    private var showsTerminal: Bool { ask.kind == .run && (ask.state == .running || ask.state == .answered) }

    /// Options carry the state: the chosen row is grey with a spinner while it can still be taken back, then green with
    /// a tick once delivered; grey with a tick for a refusal; red when it can't reach the agent. The rest dim. A typed
    /// answer shows as a row of its own.
    /// Not for a reply: an empty options stack still cost the column's 12 pt below the text.
    private var showsOptions: Bool { ask.kind != .note }

    private var decided: Bool { ask.state != .waiting }

    /// The question leads; beneath it, who (in the inbox, where cards from
    /// several agents sit together) and the agent's own title for it.
    private var header: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            VStack(alignment: .leading, spacing: 3) {
                // Not selectable: as a selectable text (an AppKit view of its own) it went blank, docked, as the user typed
                // in the composer, and showed again only once selected.
                // The question itself, in every state (`Ask.headline`); its state is a pill beside it (`statePill`).
                Text(linked(ask.headline, size: 15, weight: .semibold)).font(.system(size: 15, weight: .semibold)).tint(.primary)
                    .fixedSize(horizontal: false, vertical: true)
                if showsByline, let byline {
                    Text(byline).font(.system(size: 12)).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            Spacer(minLength: 8)
            // No time and no dismiss: a finished card folds into Earlier, or leaves the inbox when it next opens.
            // The pill's room kept from the start, as wide as the widest it can show: the headline never rewraps when the
            // card is declined or expires.
            ZStack(alignment: .trailing) {
                ForEach(pillWords, id: \.self) { StatePill(text: $0, color: Theme.quiet).fixedSize().hidden() }
                if let statePill {
                    StatePill(text: statePill, color: ask.delivery == .failed ? Theme.blocked : ask.lost ? Theme.trouble : Theme.quiet)
                        .fixedSize()
                }
            }
            // A run's: an approved MCP server is also running for a moment, while Zero gives it out.
            if ask.state == .running && ask.kind == .run {
                // Its output followed in the user's terminal app, as it comes.
                if let log = ask.runLog {
                    Button("Terminal") { TerminalApp.follow(log, title: ask.title) }
                        .buttonStyle(.plain).font(.system(size: 12, weight: .medium)).foregroundStyle(.secondary)
                }
                Button("Stop") { controller.store.cancelRun(ask.id) }
                    .buttonStyle(.plain).font(.system(size: 12, weight: .medium)).foregroundStyle(Theme.errorText)
            }
            if let onFold {
                Button(action: onFold) {
                    NucleoIcon("xmark", size: 11).foregroundStyle(.secondary).frame(width: 24, height: 24)
                }
                .buttonStyle(Hovering(radius: 6)).tip("Fold it back")
                // Centred on the headline's first line, not hung from its baseline.
                .alignmentGuide(.firstTextBaseline) { $0[VerticalAlignment.center] + 5 }
            }
        }
    }

    /// Every word `statePill` can say for this kind.
    private var pillWords: [String] {
        ask.kind == .run ? ["Running", "Ran", "Lost", "Declined", "Expired", "Not sent"] : ["Declined", "Expired", "Not sent"]
    }

    /// A card's state, as one pill by its question (which stays the headline), for every kind: a run's Running and Ran,
    /// anyone's Declined and Expired. A lost run's Lost, in trouble's colour, as Earlier has it, its line under it
    /// saying what to do; an answer Zero couldn't get to the agent, Not sent, in trouble's colour, before its state;
    /// an answer shows in its ticked row.
    private var statePill: String? {
        if ask.delivery == .failed { return "Not sent" }
        switch ask.state {
        case .running where ask.kind == .run: return "Running"
        case .answered where ask.kind == .run: return ask.lost ? "Lost" : "Ran"
        case .declined: return "Declined"
        case .expired: return "Expired"
        default: return nil
        }
    }

    /// Ran and failed, or lost: how it ended, in one slot under its output (its options follow, as every card keeps
    /// them). Its room is taken from the terminal (`terminal`), so the card keeps one height for ran, failed and lost.
    @ViewBuilder private var ranRows: some View {
        if ask.lost {
            Text(Self.lostLine).font(.system(size: 12)).foregroundStyle(Theme.trouble.text)
                .lineLimit(1).frame(height: 16, alignment: .leading)
        } else if let code = ask.exitCode, code != 0 {
            Text("Exited \(code)").font(.system(size: 12)).foregroundStyle(Theme.errorText).frame(height: 16, alignment: .leading)
        }
    }

    /// An agent's words and nothing else; the time is in Earlier once the card folds away.
    @ViewBuilder private var noteText: some View {
        MarkdownText(ask.body, cwd: ask.agent.cwd ?? ask.cwd).environment(\.linkTask, task)
        if ask.status == "blocked" { StatePill(text: "Blocked", color: Theme.blocked) }
    }

    /// Its words with what they name made links, as a message's are: a Linear ticket, a pull request (repo#123, #123 in
    /// the agent's own repository), a commit, a Slack channel; "#anchor", a passage of its task's conversation.
    /// Drawn as every link in prose: the primary colour (the view's tint), medium, a solid underline; no blue.
    private func linked(_ words: String, size: CGFloat, weight: Font.Weight = .medium) -> AttributedString {
        let links = MarkdownText.links(cwd: ask.agent.cwd ?? ask.cwd, yours: false, task: task)
        return MarkdownText.inline(task.map { TaskLinks.absolute(words, task: $0) } ?? words, links: links)
            .proseLinks(size: size, weight: weight)
    }

    /// The zerod task that asked: what its About and "#anchor" links point into.
    private var task: String? { ask.agent.runtime == "zerod" ? ask.agent.ref : nil }

    /// What it's about, quietly under the question: the agent's words just before it, or the heading it named. "About"
    /// grey; its title primary, as every property link, going to those words in the conversation.
    @ViewBuilder private var aboutLine: some View {
        // Docked under the very words it's about, it would repeat them: there only when they're further up (its one
        // link back to them), and always in the inbox.
        if let about = ask.about, let task, !(docked && about.item == lastSaid) {
            HStack(spacing: 5) {
                Text("About")
                Button {
                    var link = URLComponents(string: TaskLinks.link(task))
                    link?.queryItems = [URLQueryItem(name: "ask", value: ask.id)]
                    link?.fragment = about.item
                    if let url = link?.url { NSApp.sendAction(#selector(AppDelegate.openZeroURL(_:)), to: nil, from: url) }
                } label: {
                    TaskDetails.linked(about.title).foregroundStyle(.primary).truncationMode(.tail).contentShape(Rectangle())
                }
                .buttonStyle(.plain).pointerStyle(.link)
            }
            .font(.system(size: 12)).foregroundStyle(.secondary)
        }
    }

    /// In full, always: two or three sentences at most (zerod refuses more, Inbox::admit), so nothing to fold, and
    /// nothing changes the card's height under the pointer.
    private func supportingText(_ supporting: String) -> some View {
        Text(linked(supporting, size: 13)).font(.system(size: 13)).foregroundStyle(.secondary).tint(.primary).textSelection(.enabled)
            .fixedSize(horizontal: false, vertical: true)
    }

    /// What the decision is about, open: each picture to its own proportions, its caption under it; a click opens it in
    /// Zero's viewer, the others a key away.
    private func picturesRow(_ pictures: [Ask.Picture]) -> some View {
        ScrollView(.horizontal) {
            HStack(alignment: .top, spacing: 10) {
                ForEach(pictures, id: \.path) { picture in
                    VStack(alignment: .leading, spacing: 4) {
                        // One height for all, side by side: a wide one as wide as a 21:9 screenshot.
                        Thumbnail(path: picture.path, side: docked ? 96 : 132, fit: true, widest: 2.4, among: pictures.map(\.path))
                        if let caption = picture.caption {
                            Text(caption).font(.system(size: 12)).foregroundStyle(.secondary).lineLimit(1)
                        }
                    }
                }
            }
        }
        .scrollIndicators(.never)
    }

    /// The agent's latest answer to the user's words about this ask (typed in the conversation while it was open):
    /// what they asked, the answer's first lines, and a link to all of it there. Bounded, so a long answer doesn't make the
    /// card taller than its dock.
    @ViewBuilder private var discussion: some View {
        if let reply = ask.replies?.last {
            VStack(alignment: .leading, spacing: 4) {
                if let question = reply.question { Text(question).font(.system(size: 13, weight: .medium)).lineLimit(1) }
                Text(linked(reply.text, size: 13)).font(.system(size: 13)).foregroundStyle(.secondary).tint(.primary).lineLimit(3)
                if let task {
                    Button {
                        var link = URLComponents(string: TaskLinks.link(task))
                        link?.fragment = reply.item
                        if let url = link?.url { NSApp.sendAction(#selector(AppDelegate.openZeroURL(_:)), to: nil, from: url) }
                    } label: {
                        // A link, as About's title on this card: it opens the conversation at the answer.
                        TaskDetails.linked("Read the answer").font(.system(size: 12)).foregroundStyle(.primary)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain).pointerStyle(.link)
                }
            }
            .padding(.horizontal, 10).padding(.vertical, 12).frame(maxWidth: .infinity, alignment: .leading)
            .cardWell()
        }
    }

    @ViewBuilder private func commandBlock(_ command: String) -> some View {
        // A command for you to run yourself (it can't be run from here: another machine's shell, sudo): a step.
        if manual { step(1, "Run this") }
        commandBox(command)
        if manual { tellStep }
    }

    private func commandBox(_ command: String) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            CommandText(text: command, maxLines: commandIsLong && !commandExpanded && !flat ? Self.collapsedLines : nil)
                .fixedSize(horizontal: false, vertical: true)
                // Clear of the Copy chip over its top right, which hid the end of the first line.
                .padding(.trailing, 64)
            // The script the command runs, so what the user approves is what they can read.
            if let script = ask.script { scriptText(script) }
            if folder != nil || (commandIsLong && !flat) || scriptIsLong { commandFooter }
        }
        .padding(10).frame(maxWidth: .infinity, alignment: .leading)
        .cardWell()
        // Copied in one click, the script with it: what you run is what you read.
        .overlay(alignment: .topTrailing) { CopyButton(text: [command, ask.script].compactMap { $0 }.joined(separator: "\n")).padding(6) }
        .onGeometryChange(for: CGFloat.self) {
            $0.size.height
        } action: {
            controller.measured[ask.id] = ($0, optionsHeight)
        }
    }

    @ViewBuilder private func scriptText(_ script: String) -> some View {
        Rectangle().fill(Theme.stroke).frame(height: 1)
        // Flat (the one card looked at), in full, as its command is.
        CommandText(
            text: script.trimmingCharacters(in: .whitespacesAndNewlines), size: 11.5, color: .secondaryLabelColor,
            maxLines: scriptExpanded || flat ? nil : 12
        )
        .fixedSize(horizontal: false, vertical: true)
    }

    /// Long enough to fold, docked: its fold is in the command's footer.
    private var scriptIsLong: Bool { !flat && (ask.script?.split(separator: "\n").count ?? 0) > 12 }

    /// One row under the command: the folder leading, the folds trailing.
    private var commandFooter: some View {
        HStack(spacing: 12) {
            if let folder {
                Text(folder.replacingOccurrences(of: NSHomeDirectory(), with: "~")).font(.system(size: 12)).foregroundStyle(.secondary)
                    .lineLimit(1).truncationMode(.middle)
            }
            Spacer()
            if commandIsLong && !flat {
                foldButton(commandExpanded ? "Hide the command" : "Show the command", $commandExpanded)
            }
            if scriptIsLong { foldButton(scriptExpanded ? "Hide the script" : "Show the script", $scriptExpanded) }
        }
    }

    private func foldButton(_ title: String, _ expanded: Binding<Bool>) -> some View {
        Button(title) {
            controller.holdTop = true; expanded.wrappedValue.toggle()
        }
        .buttonStyle(.plain).font(.system(size: 12, weight: .medium)).foregroundStyle(.secondary)
    }

    private var tellStep: some View {
        HStack {
            step(2, "Then say how it went")
            Spacer()
            // What it printed, from the clipboard into the reply, ready to send.
            if let typed = ask.options.firstIndex(where: Ask.expectsText) { pasteOutputButton(typed) }
        }
    }

    private func pasteOutputButton(_ typed: Int) -> some View {
        Button {
            controller.drafts[ask.id] = NSPasteboard.general.string(forType: .string)?.trimmingCharacters(in: .whitespacesAndNewlines)
            controller.choose(typed, on: ask.id)
        } label: {
            NucleoLabel("Paste output", icon: "clipboard-arrow-in", size: 12).font(.system(size: 12, weight: .medium)).foregroundStyle(
                .secondary
            )
            .padding(.horizontal, 8).padding(.vertical, 4).contentShape(Rectangle())
        }
        .buttonStyle(Hovering(radius: 6)).tip("Put what you copied into the reply, to send")
        // Decided, its place kept: the steps stay as they were, so the row picked doesn't move under the pointer.
        .opacity(decided ? 0 : 1).allowsHitTesting(!decided)
    }

    private var options: some View {
        VStack(spacing: 6) {
            ForEach(Array(ask.options.enumerated()), id: \.offset) { index, option in
                if !decided, controller.textOption[ask.id] == index {
                    // Focused once it's there, chosen by a click or its number: focus asked for before it was there
                    // was dropped.
                    replyBox(placeholder: option, autofocus: true, key: index < 9 ? "\(index + 1)" : "")
                } else {
                    optionButton(index, option)
                }
            }
            if decided, ask.options.isEmpty, let answer = ask.answer, ask.kind != .run {
                Button {
                    controller.store.deliverAnswer(ask.id)
                } label: {
                    optionRow(answer, key: nil, chosen: true, decided: true)
                }
                .buttonStyle(.plain).allowsHitTesting(ask.delivery == .failed)
            }
        }
        .onGeometryChange(for: CGFloat.self) {
            $0.size.height
        } action: {
            if $0 > 0 { controller.measured[ask.id] = (commandHeight, $0) }
        }
    }

    private func optionButton(_ index: Int, _ option: String) -> some View {
        // Not `.disabled`: that greys the whole label, chosen row included. Decided rows just ignore clicks.
        // A decided row takes a click only to retry an answer that didn't reach the agent.
        let retry = decided && ask.choice == index && ask.delivery == .failed
        // A text option answered: its words as they were in the box, laid out as the box was (its key, the box's room at
        // the end), so sending changes nothing in its place. With "Something else: " before them, they wrapped
        // otherwise and the card grew.
        let chosen = decided && ask.choice == index
        let label = option.replacingOccurrences(of: "…", with: "").replacingOccurrences(of: "...", with: "")
        let answer = ask.answer ?? option
        let said = answer.hasPrefix(label + ": ") ? String(answer.dropFirst(label.count + 2)) : answer
        // Picked with no words of its own ("It failed…" and nothing typed): an ordinary row, its key and its label.
        let wordless = said.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || said == option || said == label
        let typed = chosen && Ask.expectsText(option) && !wordless
        let shown = typed ? said : chosen ? (Ask.expectsText(option) ? label : answer) : option
        return Button {
            if retry { controller.store.deliverAnswer(ask.id) } else if !decided { controller.choose(index, on: ask.id) }
        } label: {
            optionRow(
                shown, key: index < 9 ? "\(index + 1)" : "", chosen: chosen, decided: decided, boxLike: typed,
                notes: typed ? [] : notes(index))
        }.buttonStyle(.plain).allowsHitTesting(!decided || retry)
            .accessibilityLabel(retry ? "Send again" : shown)
    }

    /// With `key`, an option opened into the box: its key stays where the row had it, so its words start where the
    /// label was (the row's 10 pt inset, the 18 pt key, the box's own 10 pt).
    private func replyBox(placeholder: String, autofocus: Bool = false, key: String? = nil) -> some View {
        HStack(alignment: .top, spacing: 0) {
            if let key {
                Group {
                    if key.isEmpty {
                        Color.clear.frame(width: 18, height: 18)
                    } else {
                        OptionKey(number: key, fill: done ? Theme.doneCap : Theme.choiceCap)
                    }
                }
                .padding(.leading, 10).padding(.top, 8)
            }
            ReplyBox(
                placeholder: placeholder,
                text: Binding(get: { controller.drafts[ask.id, default: ""] }, set: { controller.drafts[ask.id] = $0 }),
                key: ask.id, focus: focus, onSend: { controller.send(ask.id) }, autofocus: autofocus
            )
        }
        .background(done ? Theme.doneRow : Theme.choice).clipShape(RoundedRectangle(cornerRadius: 10))
    }

    @ViewBuilder private var footer: some View {
        switch ask.state {
        case .waiting:
            // Only a free-text question has its own reply box; option cards answer through their options.
            if ask.options.isEmpty {
                replyBox(placeholder: "Reply to \(controller.store.displayName(of: ask.agent.name, label: ask.agent.label))…")
            }
        case .pending:
            EmptyView()
        case .running, .answered:
            EmptyView()
        case .declined:
            EmptyView() // the chosen row already shows the refusal, and any text that came with it
        case .expired:
            // Its pill is in the header: a reply card keeps its box's room, so an expiring card changes only colours.
            if ask.options.isEmpty { Color.clear.frame(height: 34) }
        }
    }

    /// Once a run starts, the command box becomes a small terminal of one fixed height, running and ran: the command on
    /// the first line, the output scrolling beneath it and following the newest line. The card grows once, at the click
    /// that starts it, and nothing moves when the run ends.
    private var terminal: some View {
        // The store's, as it streams; the ask's own when the store has none yet (drawn before its history came).
        let streamed = controller.store.output(of: ask.id)
        // A failed or lost run's line (16 and the column's gap) comes out of the terminal, not on top of the card.
        let endedBadly = ask.state == .answered && (ask.lost || (ask.exitCode ?? 0) != 0)
        let exited: CGFloat = endedBadly ? 16 + (docked ? 10 : 12) : 0
        return TerminalView(command: ask.command ?? "", output: streamed.isEmpty ? ask.output : streamed)
            .padding(10)
            .frame(maxWidth: .infinity, alignment: .topLeading)
            .frame(height: max(160, commandHeight) - exited)
            .cardWell()
    }

    /// Whether the task is done: its rows, key caps and box in the done question's shades, not the grey a question's
    /// options have (grey on its surface looked muddy).
    private var done: Bool { ask.doneCheck == true }

    /// Under an option: what picking it leads to, and for the first, why the agent recommends it.
    private func notes(_ index: Int) -> [String] {
        let leads = ask.consequences.flatMap { $0.indices.contains(index) ? $0[index] : nil }
        let why = index == 0 ? ask.why.map { "Recommended: " + $0 } : nil
        return [leads, why].compactMap { $0 }.filter { !$0.isEmpty }
    }

    private func optionRow(
        _ text: String, key: String?, chosen: Bool, decided: Bool, boxLike: Bool = false, notes: [String] = []
    ) -> some View {
        // An answer Zero types into an agent that isn't waiting is grey until it lands, as anything under way is (orange
        // is In trouble's), chosen by its edge and its solid key; green once there, red if it can't get there.
        let failed = ask.delivery == .failed
        let settled = ask.state.isFinal && ask.delivery != .sending && !failed
        // A run under way: its pill and its terminal say so, and it can't be taken back from here, so the Run row is
        // chosen but plain: its filled key, no outline, no spinner.
        let runs = ask.kind == .run && ask.state == .running
        let sending = chosen && !failed && !settled && !runs
        // A refusal delivered isn't a success: green with a tick read as approved beside a Declined pill.
        let refused = chosen && settled && ask.state == .declined
        let green = settled && !refused
        let surface: Color =
            chosen ? (failed ? Theme.redRow : green ? Theme.greenRow : Theme.choice) : done ? Theme.doneRow : Theme.choice
        let cap: Color =
            chosen
            ? (failed ? Theme.redCap : green ? Theme.greenCap : refused ? Theme.choiceCap : Theme.knob)
            : done ? Theme.doneCap : Theme.choiceCap
        let keyInk: Color = sending || (chosen && runs) ? Theme.onKnob : chosen && !refused ? .white : .primary
        // Answered from the box: its state where the box's send button was, at its foot, not centred on the row.
        // Its key and its state by its label's first line, centred on that line's capitals: not in the middle of lines
        // under it or of a label that wraps, nor on the key's own small digit.
        let firstLine = { (d: ViewDimensions) in d[VerticalAlignment.center] + NSFont.systemFont(ofSize: 13).capHeight / 2 }
        return HStack(alignment: boxLike ? .bottom : .firstTextBaseline, spacing: 10) {
            if let key {
                // Past 9, no key works, so none shows: its slot stays, so the labels line up.
                Group {
                    if key.isEmpty { Color.clear.frame(width: 18, height: 18) } else { OptionKey(number: key, fill: cap, ink: keyInk) }
                }
                .alignmentGuide(.firstTextBaseline, computeValue: firstLine)
            }
            // An answer with images pasted into the box: their tiles over its words, as the box had them.
            let (words, images) = Attachments.pasted(text)
            VStack(alignment: .leading, spacing: 8) {
                if !images.isEmpty { PastedTiles(images: images) }
                // A text option reads like a placeholder: pick it and the input appears with the same wording.
                Text(words).font(.system(size: 13))
                    .foregroundStyle(
                        !chosen && Ask.expectsText(text)
                            ? (done ? AnyShapeStyle(Theme.doneMuted) : AnyShapeStyle(.secondary)) : AnyShapeStyle(.primary)
                    )
                    // The reply box's room at the end (its 56 pt, less the state icon and the gap before it).
                    .padding(.trailing, boxLike ? 56 - 15 - 10 : 0)
                ForEach(notes, id: \.self) { note in
                    Text(linked(note, size: 12)).font(.system(size: 12)).foregroundStyle(
                        done ? AnyShapeStyle(Theme.doneMuted) : AnyShapeStyle(.secondary)
                    )
                    .tint(.primary).fixedSize(horizontal: false, vertical: true)
                    .padding(.top, -4) // under its label, closer than the images above it
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if chosen && !runs {
                ZStack {
                    if failed {
                        // Not the header's ×, which folds the card: the warning, the pill saying what it is.
                        NucleoIcon("triangle-warning", fill: "glyph", size: 13).foregroundStyle(Theme.errorText)
                            .transition(.opacity)
                    } else if settled {
                        NucleoIcon("check", size: 13).foregroundStyle(refused ? AnyShapeStyle(.secondary) : AnyShapeStyle(Theme.success))
                            .transition(.opacity)
                    } else {
                        Spinner().frame(width: 12, height: 12).transition(.opacity)
                    }
                }
                // One width in every state (spinner, tick, warning), so the label never rewraps as the state changes.
                .frame(width: boxLike ? 15 : 18, height: boxLike ? 15 : nil)
                .alignmentGuide(.firstTextBaseline, computeValue: firstLine)
            }
        }
        .padding(.horizontal, 10).padding(.vertical, 8)
        .background(surface)
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(Theme.selectedStroke.opacity(sending ? 1 : 0)))
        .opacity(decided && !chosen ? 0.4 : 1)
        // Why it's red, and how to send it again (a click on the row), in the whole row's tip: a line would move the
        // card, and a reason beside the warning would take the label's width. Empty, as it is otherwise, it shows nothing.
        .tip(chosen && failed ? "Couldn't reach the agent. Click to try again." : "")
        // Colour only: surface, key cap and icon ease between states; the row itself never moves.
        .animation(.easeOut(duration: 0.2), value: ask.state)
        .animation(.easeOut(duration: 0.2), value: ask.choice)
        .animation(.easeOut(duration: 0.2), value: ask.delivery)
    }

    @Environment(\.askDocked) private var docked
    @Environment(\.askLastSaid) private var lastSaid

    /// Same height as the reply box, so the footer swaps text without moving anything.
    private func statusRow(_ text: String, color: Color) -> some View {
        Text(text).font(.system(size: 12)).foregroundStyle(color).lineLimit(1)
            .frame(maxWidth: .infinity, minHeight: 34, maxHeight: 34, alignment: .leading)
    }

}

/// An option's key, as every option row has it (an ask's, a provider's question or approval, a page's): a small bold
/// number in its key, smaller than the label (the user's choice over one at the label's size).
struct OptionKey: View {
    let number: String
    var fill: Color = Theme.choiceCap
    var ink: Color = .primary

    var body: some View {
        Text(number).font(.system(size: 10, weight: .bold)).foregroundStyle(ink)
            .frame(width: 18, height: 18).background(fill).clipShape(RoundedRectangle(cornerRadius: 5))
    }
}

/// A command as it will run: wrapped at any character, so a flag never splits at its hyphen into two words, and a
/// wrapped line hangs two characters in, so a soft wrap never reads as a line of its own. The whole of it shows (no
/// sideways scroll), and it selects and copies as its own characters.
private struct CommandText: NSViewRepresentable {
    let text: String
    var size: CGFloat = 12
    var color: NSColor = .labelColor
    var maxLines: Int?

    func makeNSView(context: Context) -> NSTextView {
        // TextKit 1: its layout manager measures the height for SwiftUI.
        let view = NSTextView(usingTextLayoutManager: false)
        view.isEditable = false
        view.isSelectable = true
        view.drawsBackground = false
        view.selectedTextAttributes = [.backgroundColor: Theme.selection]
        view.textContainerInset = .zero
        view.textContainer?.lineFragmentPadding = 0
        view.textContainer?.widthTracksTextView = true
        view.isVerticallyResizable = false
        view.isHorizontallyResizable = false
        return view
    }

    func updateNSView(_ view: NSTextView, context: Context) {
        let styled = styledText
        if view.textStorage?.isEqual(to: styled) != true { view.textStorage?.setAttributedString(styled) }
        view.textContainer?.maximumNumberOfLines = maxLines ?? 0
        view.textContainer?.lineBreakMode = .byTruncatingTail
    }

    func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSTextView, context: Context) -> CGSize? {
        guard let container = nsView.textContainer, let layout = nsView.layoutManager else { return nil }
        // No width offered (an ideal size): its longest line's, so it never measures as nothing.
        let offered = proposal.width.flatMap { $0.isFinite ? $0 : nil }
        let kept = container.size
        container.size = NSSize(width: offered ?? .greatestFiniteMagnitude, height: .greatestFiniteMagnitude)
        layout.ensureLayout(for: container)
        let used = layout.usedRect(for: container)
        // Its drawing width back: the view's frame may not change after this, so nothing would set it again.
        if offered == nil { container.size = kept }
        return CGSize(width: offered ?? ceil(used.width), height: ceil(used.height))
    }

    /// Each line its own paragraph, a wrap hanging two characters further in than the line's own indent.
    private var styledText: NSAttributedString {
        let font = NSFont.monospacedSystemFont(ofSize: size, weight: .regular)
        let character = ("0" as NSString).size(withAttributes: [.font: font]).width
        let styled = NSMutableAttributedString()
        let lines = text.split(separator: "\n", omittingEmptySubsequences: false)
        for (index, line) in lines.enumerated() {
            let paragraph = NSMutableParagraphStyle()
            paragraph.lineBreakMode = .byCharWrapping
            let indent = line.prefix { $0 == " " || $0 == "\t" }.count
            paragraph.headIndent = CGFloat(indent + 2) * character
            let said = String(line) + (index < lines.count - 1 ? "\n" : "")
            let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color, .paragraphStyle: paragraph]
            styled.append(NSAttributedString(string: said, attributes: attributes))
        }
        return styled
    }
}

extension View {
    /// A card's read-only box (details, a preview, a reply, a command, a run's output): a well under the card, its
    /// hairline edge in light so it never reads as an answer's row, whose fill is a step darker.
    func cardWell() -> some View {
        background(Theme.code, in: RoundedRectangle(cornerRadius: 10)).clipShape(RoundedRectangle(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(Theme.codeEdge))
    }
}

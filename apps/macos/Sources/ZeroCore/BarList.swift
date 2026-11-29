/// One of the control bar's dots, and a row of Settings › Agents in the bar: one list for both, so the list shows what
/// the bar draws, in its order and states.
public struct BarEntry: Equatable, Sendable {
    /// "zerod-<session>" for a task, the agent's own name for one outside Zero.
    public let name: String
    /// The task's board row; nil for an agent outside Zero.
    public let row: BoardRow?
    /// What its icon draws: a lead's `shownState` (as the sidebar's icon), or the agent's.
    public let state: BoardRow.State
    /// It needs the user: for a lead, its team's state counts too (a worker's ask).
    public let waiting: Bool
}

public enum BarList {
    /// Every workspace's tasks as the sidebar lists them (its sort and dragged order), then the agents outside Zero
    /// with asks (`agents`, in the user's order); those the bar's mode and pins keep.
    public static func entries(
        rows: [BoardRow], sort: BoardRow.Sort, order: String, agents: [(String, BoardRow.State)], mode: BarAgents,
        pinned: Set<String>
    ) -> [BarEntry] {
        guard mode != .none else { return [] }
        let tasks = BoardRow.sorted(rows, by: sort, order: order).compactMap { row -> BarEntry? in
            let name = "zerod-" + row.session
            let waiting = row.state.needsYou || row.ownState.needsYou
            guard mode.shows(name, needsYou: waiting, pinned: pinned) else { return nil }
            return BarEntry(name: name, row: row, state: row.shownState, waiting: waiting)
        }
        let others = agents.compactMap { name, state -> BarEntry? in
            guard !name.hasPrefix("zerod-"), mode.shows(name, needsYou: state.needsYou, pinned: pinned) else { return nil }
            return BarEntry(name: name, row: nil, state: state, waiting: state.needsYou)
        }
        return tasks + others
    }
}

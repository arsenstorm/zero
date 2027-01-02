//! An ask: something an agent needs from the user (a question, a choice, an approval, a command run on their machine), or
//! a note saying where it is. The JSON is the one the Swift app wrote to ~/.zero/asks.jsonl and the `zero` CLI speaks, field
//! for field, so the log and every client carry over (apps/macos/Sources/ZeroCore/Model.swift is the other side).

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// `note` needs no answer: the agent saying where it is. `message` goes the other way, the user to the agent.
/// `permission` is an agent's tool asking to run.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AskKind {
    Question,
    Choice,
    Approve,
    Run,
    Note,
    Message,
    Permission,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AskState {
    Waiting,
    /// Answered, but still in the take-back window.
    Pending,
    Running,
    Answered,
    Declined,
    Expired,
}

impl AskState {
    pub fn is_final(self) -> bool {
        matches!(self, AskState::Answered | AskState::Declined | AskState::Expired)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Delivery {
    Sending,
    Delivered,
    Failed,
}

/// Who asked, and everything known about how to reach them again.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct AgentIdentity {
    pub name: String,
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticket: Option<String>,
    /// What to show for the agent (its session's title once it has one); `name` stays the key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The runtime's session id (a Claude Code session), so the conversation can be resumed and titled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// Which runtime runs it ("zero" for Zero's own terminals, "zerod"), its id for the agent
    /// there, and the command line it was started with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<String>,
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch: Option<Vec<String>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    pub id: String,
    pub kind: AskKind,
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// A run's kind, as the agent says it (`zero run --allow PREFIX`): its command is this and one plain path after it.
    /// The user can allow the kind for the rest of the task, and the next of it runs without asking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow: Option<String>,
    pub agent: AgentIdentity,
    pub created_at: Time,
    pub expires_at: Time,
    pub state: AskState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    #[serde(default)]
    pub output: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// Where a run runs (runs.rs): "file:<ask>", detached. Kept so a zerod started
    /// again finds it and follows it to its end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// A run's `sudo` waiting for the user's password (Inbox::askpass): what its card says over a password field, in
    /// zerod's own words (never sudo's prompt, which a command sets). Never the password, which goes from the card to
    /// sudo's helper alone. Set by zerod alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub askpass: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_at: Option<Time>,
    /// For notes: "blocked", "done" or "closed"; none means working. "withdrawn" on a withdrawn ask.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// The option picked, when one was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<usize>,
    /// False when the agent asked with --async: nothing waits for the answer, so it is typed into its session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waits: Option<bool>,
    /// The agent can't go on without the answer (--block): until it's answered, Zero holds what else comes for the
    /// task (its events, its workers' reports); the user's own words still go, and so do CI failing or a push on a
    /// pull request it follows (following::Heard::Urgent).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blocks: bool,
    /// A done note the agent confirmed (`zero done`, with its token) or the user said was: the only done a task's row
    /// shows. Set by zerod alone, never taken from a client.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub confirmed: bool,
    /// The question whether a task is done (`zero done --ask`): its first option, Done, confirms it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub done_check: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<Delivery>,
    /// For a question: what the user may want to know to answer it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// For a choice: what each option leads to, by its index ("" for none), from `--option "Label|what it leads to"`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub consequences: Vec<String>,
    /// For a choice: why the first option is the one recommended, in a line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// For a question or choice: what more the user may want to read, folded under Details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    /// Pictures the decision is about (before and after, option A and B), open on the card: Zero's own copies.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<Picture>,
    /// For a run of a script file: the script, so the user reads what will run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// A run's terms, in zerod's own words (Inbox::create_as), never an agent's: where it runs and where its output
    /// goes. The card draws it apart from the agent's why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms: Option<String>,
    /// A run asking exactly what another's open run asks: it shares that run's outcome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub same_as: Option<String>,
    /// For an approval or question of a zerod session: its id there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<String>,
    /// For a note: what the agent hands to the user, without waiting for it ("mark the PR ready and merge it").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<String>,
    /// For an approval: its title and body say the whole call in words, so the call itself is shown folded.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub folded: bool,
    /// For an approval said in words: what it writes (a comment), as Markdown, shown as it will read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    /// For a Linear write said in words: what a card draws of it. `{issue: {id, title, url} | null, comment?, state?:
    /// {from, to}, fields?: [{name, from, to}], action?: update | reply | edit | link | create}`, each state `{name,
    /// type, color}` as Linear has them, each field's from and to a name or null; issue null for a new one, action
    /// absent for a comment, a move or the two. Set by zerod alone, never taken from a client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linear: Option<serde_json::Value>,
    /// A page its first option opens, the ask staying open (an MCP server's sign-in, which closes it once done).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// The message of its task's conversation it's about (about.rs): a client sends only an anchor, zerod the rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<About>,
    /// What the agent answered when the user asked about it (about.rs reply): kept with it, not lost up the conversation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replies: Vec<Reply>,
    /// An MCP server the agent proposes (`zero mcp add`), new or a change of one there: kept, and given to the running
    /// tasks, once the user approves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<crate::mcp_servers::McpServer>,
    /// zerod made the MCP server ask itself (`zero mcp add`): only such an ask keeps its server once approved. Set by
    /// zerod alone, never taken from a client; kept in the log, so an ask outlives a restart of zerod.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mcp_made: bool,
    /// A task to move to another machine, as an agent's `zero move` asked (moving.rs): moved once the user approves.
    /// Set by zerod alone (Inbox::create_move), never taken from a client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moving: Option<serde_json::Value>,
    /// A loop an agent asked to save or remove (`zero loop save`, `zero loop remove`): `{name, description, body,
    /// workspace?, old, remove?}`, `old` the text it had as `zero loop` prints it (null: a new one). Done once the user
    /// approves, if the loop is still as `old` was. Set by zerod alone (Inbox::create_loop), never taken from a client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_change: Option<serde_json::Value>,
    /// A run a task on a linked machine asked for here (`zero run --on`): `{device, task}`, that machine's key and the
    /// task's id there. Its outcome goes back over their link (federation.rs). Set by zerod alone, never taken from a client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<serde_json::Value>,
    /// Zero's own word of a change to who reaches this machine or what it holds (a device added or removed, the Secret
    /// Key set or read, a sign-up for an account, a key or an MCP server saved by a device): never rewritten by the
    /// note after it, and kept past the inbox's day until someone dismisses it. Set by zerod alone, never taken from a
    /// client.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub security: bool,
    /// A run Zero ran without a card: "rule" (the user's run rule) or "reviewer" (Zero's reviewer allowed it); its
    /// answer is the line its task's conversation shows. Set by zerod alone (Inbox::review), never taken from a client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_by: Option<String>,
    /// A run's card: why Zero didn't run it without one (the user's ask rule, or what its reviewer said). Set by zerod
    /// alone, never taken from a client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<String>,
    /// For a run: how long it may go without output, in seconds, as the agent expects it (`zero run --expect 45m`).
    /// zerod keeps it between its own limit and a day (Inbox::run_limit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<u64>,
    /// For a run: the agent asks for a card (`zero run --card`), so neither the user's rules nor Zero's reviewer run it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub card: bool,
    /// How Zero stopped a run at its limit, in its words: the limit, how long it ran, the signals it took. Set by zerod
    /// alone, never taken from a client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_by: Option<String>,
}

/// A message an ask is about: the agent's words just before it, or a heading it named (`zero ask --about "#plan"`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct About {
    /// The conversation's item; empty in what a client sends.
    #[serde(default)]
    pub item: String,
    /// The heading's anchor (GitHub's, as pads have them), when it links to one; what a client sends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
    /// Its heading, or the message's first heading, or its first words.
    #[serde(default)]
    pub title: String,
    /// The passage itself, to read without going to it.
    #[serde(default)]
    pub text: String,
    /// When it was said, in milliseconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
}

/// The agent's answer to the user's words on an ask.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Reply {
    pub item: String,
    pub text: String,
    /// The user's words it answers, when they asked about the ask (on its card, or in the task with it the only one open).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
}

/// A picture on an ask's card, and what it shows ("Before").
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Picture {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
}

impl Picture {
    /// From `path|caption`, as `--image` takes it.
    pub fn of(given: &str) -> Picture {
        match given.split_once('|') {
            Some((path, caption)) => {
                Picture { path: path.trim().into(), caption: Some(caption.trim().into()).filter(|c: &String| !c.is_empty()) }
            }
            None => Picture { path: given.trim().into(), caption: None },
        }
    }
}

impl Ask {
    pub fn new(kind: AskKind, title: &str, agent: AgentIdentity, ttl_seconds: i64) -> Ask {
        let now = Time::now();
        Ask {
            id: new_id(),
            kind,
            title: title.into(),
            body: String::new(),
            options: vec![],
            command: None,
            cwd: None,
            agent,
            created_at: now,
            expires_at: Time(now.0 + ttl_seconds),
            state: AskState::Waiting,
            answer: None,
            output: String::new(),
            exit_code: None,
            run: None,
            askpass: None,
            answered_at: None,
            status: None,
            choice: None,
            waits: None,
            delivery: None,
            detail: None,
            consequences: vec![],
            why: None,
            context: None,
            images: vec![],
            script: None,
            terms: None,
            same_as: None,
            request: None,
            needs: None,
            blocks: false,
            confirmed: false,
            mcp_made: false,
            security: false,
            approved_by: None,
            expect: None,
            card: false,
            ended_by: None,
            review: None,
            done_check: false,
            allow: None,
            link: None,
            folded: false,
            preview: None,
            linear: None,
            about: None,
            replies: vec![],
            mcp: None,
            moving: None,
            loop_change: None,
            origin: None,
        }
    }

    /// An option ending with "…" asks for words: picking it takes text, and the answer is "label: text".
    pub fn expects_text(option: &str) -> bool {
        option.ends_with('…') || option.ends_with("...")
    }
}

/// Six letters and digits without the ones that read alike.
pub fn new_id() -> String {
    const ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
    crate::noise::random::<6>().iter().map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char).collect()
}

/// A moment, to the second, written as Swift's ISO 8601 ("2026-10-26T12:00:00Z").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Time(pub i64);

impl Time {
    pub fn now() -> Time {
        Time(crate::now())
    }

    pub fn iso(self) -> String {
        let (days, seconds) = (self.0.div_euclid(86400), self.0.rem_euclid(86400));
        let (year, month, day) = civil(days);
        format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", seconds / 3600, seconds % 3600 / 60, seconds % 60)
    }

    /// Reads "2026-10-26T12:00:00Z", with or without fractions of a second or an offset of "+00:00".
    pub fn parse(text: &str) -> Option<Time> {
        let (date, rest) = text.split_once('T')?;
        let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
        let (year, month, day) = (d.next()??, d.next()??, d.next()??);
        let clock = rest.trim_end_matches('Z');
        let (clock, offset) = match clock.find(['+', '-']) {
            Some(i) => (&clock[..i], &clock[i..]),
            None => (clock, ""),
        };
        let mut t = clock.split(':');
        let (hour, minute) = (t.next()?.parse::<i64>().ok()?, t.next()?.parse::<i64>().ok()?);
        let second = t.next().unwrap_or("0").split('.').next()?.parse::<i64>().ok()?;
        let sign = if offset.starts_with('-') { -1 } else { 1 };
        let (offset_hours, offset_minutes) = if offset.is_empty() {
            (0, 0)
        } else {
            let mut o = offset[1..].split(':');
            (o.next()?.parse::<i64>().ok()?, o.next().unwrap_or("0").parse::<i64>().ok()?)
        };
        // What a client sends: out of range, it's no time, and nothing past here can overflow.
        let mut fields = [(year, 1, 9999), (month, 1, 12), (day, 1, 31), (hour, 0, 23), (minute, 0, 59), (second, 0, 60)]
            .into_iter()
            .chain([(offset_hours, 0, 23), (offset_minutes, 0, 59)]);
        if fields.any(|(v, low, high)| !(low..=high).contains(&v)) {
            return None;
        }
        let local = days_from_civil(year, month, day) * 86400 + hour * 3600 + minute * 60 + second;
        // Kept to years 1 to 9999, so `iso` writes every time that reads as one that reads back.
        Some(Time(local - sign * (offset_hours * 3600 + offset_minutes * 60))).filter(|t| (-62135596800..=253402300799).contains(&t.0))
    }
}

impl Serialize for Time {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.iso())
    }
}

impl<'de> Deserialize<'de> for Time {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Time, D::Error> {
        let text = String::deserialize(deserializer)?;
        Time::parse(&text).ok_or_else(|| serde::de::Error::custom(format!("not a time: {text}")))
    }
}

/// Days since 1970-01-01 → (year, month, day), and back (Howard Hinnant's algorithms).
pub(crate) fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_and_write_as_swift_does() {
        for text in ["1970-01-01T00:00:00Z", "2026-10-26T12:30:50Z", "2000-02-29T23:59:59Z", "2100-03-01T00:00:00Z"] {
            assert_eq!(Time::parse(text).unwrap().iso(), text);
        }
        assert_eq!(Time::parse("2026-10-26T12:30:50Z").unwrap().0, 1793017850);
        assert_eq!(Time::parse("2026-10-26T12:30:50.123Z").unwrap().iso(), "2026-10-26T12:30:50Z");
        assert_eq!(Time::parse("2026-10-26T14:30:50+02:00").unwrap().iso(), "2026-10-26T12:30:50Z");
        assert!(Time::parse("yesterday").is_none());
    }

    #[test]
    fn ids_are_six_characters_that_read_unambiguously() {
        let id = new_id();
        assert_eq!(id.len(), 6);
        assert!(id.chars().all(|c| "abcdefghjkmnpqrstuvwxyz23456789".contains(c)));
    }
}

//! `zero`'s help, in two tiers: the short help for the person at the terminal (help.txt), and a page per command
//! (`zero help <command>`, `zero <command> --help`): its summary and example (pages.txt) above its entries in the full
//! reference agents read (usage.txt, `zero help --all`), cut from it so the two never differ.

/// The full reference, every command as agents use them.
pub const REFERENCE: &str = include_str!("usage.txt");
/// The short help: what Zero is, the commands a person runs, and where to read more.
pub const SHORT: &str = include_str!("help.txt");
const PAGES: &str = include_str!("pages.txt");
const MORE: &str = "More: zero help lists the commands you run; zero help --all, every command.\n";

/// The reference's tail: the flags every ask takes and the exit codes, for the ask commands' pages.
fn common() -> &'static str {
    REFERENCE.find("\ncommon:").map_or("", |at| &REFERENCE[at + 1..])
}

/// `command`'s entries in the reference: each line starting `  zero <command>`, with the deeper lines under it.
fn entries(command: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for line in REFERENCE.lines() {
        if let Some(rest) = line.strip_prefix("  zero ") {
            inside = rest.split_whitespace().next() == Some(command);
        } else if !line.starts_with(' ') {
            inside = false;
        }
        if inside {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// `command`'s page, or None for a command the reference doesn't have.
pub fn page(command: &str) -> Option<String> {
    let usage = entries(command);
    if usage.is_empty() {
        return None;
    }
    let mut lines = PAGES.lines().skip_while(|l| l.split_once(": ").map(|(name, _)| name) != Some(command));
    let summary = lines.next().and_then(|l| l.split_once(": ")).map_or("", |(_, s)| s);
    let examples: String = lines.take_while(|l| l.starts_with(' ')).map(|l| format!("{l}\n")).collect();
    let tail = if ["ask", "approve", "run"].contains(&command) { common() } else { "" };
    Some(format!("{summary}\n\nUsage:\n{usage}{tail}\nExample:\n{examples}\n{MORE}"))
}

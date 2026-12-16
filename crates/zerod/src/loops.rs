//! Loops: named instructions an agent follows, kept as Markdown files under one folder (`<name>.md`, a `description:`
//! header above the body). A message or a brief names one as `@name`; zerod expands that into the loop's text under
//! a heading, between markers, so every provider gets plain words, and the record shows `@name` again (core.rs
//! collapses it). Inside a loop, `@child` is a reference, not an inclusion: the lead starts workers on it. Each
//! expansion is recorded: which session, as lead or worker, when.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::workspaces::DEFAULT;

pub struct Loops {
    root: PathBuf,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Loop {
    pub name: String,
    pub description: String,
    pub body: String,
    /// The workspace it's in: its header's `workspace:`, else Zero's.
    pub workspace: String,
    /// The loops it names (`@child`), that exist.
    pub children: Vec<String>,
    pub uses: Vec<Use>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Use {
    pub session: String,
    /// "lead" or "worker".
    pub role: String,
    /// Milliseconds since 1970.
    pub at: i64,
}

impl Loops {
    pub fn open(root: &Path) -> Loops {
        let _ = std::fs::create_dir_all(root);
        Loops { root: root.into() }
    }

    /// Every loop, by name, without its uses' detail.
    pub fn list(&self) -> Vec<Loop> {
        let mut names: Vec<String> = std::fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.path().file_name()?.to_str()?.strip_suffix(".md").map(String::from))
            .collect();
        names.sort();
        names.iter().filter_map(|name| self.read(name).ok()).collect()
    }

    pub fn read(&self, name: &str) -> Result<Loop, String> {
        let file = self.file(name)?;
        let text = std::fs::read_to_string(&file).map_err(|_| format!("No loop named {name}"))?;
        let (description, workspace, body) = split(&text);
        let children = self.children_of(&body);
        Ok(Loop { name: name.into(), description, body, workspace, children, uses: self.uses(name) })
    }

    /// Saves it where it was (a new one in Zero's), refusing a name that isn't one and a body that leads back to itself
    /// through its children.
    pub fn save(&self, name: &str, description: &str, body: &str) -> Result<Loop, String> {
        self.save_in(name, description, body, None)
    }

    /// Saves it, in a workspace if one is given.
    pub fn save_in(&self, name: &str, description: &str, body: &str, workspace: Option<&str>) -> Result<Loop, String> {
        self.save_as(name, description, body, workspace, false)
    }

    /// The same; `new`, refused if a loop has the name rather than saved over.
    pub fn save_as(&self, name: &str, description: &str, body: &str, workspace: Option<&str>, new: bool) -> Result<Loop, String> {
        let file = self.check(name, body)?;
        let workspace = match workspace {
            Some(workspace) => workspace.trim().to_string(),
            None => self.read(name).map(|l| l.workspace).unwrap_or_else(|_| DEFAULT.into()),
        };
        let mut header = String::new();
        if !description.trim().is_empty() {
            header += &format!("description: {}\n", description.trim())
        }
        if !workspace.is_empty() && workspace != DEFAULT {
            header += &format!("workspace: {workspace}\n")
        }
        let text = if header.is_empty() { body.to_string() } else { format!("---\n{header}---\n{body}") };
        if new {
            let mut made = std::fs::OpenOptions::new().write(true).create_new(true).open(&file).map_err(|e| match e.kind() {
                std::io::ErrorKind::AlreadyExists => crate::ID_TAKEN.to_string(),
                _ => e.to_string(),
            })?;
            if let Err(error) = std::io::Write::write_all(&mut made, text.as_bytes()) {
                let _ = std::fs::remove_file(&file);
                return Err(error.to_string());
            }
            return self.read(name);
        }
        std::fs::write(&file, text).map_err(|e| e.to_string())?;
        self.read(name)
    }

    /// Its file, if `body` may be saved as `name`: refused for a name that isn't one and a body that leads back to it
    /// through its children.
    pub fn check(&self, name: &str, body: &str) -> Result<PathBuf, String> {
        let file = self.file(name)?;
        for child in self.children_of(body) {
            if child == name || self.reaches(&child, name, 0) {
                return Err(format!("@{child} leads back to @{name}: a loop names its children, never a parent."));
            }
        }
        Ok(file)
    }

    pub fn delete(&self, name: &str) -> Result<(), String> {
        let file = self.file(name)?;
        std::fs::remove_file(&file).map_err(|_| format!("No loop named {name}"))
    }

    /// The text with each `@name` that is a loop expanded into that loop's words, and the names expanded.
    pub fn expand(&self, text: &str) -> (String, Vec<String>) {
        let mut out = String::new();
        let mut used = vec![];
        let mut rest = text;
        while let Some(at) = rest.find('@') {
            let (before, from) = rest.split_at(at);
            out.push_str(before);
            let starts_word = before.chars().last().is_none_or(|c| !c.is_alphanumeric());
            let name: String = from[1..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
            let ends_word = from[1 + name.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric());
            match (starts_word && !name.is_empty() && ends_word).then(|| self.read(&name).ok()).flatten() {
                Some(found) => {
                    out.push_str(&expanded(&found));
                    used.push(name.clone());
                    rest = &from[1 + name.len()..];
                }
                None => {
                    out.push('@');
                    rest = &from[1..];
                }
            }
        }
        out.push_str(rest);
        (out, used)
    }

    /// A session ran the loop, as its lead or as a worker.
    pub fn record(&self, name: &str, session: &str, role: &str) {
        let line = serde_json::json!({"loop": name, "session": session, "role": role, "at": crate::now_ms()});
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(self.root.join("uses.jsonl")) {
            use std::io::Write;
            let _ = writeln!(file, "{line}");
        }
    }

    pub fn uses(&self, name: &str) -> Vec<Use> {
        std::fs::read_to_string(self.root.join("uses.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .filter(|v| v["loop"] == name)
            .filter_map(|v| Some(Use { session: v["session"].as_str()?.into(), role: v["role"].as_str()?.into(), at: v["at"].as_i64()? }))
            .collect()
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn file(&self, name: &str) -> Result<PathBuf, String> {
        if !named(name) {
            return Err(format!("A loop's name is lowercase words joined by hyphens (ticket-worker), not {name:?}"));
        }
        Ok(self.root.join(format!("{name}.md")))
    }

    fn children_of(&self, body: &str) -> Vec<String> {
        let mut children: Vec<String> =
            references(body).into_iter().filter(|name| self.file(name).map(|f| f.exists()).unwrap_or(false)).collect();
        children.dedup();
        children
    }

    fn reaches(&self, from: &str, target: &str, depth: usize) -> bool {
        if depth > 20 {
            return true;
        }
        self.read(from)
            .map(|l| l.children)
            .unwrap_or_default()
            .iter()
            .any(|child| child == target || self.reaches(child, target, depth + 1))
    }
}

/// A loop's name: lowercase words joined by hyphens, at most MOST_NAME long. Never a path.
pub fn named(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MOST_NAME
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !name.starts_with('-')
        && !name.ends_with('-')
}

pub const MOST_NAME: usize = 60;

/// The `@names` in a text, in order, each once.
pub fn references(text: &str) -> Vec<String> {
    let mut names: Vec<String> = vec![];
    let mut rest = text;
    while let Some(at) = rest.find('@') {
        let (before, from) = rest.split_at(at);
        let starts_word = before.chars().last().is_none_or(|c| !c.is_alphanumeric());
        let name: String = from[1..].chars().take_while(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-').collect();
        if starts_word && !name.is_empty() && !names.contains(&name) {
            names.push(name.clone())
        }
        rest = &from[1..];
    }
    names
}

/// The description and workspace above the body, when the file has a header.
fn split(text: &str) -> (String, String, String) {
    if let Some(rest) = text.strip_prefix("---\n")
        && let Some((header, body)) = rest.split_once("\n---\n")
    {
        let field = |key: &str| header.lines().find_map(|l| l.strip_prefix(key)).unwrap_or("").trim().to_string();
        let workspace = Some(field("workspace:")).filter(|w| !w.is_empty()).unwrap_or_else(|| DEFAULT.into());
        return (field("description:"), workspace, body.to_string());
    }
    (String::new(), DEFAULT.into(), text.to_string())
}

/// A loop as `zero loop` prints it and `zero loop save --file` reads it: its description, a blank line, its body.
pub fn printed(description: &str, body: &str) -> String {
    format!("{description}\n\n{body}")
}

/// The description and body of a text in the shape `printed` gives: the first line, then a blank line, then the body.
pub fn unprinted(text: &str) -> Result<(String, String), String> {
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    if rest.is_empty() {
        return Ok((first.trim().into(), String::new()));
    }
    match rest.split_once('\n') {
        Some((blank, body)) if blank.trim().is_empty() => Ok((first.trim().into(), body.into())),
        None if rest.trim().is_empty() => Ok((first.trim().into(), String::new())),
        _ => Err("A loop's file is its description on the first line, then a blank line, then its body (as zero loop prints it); \
                  or give --description and the whole file is its body"
            .into()),
    }
}

/// Every line of `new`, marked as a unified diff marks it against `old`: ` ` kept, `-` gone, `+` come. All of it, as
/// a card the user approves shows what changes in full.
/// ponytail: an O(lines²) common-subsequence table; a loop is tens of lines, Myers' if one is ever thousands.
pub fn line_diff(old: &str, new: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let mut common = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            common[i][j] = if a[i] == b[j] { common[i + 1][j + 1] + 1 } else { common[i + 1][j].max(common[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, String::new());
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            out += &format!(" {}\n", a[i]);
            (i, j) = (i + 1, j + 1);
        } else if j == b.len() || (i < a.len() && common[i + 1][j] >= common[i][j + 1]) {
            out += &format!("-{}\n", a[i]);
            i += 1;
        } else {
            out += &format!("+{}\n", b[j]);
            j += 1;
        }
    }
    out
}

fn expanded(found: &Loop) -> String {
    let description = if found.description.is_empty() { String::new() } else { format!("{}\n\n", found.description) };
    format!("<!-- loop: {name} -->\n## Loop: {name}\n\n{description}{}\n<!-- /loop: {name} -->", found.body.trim_end(), name = found.name)
}

/// The text with each expanded loop back as `@name`: what the record keeps, and what the user reads.
pub fn collapse(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("<!-- loop: ") {
        let (before, from) = rest.split_at(start);
        let Some(name_end) = from.find(" -->") else { break };
        let name = &from["<!-- loop: ".len()..name_end];
        let close = format!("<!-- /loop: {name} -->");
        let Some(end) = from.find(&close) else { break };
        out.push_str(before);
        out.push('@');
        out.push_str(name);
        rest = &from[end + close.len()..];
    }
    out.push_str(rest);
    out
}

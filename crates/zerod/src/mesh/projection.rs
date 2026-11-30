//! Config sync (docs/mesh.md): a store's files as a projection of the config fold, one consumer at a time, each
//! behind its own switch (`mesh.sync.<consumer>` in the settings, off unless set). Loops first: `loop/<name>` holds
//! the file's text after a PRESENT byte; the empty value is a delete.
//!
//! An index beside the files says what each was when last projected (its text's hash). Each round, this machine's
//! changes go first, as ops: a file that differs from the index (an edit, by hand or while the switch was off), and
//! one in the index that's gone (a delete). A file missing and not in the index is nothing: a fresh member deletes
//! nothing. Then the fold's values are written to the files, each file before the index, so a crash between leaves a
//! file the index doesn't know, which the next round takes as the fold's (it is), never an edit over it.
//!
//! The first round (no index yet) imports: a local loop the fold holds with another text is kept under a name of its
//! own (`<name>-<this machine's name>`), never lost to last writer wins.

use std::collections::BTreeMap;
use std::path::Path;

use sha2::{Digest, Sha256};

use super::config::Write;
use super::node::Node;
use crate::loops::{MOST_NAME, named};

pub const LOOPS: &str = "loops";
const KEY: &str = "loop/";
const INDEX: &str = ".mesh-index.json";
/// What a present value starts with: the empty value is a delete, and an empty loop is still a loop.
const PRESENT: u8 = 1;

/// Whether `consumer` syncs: `sync.<consumer>` under `mesh` in the settings, off unless set.
pub fn on(home: &Path, consumer: &str) -> bool {
    crate::server::Settings::load(home).mesh.as_ref().and_then(|m| m.get(&format!("sync.{consumer}")).copied()) == Some(true)
}

fn hash(text: &[u8]) -> String {
    Sha256::digest(text).iter().map(|b| format!("{b:02x}")).collect()
}

/// One round for the loops in `folder`, `me` this machine's name (for an import's copies): whether a file changed.
// ponytail: reads every loop each round under the node's lock; a watch on the folder if loops grow past hundreds.
pub fn loops(node: &mut Node, folder: &Path, me: &str, now: u64) -> Result<bool, String> {
    let index_file = folder.join(INDEX);
    let first = !index_file.exists();
    let kept: BTreeMap<String, String> =
        std::fs::read(&index_file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    let mut index = kept.clone();
    let local: BTreeMap<String, Vec<u8>> = (std::fs::read_dir(folder).map_err(|e| e.to_string())?.flatten())
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.strip_suffix(".md")?.to_string();
            named(&name).then(|| std::fs::read(entry.path()).ok().map(|text| (name, text)))?
        })
        .collect();
    let set = |node: &mut Node, name: &str, text: Option<&[u8]>| {
        let value = text.map(|text| [&[PRESENT][..], text].concat()).unwrap_or_default();
        node.write(Write::Set, &format!("{KEY}{name}"), &value, now).map_err(|e| format!("{e:?}"))
    };
    let fold = |node: &Node| -> BTreeMap<String, Option<Vec<u8>>> {
        (node.config.values(&node.log, KEY).into_iter())
            .filter(|(name, _)| named(name))
            .map(|(name, value)| (name, value.split_first().filter(|(first, _)| **first == PRESENT).map(|(_, text)| text.to_vec())))
            .collect()
    };
    let mut changed = false;
    // This machine's changes.
    let theirs = fold(node);
    for (name, text) in &local {
        if index.get(name) == Some(&hash(text)) {
            continue;
        }
        let held = theirs.get(name).cloned().flatten();
        if held.as_deref() == Some(text.as_slice()) {
            index.insert(name.clone(), hash(text));
            continue;
        }
        if first && let Some(held) = held {
            let copy = copy_name(name, me, |taken| local.contains_key(taken) || theirs.contains_key(taken));
            std::fs::write(folder.join(format!("{copy}.md")), text).map_err(|e| e.to_string())?;
            set(node, &copy, Some(text))?;
            index.insert(copy, hash(text));
            std::fs::write(folder.join(format!("{name}.md")), &held).map_err(|e| e.to_string())?;
            index.insert(name.clone(), hash(&held));
            changed = true;
            continue;
        }
        set(node, name, Some(text))?;
        index.insert(name.clone(), hash(text));
    }
    for name in kept.keys().filter(|name| !local.contains_key(*name)) {
        if theirs.get(name).is_some_and(Option::is_some) {
            set(node, name, None)?;
        }
        index.remove(name);
    }
    // The others': every file the fold says otherwise, this machine's own changes being in it now.
    for (name, text) in fold(node) {
        let file = folder.join(format!("{name}.md"));
        match text {
            Some(text) if std::fs::read(&file).ok().as_deref() != Some(text.as_slice()) => {
                std::fs::write(&file, &text).map_err(|e| e.to_string())?;
                index.insert(name, hash(&text));
                changed = true;
            }
            Some(text) => {
                index.insert(name, hash(&text));
            }
            None if file.exists() => {
                std::fs::remove_file(&file).map_err(|e| e.to_string())?;
                index.remove(&name);
                changed = true;
            }
            None => {}
        }
    }
    if first || index != kept {
        std::fs::write(&index_file, serde_json::to_vec(&index).unwrap_or_default()).map_err(|e| e.to_string())?;
    }
    Ok(changed)
}

/// `<name>-<me>`, as a loop's name: `me` in lowercase words, cut to fit MOST_NAME, a number after it if taken.
fn copy_name(name: &str, me: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut words = String::new();
    for c in me.chars() {
        match c.to_ascii_lowercase() {
            c if c.is_ascii_lowercase() || c.is_ascii_digit() => words.push(c),
            _ if !words.is_empty() && !words.ends_with('-') => words.push('-'),
            _ => {}
        }
    }
    let words = if words.trim_end_matches('-').is_empty() { "copy" } else { words.trim_end_matches('-') };
    (1..)
        .map(|n| {
            let tail = if n == 1 { words.to_string() } else { format!("{words}-{n}") };
            let room = MOST_NAME.saturating_sub(tail.len() + 1);
            let head = name.get(..room.min(name.len())).unwrap_or(name).trim_end_matches('-');
            format!("{head}-{tail}").trim_start_matches('-').to_string()
        })
        .find(|copy| named(copy) && !taken(copy))
        .expect("a free name")
}

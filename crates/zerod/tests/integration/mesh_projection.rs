//! Config sync's projection (mesh/projection.rs), for loops: a store's files follow the config fold, and the fold
//! takes the files' changes; a fresh member deletes nothing; a first import loses no text; a key that isn't a loop's
//! name writes no file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::common::temp_dir;
use crate::mesh_log::network;
use crate::mesh_node::{kept, keys_of};
use zerod::mesh::config::Write;
use zerod::mesh::node::Node;
use zerod::mesh::projection;

const NOW: u64 = 1_800_000_000_000;

struct Two {
    root: PathBuf,
    at_a: Node,
    at_b: Node,
    clock: u64,
}

fn two(test: &str) -> Two {
    let seeds: Vec<([u8; 32], [u8; 32])> = (0..2).map(|_| (zerod::noise::random(), zerod::noise::random())).collect();
    let log = network(&[&keys_of(&seeds[0]), &keys_of(&seeds[1])]);
    let root = temp_dir(&format!("mesh-projection-{test}"));
    let node = |at: usize, name: &str| {
        std::fs::create_dir_all(root.join(format!("{name}-loops"))).unwrap();
        Node::create(&root.join(name), keys_of(&seeds[at]), crate::mesh_log::copy(&log), kept(&seeds[at])).unwrap()
    };
    Two { at_a: node(0, "a"), at_b: node(1, "b"), root, clock: NOW }
}

impl Two {
    fn loops(&self, name: &str) -> PathBuf {
        self.root.join(format!("{name}-loops"))
    }

    /// One round of the projection on `name`'s machine.
    fn round(&mut self, name: &str) -> bool {
        self.clock += 10;
        let folder = self.loops(name);
        let node = if name == "a" { &mut self.at_a } else { &mut self.at_b };
        projection::loops(node, &folder, &format!("Mac {name}"), self.clock).unwrap()
    }

    /// Every config op each holds, to the other.
    fn swap(&mut self) {
        let (from_a, from_b): (Vec<Vec<u8>>, Vec<Vec<u8>>) =
            (self.at_a.config.ops().map(<[u8]>::to_vec).collect(), self.at_b.config.ops().map(<[u8]>::to_vec).collect());
        from_a.into_iter().for_each(|op| self.at_b.take_op(op).unwrap());
        from_b.into_iter().for_each(|op| self.at_a.take_op(op).unwrap());
    }

    /// A round on each, both ways.
    fn settle(&mut self) {
        for _ in 0..2 {
            self.round("a");
            self.swap();
            self.round("b");
            self.swap();
        }
    }
}

fn files(folder: &Path) -> BTreeMap<String, String> {
    std::fs::read_dir(folder)
        .unwrap()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.strip_suffix(".md")?.to_string();
            Some((name, std::fs::read_to_string(e.path()).ok()?))
        })
        .collect()
}

fn write(folder: &Path, name: &str, text: &str) {
    std::fs::write(folder.join(format!("{name}.md")), text).unwrap()
}

#[test]
fn a_loop_made_edited_and_deleted_on_one_machine_follows_on_the_other() {
    let mut two = two("follows");
    write(&two.loops("a"), "ticket-worker", "one");
    two.settle();
    assert_eq!(files(&two.loops("b")), BTreeMap::from([("ticket-worker".into(), "one".into())]));
    // Edited by hand on b.
    write(&two.loops("b"), "ticket-worker", "two");
    two.settle();
    assert_eq!(files(&two.loops("a"))["ticket-worker"], "two");
    std::fs::remove_file(two.loops("a").join("ticket-worker.md")).unwrap();
    two.settle();
    assert_eq!(files(&two.loops("b")), BTreeMap::new());
    assert_eq!(files(&two.loops("a")), BTreeMap::new(), "the delete stays deleted");
}

/// Both edit one loop before either hears: both end with the same text, and after that no round makes an op (a value
/// written from the fold never comes back as an edit).
#[test]
fn edits_made_at_once_end_the_same_on_both_and_go_quiet() {
    let mut two = two("concurrent");
    write(&two.loops("a"), "standup", "base");
    two.settle();
    write(&two.loops("a"), "standup", "from a");
    write(&two.loops("b"), "standup", "from b");
    two.round("a");
    two.round("b");
    two.swap();
    two.settle();
    let (at_a, at_b) = (files(&two.loops("a")), files(&two.loops("b")));
    assert_eq!(at_a, at_b);
    assert!(["from a", "from b"].contains(&at_a["standup"].as_str()), "{at_a:?}");
    let edits = (two.at_a.config.edits(), two.at_b.config.edits());
    two.settle();
    assert_eq!((two.at_a.config.edits(), two.at_b.config.edits()), edits, "an echo became an op");
}

/// b joins with no loops: its first round deletes nothing of a's, and it gets a's loops.
#[test]
fn a_new_empty_member_deletes_nothing() {
    let mut two = two("empty");
    write(&two.loops("a"), "standup", "a's");
    two.round("a");
    two.round("b");
    two.swap();
    two.settle();
    assert_eq!(files(&two.loops("a")), BTreeMap::from([("standup".into(), "a's".into())]));
    assert_eq!(files(&two.loops("b")), files(&two.loops("a")));
}

/// Both had loops before the switch went on: different names are all kept, and one name with two texts keeps both,
/// b's under a name of its own beside a's.
#[test]
fn a_first_import_keeps_every_loop_and_both_texts_of_one_name() {
    let mut two = two("import");
    write(&two.loops("a"), "standup", "a's");
    write(&two.loops("b"), "standup", "b's");
    write(&two.loops("b"), "review", "b's review");
    two.round("a");
    two.swap();
    two.settle();
    let at_a = files(&two.loops("a"));
    assert_eq!(at_a, files(&two.loops("b")));
    assert_eq!(at_a["standup"], "a's");
    assert_eq!(at_a["review"], "b's review");
    assert_eq!(at_a["standup-mac-b"], "b's", "{at_a:?}");
    assert_eq!(at_a.len(), 3);
}

/// The copy of a loop at the longest name is still a loop's name: at most 60 characters, and not one taken.
#[test]
fn the_copy_of_a_longest_named_loop_is_still_a_loops_name() {
    let mut two = two("long");
    let long = "a".repeat(60);
    write(&two.loops("a"), &long, "a's");
    write(&two.loops("b"), &long, "b's");
    two.round("a");
    two.swap();
    two.settle();
    let at_b = files(&two.loops("b"));
    assert_eq!(at_b.len(), 2, "{at_b:?}");
    let copy = at_b.keys().find(|name| **name != long).unwrap();
    assert!(copy.len() <= 60 && !copy.ends_with('-') && copy.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'));
    assert_eq!(at_b[copy.as_str()], "b's");
}

/// A member's key that isn't a loop's name (a path out of the folder, a capital, a dot) writes no file anywhere.
#[test]
fn a_key_that_isnt_a_loops_name_writes_no_file() {
    let mut two = two("names");
    for key in ["loop/../escaped", "loop/Upper", "loop/a.b", "loop/", "loop/sub/dir"] {
        two.at_a.write(Write::Set, key, b"\x01text", NOW).unwrap();
    }
    two.swap();
    two.round("b");
    assert_eq!(files(&two.loops("b")), BTreeMap::new());
    assert!(!two.root.join("escaped.md").exists() && !two.root.join("b-loops").join("sub").exists());
}

/// The switch: off unless the settings say `sync.loops` under `mesh`, whatever the other mesh switches say.
#[test]
fn loops_sync_is_off_unless_switched_on() {
    let home = temp_dir("mesh-projection-switch");
    assert!(!projection::on(&home, projection::LOOPS));
    std::fs::write(home.join("settings.json"), r#"{"mesh": {"node": true, "links": true}}"#).unwrap();
    assert!(!projection::on(&home, projection::LOOPS));
    std::fs::write(home.join("settings.json"), r#"{"mesh": {"sync.loops": true}}"#).unwrap();
    assert!(projection::on(&home, projection::LOOPS));
}

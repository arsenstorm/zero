//! One heavy run at a time per machine (heavy.rs, `zero heavy -- cmd`): the first in line goes, the rest wait in
//! order, each told its place and what runs; a place is its connection's, given up when that closes.

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

use crate::common::temp_dir;
use crate::tunnel::{call, zerod_at};

/// One connection kept open, as `zero heavy` keeps its own while its command runs.
struct Line {
    write: tokio::net::unix::OwnedWriteHalf,
    read: tokio::io::Lines<BufReader<tokio::net::unix::OwnedReadHalf>>,
    next: u64,
}

impl Line {
    async fn open(socket: &Path) -> Line {
        let (read, write) = UnixStream::connect(socket).await.unwrap().into_split();
        Line { write, read: BufReader::new(read).lines(), next: 0 }
    }

    async fn heavy(&mut self, session: &str, command: &str) -> Value {
        self.ask(json!({"session": session, "command": command})).await
    }

    async fn ask(&mut self, fields: Value) -> Value {
        self.next += 1;
        let mut request = json!({"id": self.next, "op": "heavy"});
        request.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        self.write.write_all(format!("{request}\n").as_bytes()).await.unwrap();
        loop {
            let line = tokio::time::timeout(Duration::from_secs(10), self.read.next_line()).await.unwrap().unwrap().unwrap();
            let answer: Value = serde_json::from_str(&line).unwrap();
            if answer["id"] == self.next {
                assert_eq!(answer["ok"], true, "{answer}");
                return answer["result"].clone();
            }
        }
    }
}

#[tokio::test]
async fn one_heavy_run_goes_at_a_time_and_the_next_goes_when_its_connection_closes() {
    let home = temp_dir("heavy-one");
    let (socket, _zerod) = zerod_at(&home).await;
    let (a, b, c) = ("task-a", "task-b", "task-c");

    let mut first = Line::open(&socket).await;
    assert_eq!(first.heavy(a, "cargo test").await["go"], true, "no one ahead: it goes");

    let mut second = Line::open(&socket).await;
    let waiting = second.heavy(b, "npm run build").await;
    assert_eq!(waiting["go"], false, "{waiting}");
    assert_eq!(waiting["ahead"], 1, "{waiting}");
    assert_eq!((waiting["running"]["command"].as_str(), waiting["running"]["task"].as_str()), (Some("cargo test"), Some(a)), "{waiting}");
    let said = waiting["words"].as_str().unwrap_or("");
    assert!(said.contains("one heavy run at a time") && said.contains("`cargo test`"), "why it waits, in words: {said}");

    let mut third = Line::open(&socket).await;
    assert_eq!(third.heavy(c, "npx playwright test").await["ahead"], 2, "in order");
    // Asked again on the same connection: the same place, never a second one.
    assert_eq!(second.heavy(b, "npm run build").await["ahead"], 1);

    let queue = call(&socket, json!({"op": "heavyQueue"})).await.unwrap();
    let commands: Vec<&str> = queue.as_array().unwrap().iter().filter_map(|r| r["command"].as_str()).collect();
    assert_eq!(commands, ["cargo test", "npm run build", "npx playwright test"], "{queue}");

    // The run ends (or is killed, or times out): its connection closes, and the next goes.
    drop(first);
    let mut went = Value::Null;
    for _ in 0..200 {
        went = second.heavy(b, "npm run build").await;
        if went["go"] == true {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(went["go"], true, "{went}");
    assert_eq!(third.heavy(c, "npx playwright test").await["ahead"], 1, "one place nearer");

    // One that leaves while waiting gives up its place too.
    drop(third);
    let mut fourth = Line::open(&socket).await;
    for _ in 0..200 {
        if fourth.heavy(a, "make").await["ahead"] == 1 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the place of one that left was kept: {}", call(&socket, json!({"op": "heavyQueue"})).await.unwrap());
}

/// zerod restarted under a running command: its wrapper comes back as the one running (`running`), ahead of any that
/// came back first, so two never run at once.
#[tokio::test]
async fn a_run_back_after_zerod_restarted_goes_ahead_of_the_waiting() {
    let home = temp_dir("heavy-back");
    let (socket, _zerod) = zerod_at(&home).await;
    let mut waiting = Line::open(&socket).await;
    assert_eq!(waiting.heavy("task-b", "make").await["go"], true, "alone, it would go");
    let mut back = Line::open(&socket).await;
    assert_eq!(back.ask(json!({"session": "task-a", "command": "cargo test", "running": true})).await["go"], true);
    let behind = waiting.heavy("task-b", "make").await;
    assert_eq!((behind["go"].clone(), behind["ahead"].clone()), (json!(false), json!(1)), "{behind}");
}

//! One heavy run at a time per machine (the user, 2026-12-24: compute ran out of memory twice with builds, test suites
//! and browsers running together). A task's heavy command runs through `zero heavy -- cmd`, which takes a place here
//! and waits its turn: the first in line runs, the rest wait in order, each told its place and what runs. A place is
//! its connection's (server/connection.rs, Held): the run ends, is killed or times out, its connection closes, and the
//! next one goes. zerod only says whose turn it is; the command runs as the wrapper's own child, in its task's tree.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use serde_json::{Value, json};
use tokio::time::Instant;

#[derive(Default)]
pub struct Queue {
    line: Mutex<Vec<Run>>,
    next: AtomicU64,
}

struct Run {
    id: u64,
    task: Option<String>,
    command: String,
    since: Instant,
}

/// A place in line, given up when dropped.
pub struct Ticket {
    id: u64,
    queue: Weak<Queue>,
}

impl Drop for Ticket {
    fn drop(&mut self) {
        if let Some(queue) = self.queue.upgrade() {
            queue.line.lock().unwrap().retain(|run| run.id != self.id)
        }
    }
}

impl Queue {
    /// A place at the end of the line for `task`'s (none: the user's) `command`; at the front for one that already
    /// runs (`running`: zerod restarted under it, so the line it was first in went with the old zerod).
    pub fn join(self: &Arc<Self>, task: Option<String>, command: String, running: bool) -> Ticket {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let run = Run { id, task, command, since: Instant::now() };
        let mut line = self.line.lock().unwrap();
        if running {
            line.insert(0, run)
        } else {
            line.push(run)
        }
        Ticket { id, queue: Arc::downgrade(self) }
    }

    /// Whether `ticket` goes now (`go`), else how many are ahead, what runs, and why it waits in words.
    pub fn turn(&self, ticket: &Ticket) -> Value {
        let line = self.line.lock().unwrap();
        let Some(place) = line.iter().position(|run| run.id == ticket.id) else { return json!({"go": true}) };
        if place == 0 {
            return json!({"go": true});
        }
        let running = &line[0];
        let words = format!(
            "Zero runs one heavy run at a time on this machine, so its memory holds: `{}` runs now{}, for {}. {} ahead of yours; it starts on its own.",
            running.command,
            running.task.as_deref().map(|t| format!(" (task {t})")).unwrap_or_default(),
            minutes(running.since),
            if place == 1 { "It's the one".to_string() } else { format!("{place} are") },
        );
        json!({"go": false, "ahead": place, "running": row(running), "words": words})
    }

    /// The line, the running one first.
    pub fn list(&self) -> Value {
        json!(self.line.lock().unwrap().iter().map(row).collect::<Vec<_>>())
    }
}

fn row(run: &Run) -> Value {
    json!({"task": run.task, "command": run.command, "seconds": run.since.elapsed().as_secs()})
}

/// "4 min", "20 s".
fn minutes(since: Instant) -> String {
    let seconds = since.elapsed().as_secs();
    if seconds >= 60 { format!("{} min", seconds / 60) } else { format!("{seconds} s") }
}

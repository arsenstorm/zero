//! The two sockets `zero` speaks on, as the Swift `zero` does: zero.sock (asks and notes, one JSON object a line each
//! way) and zerod.sock (requests `{op, id, …}`, answered `{id, ok, result|error}`, events between them).

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;

use serde_json::{Map, Value, json};

use crate::fail;

pub fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// $HOME, as zerod finds ~/.zero.
pub fn home() -> String {
    env("HOME").unwrap_or_else(account_home)
}

/// The account's home as its passwd entry has it, whatever $HOME says: where Foundation's "~" is.
pub fn account_home() -> String {
    crate::sys::account_home()
}

pub fn ask_socket() -> String {
    env("ZERO_SOCKET").unwrap_or_else(|| home() + "/.zero/zero.sock")
}

pub fn daemon_socket() -> String {
    env("ZERO_DAEMON").filter(|d| !d.is_empty()).unwrap_or_else(|| home() + "/.zero/zerod.sock")
}

/// The folder an agent's files go in (presence, video frames): its zerod's, so a test zerod's agents keep to its own.
pub fn agent_dir() -> PathBuf {
    match env("ZERO_DAEMON").filter(|d| !d.is_empty()) {
        Some(daemon) => PathBuf::from(daemon).parent().map(PathBuf::from).unwrap_or_default(),
        None => PathBuf::from(home()).join(".zero"),
    }
}

/// Why an I/O call failed, in the system's words: errno's on Unix (as the Swift `zero` says it), Windows' own there.
fn reason(error: &std::io::Error) -> String {
    #[cfg(unix)]
    return strerror(error.raw_os_error().unwrap_or(0));
    #[cfg(windows)]
    return error.to_string();
}

/// errno's words, as C's strerror has them (the Swift `zero`'s); Windows' own words for its codes there.
pub fn strerror(code: i32) -> String {
    #[cfg(unix)]
    // SAFETY: strerror returns a static string for any code.
    return unsafe { std::ffi::CStr::from_ptr(libc::strerror(code)).to_string_lossy().into_owned() };
    #[cfg(windows)]
    return std::io::Error::from_raw_os_error(code).to_string();
}

/// One connection, read a line at a time.
pub struct Socket {
    writer: crate::sys::Pipe,
    reader: BufReader<crate::sys::Pipe>,
}

impl Socket {
    /// Connected, or why not as "connect PATH: reason".
    pub fn connect(path: &str) -> Result<Socket, String> {
        let (reader, writer) = crate::sys::connect(path).map_err(|e| format!("connect {path}: {}", reason(&e)))?;
        Ok(Socket { reader: BufReader::new(reader), writer })
    }

    /// zero.sock, or the command fails saying Zero isn't running.
    pub fn asks() -> Socket {
        Socket::connect(&ask_socket()).unwrap_or_else(|e| fail(&format!("zero: Zero.app is not running ({e})")))
    }

    pub fn send(&mut self, value: &Value) -> bool {
        self.writer.write_all(format!("{value}\n").as_bytes()).is_ok()
    }

    /// The next line, or what's left at the end; None after that.
    pub fn line(&mut self) -> Option<String> {
        let mut bytes = vec![];
        match self.reader.read_until(b'\n', &mut bytes) {
            Ok(0) | Err(_) => None,
            Ok(_) => {
                if bytes.last() == Some(&b'\n') {
                    bytes.pop();
                }
                Some(String::from_utf8_lossy(&bytes).into_owned())
            }
        }
    }

    /// zero.sock's next reply: an object with a string op (as the Swift Response decodes); None for anything else.
    pub fn reply(&mut self) -> Option<Value> {
        let reply: Value = serde_json::from_str(&self.line()?).ok()?;
        reply["op"].as_str()?;
        let loose = ["id", "message", "chunk"].iter().any(|k| !matches!(reply.get(*k), None | Some(Value::Null | Value::String(_))));
        (!loose).then_some(reply)
    }
}

/// A link to zerod: requests numbered from 1, each answered by its id.
pub struct Zerod {
    socket: Socket,
    next: u64,
}

impl From<Socket> for Zerod {
    fn from(socket: Socket) -> Zerod {
        Zerod { socket, next: 0 }
    }
}

impl Zerod {
    pub fn open() -> Zerod {
        Zerod::try_open().unwrap_or_else(|| fail("zero: Zero's daemon isn't running (open Zero)"))
    }

    pub fn try_open() -> Option<Zerod> {
        Socket::connect(&daemon_socket()).ok().map(|socket| Zerod { socket, next: 0 })
    }

    /// One request, its null fields left out; zerod's result, or the command fails with zerod's words.
    pub fn call(&mut self, op: &str, fields: Value) -> Value {
        self.try_call(op, fields).unwrap_or_else(|e| fail(&format!("zero: {e}")))
    }

    pub fn try_call(&mut self, op: &str, fields: Value) -> Result<Value, String> {
        self.next += 1;
        let mut body: Map<String, Value> = fields.as_object().cloned().unwrap_or_default();
        body.retain(|_, v| !v.is_null());
        body.insert("op".into(), json!(op));
        body.insert("id".into(), json!(self.next));
        if !self.socket.send(&Value::Object(body)) {
            return Err(format!(
                "Couldn't write to zerod: write: {}",
                strerror(std::io::Error::last_os_error().raw_os_error().unwrap_or(0))
            ));
        }
        while let Some(line) = self.socket.line() {
            let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
            if message.get("event").is_some_and(Value::is_string) || message["id"].as_u64() != Some(self.next) {
                continue;
            }
            if message["ok"] == json!(true) {
                return Ok(message.get("result").cloned().unwrap_or(Value::Null));
            }
            return Err(message["error"].as_str().unwrap_or("zerod refused the request").to_string());
        }
        Err(CLOSED.into())
    }
}

/// zerod went away with a call unanswered (restarting, say): asked again on a new link, it may well be answered.
pub const CLOSED: &str = "zerod closed the connection";

/// One request on a link of its own.
pub fn zerod(op: &str, fields: Value) -> Value {
    Zerod::open().call(op, fields)
}

pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// Seconds since 1970 as "2026-12-01T00:28:05Z".
pub fn iso(seconds: i64) -> String {
    let (days, rest) = (seconds.div_euclid(86400), seconds.rem_euclid(86400));
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rest / 3600, rest % 3600 / 60, rest % 60)
}

/// An ask's id: six letters and digits that can't be mistaken for one another.
pub fn new_id() -> String {
    const ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
    crate::sys::random::<6>().iter().map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char).collect()
}

/// A JSON string, as the Swift `zero` writes one.
pub fn quote(text: &str) -> String {
    Value::String(text.into()).to_string()
}

#[cfg(test)]
mod tests {
    #[test]
    fn iso_dates() {
        assert_eq!(super::iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(super::iso(1_796_084_885), "2026-12-01T00:28:05Z");
        assert_eq!(super::iso(951_782_400), "2000-02-29T00:00:00Z");
    }
}

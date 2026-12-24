//! zerod's local sockets (zerod.sock, zero.sock, agents.sock, asks.sock): Unix sockets, and on Windows named pipes
//! named after the same paths (build-dev/web/plan-windows.md 1.1), so every path stays what it is everywhere else.

use std::path::Path;

/// What the kernel says of a connection's peer (peer.rs): macOS's audit token; on Windows the same shape with only its
/// pid (at 5, where the audit token has it); none on Linux yet.
pub type Token = Option<[u32; 8]>;

/// The pipe a socket's path names on Windows: `\\.\pipe\zero-<hash of the path>-<its file's name>`. A path that is a
/// pipe's name already is kept. The same in the `zero` crate (wire.rs), which reaches zerod by these names.
pub fn pipe_name(path: &Path) -> String {
    let path = path.to_string_lossy();
    if path.starts_with(r"\\.\pipe\") {
        return path.into_owned();
    }
    let key = path.replace('/', "\\").to_lowercase();
    let file = key.rsplit('\\').next().unwrap_or_default().trim_end_matches(".sock").to_string();
    format!(r"\\.\pipe\zero-{:016x}-{file}", path_hash(Path::new(&*path)))
}

/// A path's FNV-1a hash, as Windows names it: case and either slash ignored. What zerod's pipes and jobs are named by.
pub fn path_hash(path: &Path) -> u64 {
    let key = path.to_string_lossy().replace('/', "\\").to_lowercase();
    key.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

#[cfg(unix)]
pub use tokio::net::UnixStream as Stream;

/// A socket's listener: the owner's only, as whoever can write to it runs agents.
#[cfg(unix)]
pub struct Listener(tokio::net::UnixListener);

#[cfg(unix)]
impl Listener {
    /// Listening at `path`, in place of anything there before; or, in the build a graceful restart became, on the very
    /// socket the zerod before listened on (handed).
    pub async fn bind(path: &Path) -> std::io::Result<Listener> {
        use std::os::unix::fs::PermissionsExt;
        let name = format!("unix:{}", path.display());
        let listener = match handed::take(&name) {
            Some(fd) => {
                let listener = std::os::unix::net::UnixListener::from(fd);
                listener.set_nonblocking(true)?;
                tokio::net::UnixListener::from_std(listener)?
            }
            None => {
                let _ = std::fs::remove_file(path);
                let listener = tokio::net::UnixListener::bind(path)?;
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
                listener
            }
        };
        handed::keep(name, std::os::fd::AsRawFd::as_raw_fd(&listener));
        Ok(Listener(listener))
    }

    /// The next connection, with what the kernel says of its peer. None once a restart holds the sockets (handed::hold):
    /// what comes then waits in the kernel's queue for the build after this one.
    pub async fn accept(&mut self) -> std::io::Result<(Stream, Token)> {
        let (stream, _) = tokio::select! {
            biased;
            _ = handed::held() => std::future::pending().await,
            accepted = self.0.accept() => accepted?,
        };
        let token = crate::peer::audit_token(std::os::fd::AsRawFd::as_raw_fd(&stream));
        Ok((stream, token))
    }
}

/// The requests a server is still answering (Busy, one each), for a restart to wait on before its exec: one cut off
/// there sees its connection close, and a write it asked for may or may not have been done. Waits that last as long as
/// they must (`wait`, a subscription) aren't counted: their clients wait again on the new build.
#[derive(Default)]
pub struct InFlight(std::sync::atomic::AtomicUsize);

/// zerod's own requests in flight, on every socket it serves.
pub static IN_FLIGHT: InFlight = InFlight(std::sync::atomic::AtomicUsize::new(0));

/// One request in flight, until dropped (answered, or given up).
pub struct Busy<'a>(&'a InFlight);

impl InFlight {
    pub fn busy(&self) -> Busy<'_> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Busy(self)
    }

    /// Waits until no request is in flight, up to `most`. False when one still was.
    pub async fn idle(&self, most: std::time::Duration) -> bool {
        let deadline = tokio::time::Instant::now() + most;
        while self.0.load(std::sync::atomic::Ordering::SeqCst) > 0 {
            if tokio::time::Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        true
    }
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Listening on TCP `address` (127.0.0.1:47000, [::]:47443), or in the build a graceful restart became, on the socket
/// the zerod before listened on there (handed).
pub async fn tcp(address: &str) -> std::io::Result<tokio::net::TcpListener> {
    #[cfg(unix)]
    {
        let name = format!("tcp:{address}");
        let listener = match handed::take(&name) {
            Some(fd) => {
                let listener = std::net::TcpListener::from(fd);
                listener.set_nonblocking(true)?;
                tokio::net::TcpListener::from_std(listener)?
            }
            None => tokio::net::TcpListener::bind(address).await?,
        };
        handed::keep(name, std::os::fd::AsRawFd::as_raw_fd(&listener));
        Ok(listener)
    }
    #[cfg(windows)]
    tokio::net::TcpListener::bind(address).await
}

/// The listening sockets a graceful restart hands to the build after it (process::replace_self), by what each listens
/// on ("unix:<path>", "tcp:<address>"). The kernel goes on queueing connections on them while one zerod becomes the
/// next, so nobody asking meanwhile is turned away: an agent's `zero`, the app, a page. Before, every one was refused
/// until the new build had bound them again, seconds later.
#[cfg(unix)]
pub mod handed {
    use std::os::fd::{FromRawFd, OwnedFd, RawFd};
    use std::sync::{LazyLock, Mutex};

    /// Set by replace_self: each socket's descriptor and name, `fd=name` a line. Under ZERO_, so no agent's environment
    /// carries it (process::environment).
    pub const VARIABLE: &str = "ZERO_LISTENING";

    static LISTENING: Mutex<Vec<(String, RawFd)>> = Mutex::new(Vec::new());
    /// The agents' pipes handed over (Session::hand_off): open across the exec alone, named in handoff.json.
    static ACROSS: Mutex<Vec<RawFd>> = Mutex::new(Vec::new());
    /// The names of the sockets this process took over from the one before (carried::check).
    static ADOPTED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    static HOLD: LazyLock<tokio::sync::watch::Sender<bool>> = LazyLock::new(|| tokio::sync::watch::Sender::new(false));

    pub(super) fn keep(name: String, fd: RawFd) {
        let mut listening = LISTENING.lock().unwrap();
        listening.retain(|(kept, _)| *kept != name);
        listening.push((name, fd));
    }

    /// The socket listening on `name` the zerod before handed over: only in that zerod's next build (REPLACED is this
    /// pid), and only a descriptor that is a socket listening still.
    pub(super) fn take(name: &str) -> Option<OwnedFd> {
        if std::env::var(crate::process::REPLACED).ok()? != std::process::id().to_string() {
            return None;
        }
        let list = std::env::var(VARIABLE).ok()?;
        let fd: RawFd = list.lines().find_map(|line| line.split_once('=').filter(|(_, n)| *n == name)?.0.parse().ok())?;
        let option = |which: libc::c_int| {
            let (mut value, mut size) = (0i32, std::mem::size_of::<i32>() as libc::socklen_t);
            // Safety: one socket option of the descriptor, into locals of the right size.
            let got = unsafe { libc::getsockopt(fd, libc::SOL_SOCKET, which, (&raw mut value).cast(), &mut size) };
            (got == 0).then_some(value).ok_or_else(std::io::Error::last_os_error)
        };
        // Listening, or a socket where the kernel won't say (macOS answers SO_ACCEPTCONN for TCP alone, ENOPROTOOPT
        // for a Unix socket): the name came from the zerod before, by this very pid.
        let listening = match option(libc::SO_ACCEPTCONN) {
            Ok(listens) => listens != 0,
            Err(error) => error.raw_os_error() == Some(libc::ENOPROTOOPT) && option(libc::SO_TYPE).is_ok(),
        };
        if !listening {
            return None;
        }
        // Safety: handed to this process by the one before for this name, and taken once (bind is called once per name).
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        // Closed on any exec but the next restart's again.
        unsafe { libc::fcntl(std::os::fd::AsRawFd::as_raw_fd(&fd), libc::F_SETFD, libc::FD_CLOEXEC) };
        ADOPTED.lock().unwrap().push(name.into());
        Some(fd)
    }

    /// The names of the sockets listening now.
    pub fn names() -> Vec<String> {
        LISTENING.lock().unwrap().iter().map(|(name, _)| name.clone()).collect()
    }

    /// The names of the sockets taken over from the zerod before.
    pub fn adopted() -> Vec<String> {
        ADOPTED.lock().unwrap().clone()
    }

    /// Stops accepting: connections from now on wait in the kernel's queue for the next build.
    pub fn hold() {
        HOLD.send_replace(true);
    }

    pub(super) async fn held() {
        let mut hold = HOLD.subscribe();
        let _ = hold.wait_for(|held| *held).await;
    }

    /// A descriptor to leave open across the restart's exec, and only that.
    pub fn across(fd: RawFd) {
        ACROSS.lock().unwrap().push(fd)
    }

    /// Just before the exec: every listening socket and handed pipe left open across it, and the variable that names
    /// the sockets.
    pub fn for_exec() -> String {
        let listening = LISTENING.lock().unwrap();
        for fd in listening.iter().map(|(_, fd)| fd).chain(ACROSS.lock().unwrap().iter()) {
            // Safety: clears close-on-exec on a descriptor this process listens on.
            unsafe {
                let flags = libc::fcntl(*fd, libc::F_GETFD);
                if flags >= 0 {
                    libc::fcntl(*fd, libc::F_SETFD, flags & !libc::FD_CLOEXEC);
                }
            }
        }
        listening.iter().map(|(name, fd)| format!("{fd}={name}")).collect::<Vec<_>>().join("\n")
    }
}

/// A connection to the socket at `path`.
#[cfg(unix)]
pub async fn connect(path: &Path) -> std::io::Result<Stream> {
    Stream::connect(path).await
}

#[cfg(windows)]
pub use self::windows::{Listener, Stream, connect};

#[cfg(windows)]
mod windows {
    use std::io;
    use std::path::Path;
    use std::pin::Pin;
    use std::task::{Context, Poll};
    use std::time::Duration;

    use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions};

    use super::{Token, pipe_name};

    /// Either end of a pipe: the server's, as a listener accepts it, or a client's.
    pub enum Stream {
        Server(NamedPipeServer),
        Client(NamedPipeClient),
    }

    impl AsyncRead for Stream {
        fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
            match self.get_mut() {
                Stream::Server(pipe) => Pin::new(pipe).poll_read(cx, buf),
                Stream::Client(pipe) => Pin::new(pipe).poll_read(cx, buf),
            }
        }
    }

    impl AsyncWrite for Stream {
        fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
            match self.get_mut() {
                Stream::Server(pipe) => Pin::new(pipe).poll_write(cx, buf),
                Stream::Client(pipe) => Pin::new(pipe).poll_write(cx, buf),
            }
        }

        fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            match self.get_mut() {
                Stream::Server(pipe) => Pin::new(pipe).poll_flush(cx),
                Stream::Client(pipe) => Pin::new(pipe).poll_flush(cx),
            }
        }

        fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            match self.get_mut() {
                Stream::Server(pipe) => Pin::new(pipe).poll_shutdown(cx),
                Stream::Client(pipe) => Pin::new(pipe).poll_shutdown(cx),
            }
        }
    }

    /// A pipe's server: one instance waits for the next client while the ones before are served.
    pub struct Listener {
        name: String,
        next: Option<NamedPipeServer>,
    }

    impl Listener {
        /// Listening on the pipe `path` names. The first instance must be this process's own: a pipe of that name
        /// held by another (a zerod still handing over in a restart, or anyone squatting it) is waited out for a few
        /// seconds, then refused.
        pub async fn bind(path: &Path) -> io::Result<Listener> {
            let name = pipe_name(path);
            let mut tries = 0;
            loop {
                match instance(&name, true) {
                    Ok(first) => return Ok(Listener { name, next: Some(first) }),
                    Err(error) if tries < 50 => {
                        tries += 1;
                        let _ = error;
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                    Err(error) => return Err(io::Error::new(error.kind(), format!("{name}: {error}"))),
                }
            }
        }

        pub async fn accept(&mut self) -> io::Result<(Stream, Token)> {
            let server = match self.next.take() {
                Some(server) => server,
                None => instance(&self.name, false)?,
            };
            server.connect().await?;
            // The next client's instance, made now: until it is, a client finds the pipe busy and tries again.
            self.next = instance(&self.name, false).ok();
            let token = client_pid(&server).map(|pid| [0, 0, 0, 0, 0, pid, 0, 0]);
            Ok((Stream::Server(server), token))
        }
    }

    /// The process on the client's end, read while it holds the pipe open (so the id is its own).
    fn client_pid(server: &NamedPipeServer) -> Option<u32> {
        use std::os::windows::io::AsRawHandle;
        let mut pid = 0u32;
        // Safety: the server's own handle, and a u32 to write.
        let read = unsafe { windows_sys::Win32::System::Pipes::GetNamedPipeClientProcessId(server.as_raw_handle(), &mut pid) };
        (read != 0 && pid != 0).then_some(pid)
    }

    fn instance(name: &str, first: bool) -> io::Result<NamedPipeServer> {
        let mut options = ServerOptions::new();
        options.first_pipe_instance(first).reject_remote_clients(true);
        let attributes = owner_only()?;
        // Safety: the attributes point at a security descriptor kept for the process's life (owner_only).
        unsafe { options.create_with_security_attributes_raw(name, attributes as *const _ as *mut _) }
    }

    /// Security attributes that let the user this process runs as, and no one else, open the pipe: Windows' 0600.
    fn owner_only() -> io::Result<&'static windows_sys::Win32::Security::SECURITY_ATTRIBUTES> {
        use std::sync::OnceLock;
        use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
        // The descriptor's address, kept for the process's life: every instance of every pipe uses it.
        static ATTRIBUTES: OnceLock<Result<usize, String>> = OnceLock::new();
        let made = ATTRIBUTES.get_or_init(|| {
            let sddl = format!("D:P(A;;GA;;;{})", crate::sys::user_sid()?);
            let descriptor = crate::sys::security_descriptor(&sddl)?;
            let attributes = Box::new(SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor,
                bInheritHandle: 0,
            });
            Ok(Box::into_raw(attributes) as usize)
        });
        match made {
            // Safety: made from a Box above and never freed.
            Ok(address) => Ok(unsafe { &*(*address as *const SECURITY_ATTRIBUTES) }),
            Err(error) => Err(io::Error::other(error.clone())),
        }
    }

    /// A connection to the pipe `path` names: tried again for a few seconds while it is busy (every instance taken,
    /// the next not made yet).
    pub async fn connect(path: &Path) -> io::Result<Stream> {
        const ERROR_PIPE_BUSY: i32 = 231;
        let name = pipe_name(path);
        let mut tries = 0;
        loop {
            match ClientOptions::new().open(&name) {
                Ok(client) => return Ok(Stream::Client(client)),
                Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY) && tries < 100 => {
                    tries += 1;
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Err(error) => return Err(error),
            }
        }
    }
}

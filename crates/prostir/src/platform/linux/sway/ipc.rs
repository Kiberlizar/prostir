//! Sway's IPC (`$SWAYSOCK`, the format of i3: `sway-ipc(7)`). A message is the bytes
//! `i3-ipc`, its length and its type (each a u32 in the machine's byte order), then
//! that many bytes of JSON. A reply has the type of its request; an event has the
//! high bit set.
//!
//! Only I/O lives here: each request on a connection of its own with time limits, and
//! the stream of events. What the replies mean is read in `mod.rs` and `windows.rs`.

use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::Value;

/// Runs commands, `;` between them; one `{success, error}` for each.
pub const RUN_COMMAND: u32 = 0;
pub const SUBSCRIBE: u32 = 2;
pub const GET_OUTPUTS: u32 = 3;
pub const GET_TREE: u32 = 4;
pub const GET_VERSION: u32 = 7;

/// The bit of the type that makes a message an event.
const EVENT: u32 = 0x8000_0000;
pub const EVENT_WORKSPACE: u32 = EVENT;
pub const EVENT_OUTPUT: u32 = EVENT | 1;
pub const EVENT_SHUTDOWN: u32 = EVENT | 6;

const MAGIC: &[u8; 6] = b"i3-ipc";
const HEADER: usize = 14;

/// The longest message taken (a tree of thousands of windows is a few megabytes): a
/// longer length is no message of Sway's.
const MOST: u32 = 64 << 20;

/// How long a request may take to be written and answered.
pub const TIMEOUT: Duration = Duration::from_secs(2);

/// Sway's socket, from the environment Sway gives its programs; else, in a session
/// that says it is Sway (`XDG_CURRENT_DESKTOP`) but whose `SWAYSOCK` did not reach
/// this program (systemd started it without), the one of this user's running Sway.
pub fn socket() -> Option<PathBuf> {
    if let Some(s) = std::env::var_os("SWAYSOCK").filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(s));
    }
    let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if !desktops.split(':').any(|d| d.eq_ignore_ascii_case("sway")) {
        return None;
    }
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty())?;
    // SAFETY: plain libc call, no arguments.
    let uid = unsafe { libc::getuid() };
    find_socket(Path::new(&runtime), uid, &|path| {
        Client::new(path.to_owned())
            .request(GET_VERSION, "")
            .is_ok()
    })
}

/// The socket of a Sway of user `uid` in `dir` (`sway-ipc.<uid>.<pid>.sock`) that
/// `answers`: the newest process first.
fn find_socket(dir: &Path, uid: u32, answers: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    let prefix = format!("sway-ipc.{uid}.");
    let mut found: Vec<(u32, PathBuf)> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let pid = name.strip_prefix(&prefix)?.strip_suffix(".sock")?;
            Some((pid.parse().ok()?, e.path()))
        })
        .collect();
    found.sort_by_key(|(pid, _)| std::cmp::Reverse(*pid));
    found
        .into_iter()
        .map(|(_, path)| path)
        .find(|path| answers(path))
}

/// A message of type `kind` with `payload`.
pub fn encode(kind: u32, payload: &str) -> Vec<u8> {
    let mut m = Vec::with_capacity(HEADER + payload.len());
    m.extend_from_slice(MAGIC);
    m.extend_from_slice(&(payload.len() as u32).to_ne_bytes());
    m.extend_from_slice(&kind.to_ne_bytes());
    m.extend_from_slice(payload.as_bytes());
    m
}

/// Reads one message: its type and payload. Fails on a stream that ends within it,
/// on other bytes than `i3-ipc`, and on a length no message has.
pub fn read_message(from: &mut impl Read) -> io::Result<(u32, Vec<u8>)> {
    let mut header = [0u8; HEADER];
    from.read_exact(&mut header)?;
    if &header[..6] != MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "not an i3-ipc message",
        ));
    }
    let len = u32::from_ne_bytes(header[6..10].try_into().unwrap_or_default());
    let kind = u32::from_ne_bytes(header[10..14].try_into().unwrap_or_default());
    if len > MOST {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("a message of {len} bytes"),
        ));
    }
    let mut payload = vec![0; len as usize];
    from.read_exact(&mut payload)?;
    Ok((kind, payload))
}

/// Sway at one socket, each request on a connection of its own.
#[derive(Debug, Clone)]
pub struct Client {
    path: PathBuf,
    timeout: Duration,
}

impl Client {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            timeout: TIMEOUT,
        }
    }

    /// The one of this session (`$SWAYSOCK`).
    pub fn from_env() -> Option<Self> {
        socket().map(Self::new)
    }

    #[cfg(test)]
    pub fn with_timeout(path: PathBuf, timeout: Duration) -> Self {
        Self { path, timeout }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn connect(&self) -> Result<UnixStream> {
        let socket = UnixStream::connect(&self.path)
            .with_context(|| format!("cannot reach Sway at {:?}", self.path))?;
        socket.set_read_timeout(Some(self.timeout))?;
        socket.set_write_timeout(Some(self.timeout))?;
        Ok(socket)
    }

    /// The process at the other end of the socket (Sway's), as the kernel says it.
    pub fn peer_pid(&self) -> Option<u32> {
        let socket = UnixStream::connect(&self.path).ok()?;
        let mut cred = libc::ucred {
            pid: 0,
            uid: 0,
            gid: 0,
        };
        let mut len = size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: asks for the peer's credentials of a socket that lives through the
        // call, into a `ucred` of the length given.
        let done = unsafe {
            libc::getsockopt(
                socket.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&raw mut cred).cast(),
                &raw mut len,
            )
        };
        (done == 0 && cred.pid > 0).then_some(cred.pid as u32)
    }

    /// One request; its reply's JSON as text.
    pub fn request(&self, kind: u32, payload: &str) -> Result<String> {
        let mut socket = self.connect()?;
        socket.write_all(&encode(kind, payload))?;
        // Events come only to a subscriber: the first message is the reply.
        let (got, reply) = read_message(&mut socket).context("Sway did not answer")?;
        if got != kind {
            bail!("Sway answered request {kind} with a message of type {got}");
        }
        String::from_utf8(reply).context("Sway's answer is not text")
    }

    /// Runs `commands` (`;` between them); for each, whether Sway took it (else what
    /// it said).
    pub fn command(&self, commands: &str) -> Result<Vec<Result<(), String>>> {
        let reply = self.request(RUN_COMMAND, commands)?;
        parse_command_reply(&reply).with_context(|| format!("Sway answered {reply:?}"))
    }

    /// Runs `commands`; an error unless Sway took every one.
    pub fn run(&self, commands: &str) -> Result<()> {
        let done = self.command(commands)?;
        if let Some(Err(why)) = done.into_iter().find(Result::is_err) {
            bail!("Sway refused {commands:?}: {why}");
        }
        Ok(())
    }

    /// A JSON request (`GET_OUTPUTS`, `GET_TREE`, `GET_VERSION`).
    pub fn get(&self, kind: u32) -> Result<Value> {
        let reply = self.request(kind, "")?;
        serde_json::from_str(&reply).context("Sway's answer is not JSON")
    }

    /// A connection that hears the `events` named (`workspace`, `output`,
    /// `shutdown`), once Sway said yes; it waits for them without a time limit.
    pub fn subscribe(&self, events: &[&str]) -> Result<UnixStream> {
        let mut socket = self.connect()?;
        let names = serde_json::to_string(events)?;
        socket.write_all(&encode(SUBSCRIBE, &names))?;
        let (kind, reply) = read_message(&mut socket)?;
        let yes = kind == SUBSCRIBE
            && serde_json::from_slice::<Value>(&reply)
                .ok()
                .and_then(|v| v.get("success")?.as_bool())
                == Some(true);
        if !yes {
            bail!("Sway did not take the subscription");
        }
        socket.set_read_timeout(None)?;
        Ok(socket)
    }
}

/// `RUN_COMMAND`'s reply: an array with `{"success": bool, "error": "..."}` for each
/// command; `None` when it is not that.
pub fn parse_command_reply(reply: &str) -> Option<Vec<Result<(), String>>> {
    let v: Value = serde_json::from_str(reply).ok()?;
    let done = v
        .as_array()?
        .iter()
        .map(|one| {
            if one.get("success").and_then(Value::as_bool) == Some(true) {
                Ok(())
            } else {
                Err(one
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("refused")
                    .to_owned())
            }
        })
        .collect();
    Some(done)
}

/// Text in a command, quoted: a name with a space, a quote or a `;` stays one
/// argument.
pub fn quoted(text: &str) -> String {
    let mut q = String::with_capacity(text.len() + 2);
    q.push('"');
    for c in text.chars() {
        if c == '"' || c == '\\' {
            q.push('\\');
        }
        q.push(c);
    }
    q.push('"');
    q
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;
    use std::sync::{Arc, Mutex};

    /// A pretend Sway on a socket of its own: answers each request with what
    /// `answer` gives for it (`None`: says nothing and keeps the connection), and
    /// keeps every request it heard.
    pub struct FakeSway {
        pub path: PathBuf,
        pub heard: Arc<Mutex<Vec<(u32, String)>>>,
        dir: PathBuf,
    }

    impl FakeSway {
        pub fn start(
            name: &str,
            answer: impl Fn(u32, &str) -> Option<Vec<u8>> + Send + 'static,
        ) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("prostir-fake-sway-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("sway-ipc.sock");
            let listener = UnixListener::bind(&path).unwrap();
            let heard = Arc::new(Mutex::new(Vec::new()));
            let log = heard.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { return };
                    let Ok((kind, payload)) = read_message(&mut stream) else {
                        continue;
                    };
                    let payload = String::from_utf8_lossy(&payload).into_owned();
                    let reply = answer(kind, &payload);
                    log.lock().unwrap().push((kind, payload));
                    match reply {
                        Some(bytes) => {
                            let _ = stream.write_all(&bytes);
                        }
                        // Kept open and never answered, as a Sway that hangs.
                        None => std::mem::forget(stream),
                    }
                }
            });
            Self { path, heard, dir }
        }

        pub fn client(&self) -> Client {
            Client::with_timeout(self.path.clone(), Duration::from_millis(300))
        }

        pub fn heard(&self) -> Vec<(u32, String)> {
            self.heard.lock().unwrap().clone()
        }
    }

    impl Drop for FakeSway {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn finds_the_socket_of_a_running_sway() {
        let dir = std::env::temp_dir().join(format!("prostir-swaysock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in [
            "sway-ipc.1000.40.sock",
            "sway-ipc.1000.77.sock",
            "sway-ipc.1000.90.sock",
            "sway-ipc.1001.95.sock",
            "wayland-1",
        ] {
            std::fs::write(dir.join(name), "").unwrap();
        }
        // 90 does not answer, 95 is another user's: the newest that answers is 77.
        let answers = |p: &Path| !p.ends_with("sway-ipc.1000.90.sock");
        let found = find_socket(&dir, 1000, &answers).unwrap();
        assert!(found.ends_with("sway-ipc.1000.77.sock"), "{found:?}");
        assert!(find_socket(&dir, 1002, &answers).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_message_is_written_and_read_back() {
        let m = encode(GET_TREE, "{}");
        assert_eq!(&m[..6], b"i3-ipc");
        assert_eq!(m.len(), HEADER + 2);
        let (kind, payload) = read_message(&mut &m[..]).unwrap();
        assert_eq!((kind, payload.as_slice()), (GET_TREE, &b"{}"[..]));
        // Cut short, or not i3-ipc, or of no length a message has.
        assert!(read_message(&mut &m[..HEADER + 1]).is_err());
        assert!(read_message(&mut &m[..5]).is_err());
        let mut other = m.clone();
        other[0] = b'x';
        assert!(read_message(&mut &other[..]).is_err());
        let mut huge = m;
        huge[6..10].copy_from_slice(&(MOST + 1).to_ne_bytes());
        assert!(read_message(&mut &huge[..]).is_err());
    }

    #[test]
    fn command_replies_say_which_command_failed() {
        let done = parse_command_reply(
            r#"[{"success":true},{"success":false,"parse_error":false,"error":"Unknown output"}]"#,
        )
        .unwrap();
        assert_eq!(done, [Ok(()), Err("Unknown output".to_owned())]);
        assert!(parse_command_reply("{}").is_none());
        assert!(parse_command_reply("nonsense").is_none());
    }

    #[test]
    fn names_are_quoted_whole() {
        assert_eq!(quoted("HEADLESS-1"), "\"HEADLESS-1\"");
        assert_eq!(quoted("a \"b\"; c\\"), "\"a \\\"b\\\"; c\\\\\"");
    }

    /// The process behind a socket: here the test's own (the pretend Sway is a thread).
    #[test]
    fn the_process_behind_the_socket() {
        let sway = FakeSway::start("peer", |kind, _| Some(encode(kind, "{}")));
        assert_eq!(sway.client().peer_pid(), Some(std::process::id()));
        let gone = Client::new(std::env::temp_dir().join("prostir-no-such-sway.sock"));
        assert_eq!(gone.peer_pid(), None);
    }

    #[test]
    fn a_request_gets_its_reply() {
        let sway = FakeSway::start("reply", |kind, _| {
            Some(encode(kind, r#"[{"success":true}]"#))
        });
        let done = sway.client().command("create_output").unwrap();
        assert_eq!(done, [Ok(())]);
        assert_eq!(sway.heard(), [(RUN_COMMAND, "create_output".to_owned())]);
    }

    /// A Sway that hangs, closes the connection, says half a message or answers
    /// another request: an error, within the time limit.
    #[test]
    fn a_silent_or_broken_sway_is_an_error_in_time() {
        let silent = FakeSway::start("silent", |_, _| None);
        let started = std::time::Instant::now();
        assert!(silent.client().get(GET_OUTPUTS).is_err());
        assert!(started.elapsed() < Duration::from_secs(2));
        let closes = FakeSway::start("closes", |_, _| Some(Vec::new()));
        assert!(closes.client().get(GET_OUTPUTS).is_err());
        let half = FakeSway::start("half", |kind, _| {
            let mut m = encode(kind, "[]");
            m.pop();
            Some(m)
        });
        assert!(half.client().get(GET_OUTPUTS).is_err());
        let other = FakeSway::start("other", |_, _| Some(encode(GET_TREE, "{}")));
        assert!(other.client().get(GET_OUTPUTS).is_err());
        let gone = Client::new(std::env::temp_dir().join("prostir-no-such-sway.sock"));
        assert!(gone.get(GET_VERSION).is_err());
    }

    #[test]
    fn a_subscription_hears_events() {
        let sway = FakeSway::start("events", |kind, _| {
            let mut m = encode(kind, r#"{"success":true}"#);
            m.extend(encode(EVENT_WORKSPACE, r#"{"change":"reload"}"#));
            Some(m)
        });
        let mut events = sway.client().subscribe(&["workspace", "shutdown"]).unwrap();
        let (kind, payload) = read_message(&mut events).unwrap();
        assert_eq!(kind, EVENT_WORKSPACE);
        assert_eq!(payload, br#"{"change":"reload"}"#);
        assert_eq!(
            sway.heard(),
            [(SUBSCRIBE, r#"["workspace","shutdown"]"#.to_owned())]
        );
        let refuses = FakeSway::start("refuses", |kind, _| {
            Some(encode(kind, r#"{"success":false}"#))
        });
        assert!(refuses.client().subscribe(&["workspace"]).is_err());
    }
}

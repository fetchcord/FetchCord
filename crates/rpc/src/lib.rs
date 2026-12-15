//! Minimal Discord local IPC client: just enough to set a Rich Presence.
//!
//! Wire format: every frame is `opcode: u32 LE`, `length: u32 LE`, then
//! `length` bytes of JSON. The transport is a unix socket on Linux/macOS and
//! a named pipe on Windows; both are plain byte streams, so std is enough.

use std::fmt;
use std::io::{self, Read, Write};
use std::time::Duration;

use serde_json::{json, Value};

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;

/// Discord never sends anything close to this; it guards against reading a
/// garbage length from something that is not Discord.
const MAX_FRAME: u32 = 1 << 20;
const IO_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug)]
pub enum Error {
    /// No Discord IPC endpoint was found (is the desktop client running?).
    NotRunning,
    Io(io::Error),
    /// Discord answered with something that is not valid protocol.
    Protocol(String),
    /// Discord rejected the handshake or a command.
    Discord { code: i64, message: String },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotRunning => write!(f, "no Discord IPC endpoint found (is Discord open?)"),
            Error::Io(e) => write!(f, "io error: {e}"),
            Error::Protocol(m) => write!(f, "protocol error: {m}"),
            Error::Discord { code, message } => write!(f, "Discord error {code}: {message}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

trait Pipe: Read + Write + Send {}
impl<T: Read + Write + Send> Pipe for T {}

pub struct Client {
    pipe: Box<dyn Pipe>,
    nonce: u64,
}

impl Client {
    /// Connect to the first Discord client that answers and complete the
    /// handshake. Returns the READY payload alongside the client.
    pub fn connect(client_id: &str) -> Result<(Self, Value)> {
        let mut client = Client { pipe: open_pipe()?, nonce: 0 };
        client.send(OP_HANDSHAKE, &json!({ "v": 1, "client_id": client_id }))?;
        let ready = client.recv()?;
        if ready["evt"] != "READY" {
            return Err(Error::Protocol(format!("expected READY, got {ready}")));
        }
        Ok((client, ready))
    }

    /// Set the presence. `activity` is a Discord activity object; `None`
    /// clears the presence. Returns the activity as Discord resolved it.
    pub fn set_activity(&mut self, activity: Option<&Value>) -> Result<Value> {
        self.nonce += 1;
        let nonce = self.nonce.to_string();
        self.send(
            OP_FRAME,
            &json!({
                "cmd": "SET_ACTIVITY",
                "args": { "pid": std::process::id(), "activity": activity },
                "nonce": nonce,
            }),
        )?;
        loop {
            let reply = self.recv()?;
            // Skip unrelated dispatches; only our own reply carries the nonce.
            if reply["nonce"] != nonce.as_str() {
                continue;
            }
            if reply["evt"] == "ERROR" {
                return Err(discord_error(&reply["data"]));
            }
            return Ok(reply["data"].clone());
        }
    }

    /// Ask the user, in a popup inside their Discord app, to approve this
    /// application for `scopes`, added to their own account and not to a
    /// server. Waits up to `wait` for their answer and returns Discord's
    /// one-time approval code.
    pub fn authorize(&mut self, client_id: &str, scopes: &[&str], wait: Duration) -> Result<String> {
        self.nonce += 1;
        let nonce = self.nonce.to_string();
        self.send(
            OP_FRAME,
            &json!({ "cmd": "AUTHORIZE", "args": { "client_id": client_id, "scopes": scopes, "integration_type": 1 }, "nonce": nonce }),
        )?;
        let deadline = std::time::Instant::now() + wait;
        loop {
            let reply = match self.recv() {
                // Nothing arrived yet: the user is still looking at the popup.
                Err(Error::Io(e))
                    if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut)
                        && std::time::Instant::now() < deadline =>
                {
                    continue
                }
                other => other?,
            };
            if reply["nonce"] != nonce.as_str() {
                continue;
            }
            if reply["evt"] == "ERROR" {
                return Err(discord_error(&reply["data"]));
            }
            return reply["data"]["code"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| Error::Protocol("no approval code in the answer".into()));
        }
    }

    fn send(&mut self, op: u32, payload: &Value) -> Result<()> {
        let body = payload.to_string().into_bytes();
        let mut frame = Vec::with_capacity(8 + body.len());
        frame.extend_from_slice(&op.to_le_bytes());
        frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
        frame.extend_from_slice(&body);
        self.pipe.write_all(&frame)?;
        Ok(())
    }

    fn recv(&mut self) -> Result<Value> {
        loop {
            let mut header = [0u8; 8];
            self.pipe.read_exact(&mut header)?;
            let op = u32::from_le_bytes(header[..4].try_into().unwrap());
            let len = u32::from_le_bytes(header[4..].try_into().unwrap());
            if len > MAX_FRAME {
                return Err(Error::Protocol(format!("frame of {len} bytes")));
            }
            let mut body = vec![0u8; len as usize];
            self.pipe.read_exact(&mut body)?;
            let value: Value = serde_json::from_slice(&body)
                .map_err(|e| Error::Protocol(format!("bad json: {e}")))?;
            match op {
                OP_FRAME => return Ok(value),
                OP_CLOSE => return Err(discord_error(&value)),
                OP_PING => self.send(OP_PONG, &value)?,
                OP_PONG => {}
                other => return Err(Error::Protocol(format!("unknown opcode {other}"))),
            }
        }
    }
}

fn discord_error(data: &Value) -> Error {
    Error::Discord {
        code: data["code"].as_i64().unwrap_or(0),
        message: data["message"].as_str().unwrap_or("unknown").to_owned(),
    }
}

#[cfg(unix)]
fn open_pipe() -> Result<Box<dyn Pipe>> {
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;

    let mut bases: Vec<PathBuf> = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .collect();
    bases.push(PathBuf::from("/tmp"));

    // Sandboxed installs put the socket in a subdirectory of the runtime dir.
    const SUBDIRS: [&str; 4] = [
        "",
        "app/com.discordapp.Discord",
        "app/dev.vencord.Vesktop",
        "snap.discord",
    ];

    for base in &bases {
        for sub in SUBDIRS {
            for i in 0..10 {
                let path = base.join(sub).join(format!("discord-ipc-{i}"));
                if let Ok(stream) = UnixStream::connect(&path) {
                    stream.set_read_timeout(Some(IO_TIMEOUT))?;
                    stream.set_write_timeout(Some(IO_TIMEOUT))?;
                    return Ok(Box::new(stream));
                }
            }
        }
    }
    Err(Error::NotRunning)
}

#[cfg(windows)]
fn open_pipe() -> Result<Box<dyn Pipe>> {
    for i in 0..10 {
        if let Ok(pipe) = windows::Limited::open(&format!(r"\\.\pipe\discord-ipc-{i}"), IO_TIMEOUT) {
            return Ok(Box::new(pipe));
        }
    }
    Err(Error::NotRunning)
}

#[cfg(windows)]
mod windows {
    use std::fs::File;
    use std::io::{self, Read, Write};
    use std::os::windows::io::AsRawHandle;
    use std::time::{Duration, Instant};

    const LOOK_AGAIN: Duration = Duration::from_millis(10);

    /// A named pipe whose reads give up after a while. Windows has no such
    /// setting for a pipe opened as a file, and a Discord that hangs would
    /// otherwise hang us too, so look for data first and read only what is
    /// there. Writes need no limit: one short frame at a time fits in the
    /// pipe's buffer, and the next one waits for the answer.
    pub struct Limited {
        file: File,
        limit: Duration,
    }

    impl Limited {
        pub fn open(path: &str, limit: Duration) -> io::Result<Limited> {
            Ok(Limited { file: File::options().read(true).write(true).open(path)?, limit })
        }

        /// How many bytes can be read without waiting.
        fn available(&self) -> io::Result<usize> {
            #[link(name = "kernel32")]
            extern "system" {
                fn PeekNamedPipe(
                    pipe: *mut std::ffi::c_void, buffer: *mut u8, size: u32, read: *mut u32, available: *mut u32, left: *mut u32,
                ) -> i32;
            }
            let none = std::ptr::null_mut;
            let mut available = 0;
            // SAFETY: the handle is open as long as `file` is, and the call
            // is told that there is no buffer to copy into.
            let worked = unsafe { PeekNamedPipe(self.file.as_raw_handle().cast(), std::ptr::null_mut(), 0, none(), &mut available, none()) };
            if worked == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(available as usize)
        }
    }

    impl Read for Limited {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let deadline = Instant::now() + self.limit;
            loop {
                let available = self.available()?;
                if available > 0 || buffer.is_empty() {
                    let size = available.min(buffer.len());
                    return self.file.read(&mut buffer[..size]);
                }
                if Instant::now() >= deadline {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "no answer in time"));
                }
                std::thread::sleep(LOOK_AGAIN);
            }
        }
    }

    impl Write for Limited {
        fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
            self.file.write(buffer)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.file.flush()
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::os::windows::io::FromRawHandle;

        /// The other end of a pipe, as Discord would hold it.
        fn server(path: &str) -> File {
            #[link(name = "kernel32")]
            extern "system" {
                fn CreateNamedPipeW(
                    name: *const u16, open: u32, mode: u32, instances: u32, out: u32, input: u32, timeout: u32,
                    security: *mut std::ffi::c_void,
                ) -> *mut std::ffi::c_void;
            }
            const BOTH_WAYS: u32 = 3;
            let name: Vec<u16> = path.encode_utf16().chain([0]).collect();
            // SAFETY: the name ends in a zero, and the handle is ours alone.
            unsafe {
                let handle = CreateNamedPipeW(name.as_ptr(), BOTH_WAYS, 0, 1, 4096, 4096, 0, std::ptr::null_mut());
                assert!(handle as isize != -1, "{}", io::Error::last_os_error());
                File::from_raw_handle(handle.cast())
            }
        }

        #[test]
        fn a_silent_discord_is_given_up_on() {
            let path = format!(r"\\.\pipe\fetchcord-test-{}", std::process::id());
            let mut discord = server(&path);
            let mut pipe = Limited::open(&path, Duration::from_millis(300)).unwrap();

            pipe.write_all(b"hello").unwrap();
            let mut heard = [0; 5];
            discord.read_exact(&mut heard).unwrap();
            assert_eq!(&heard, b"hello");

            // Nothing comes back.
            let began = Instant::now();
            let mut answer = [0; 4];
            assert_eq!(pipe.read_exact(&mut answer).unwrap_err().kind(), io::ErrorKind::TimedOut);
            assert!(began.elapsed() >= Duration::from_millis(300) && began.elapsed() < Duration::from_secs(5));

            // The pipe still works, also for an answer in two parts.
            let late = std::thread::spawn(move || {
                discord.write_all(b"ab").unwrap();
                std::thread::sleep(Duration::from_millis(100));
                discord.write_all(b"cd").unwrap();
                discord
            });
            pipe.read_exact(&mut answer).unwrap();
            assert_eq!(&answer, b"abcd");

            // Discord quits: that is noticed at once, not after the limit.
            drop(late.join().unwrap());
            assert_ne!(pipe.read(&mut answer).unwrap_err().kind(), io::ErrorKind::TimedOut);
        }
    }
}

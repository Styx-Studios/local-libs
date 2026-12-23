//! One call to the app, which its caller may give up, and what is known of it when it ends without
//! a result.
//!
//! The app cannot be told to stop what it runs, so giving a call up only ends the wait. The app
//! still owes that call's reply: the bridge keeps the connection and remembers the reply, and the
//! next call reads it and drops it before it is sent, so calls stay in order and none gets the
//! reply of another. While it waits for that, the next call is in the queue: nothing of it has
//! gone out, and it can be given up without a trace.

use std::fmt;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{MAX_REPLY_BYTES, REPLY_TIMEOUT, Remote};
use crate::control_auth::ControlStream;
use crate::jsonrpc::read_line_capped;

/// How often a call that can be given up asks its caller.
const POLL: Duration = Duration::from_millis(100);
/// The pause between attempts to write to a connection whose buffers are full.
const WRITE_PAUSE: Duration = Duration::from_millis(5);

/// Why a call ended without a result, by what the app may have done with it. The text (`Display`)
/// is the message [`Remote::call`] gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallError {
    /// The app ran nothing of it, and never will: it was not sent (the app is not reachable, or
    /// the caller gave it up in the queue), or the app refused the line.
    NothingRan { given_up: bool, why: String },
    /// It went out, at least in part, and no answer came: the app may have run it, or may still.
    /// Look at the app's state before trying again; the bridge never sends it twice.
    MayHaveRun { given_up: bool, why: String },
    /// The app ran it and answered with this error.
    Answered(String),
}

impl CallError {
    /// The caller gave the call up, as opposed to a failure.
    pub fn given_up(&self) -> bool {
        matches!(self, Self::NothingRan { given_up: true, .. } | Self::MayHaveRun { given_up: true, .. })
    }
}

impl fmt::Display for CallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NothingRan { why, .. } | Self::MayHaveRun { why, .. } | Self::Answered(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for CallError {}

/// Whether the caller still waits: forever, or until its callback says otherwise (once it did, it
/// is not asked again).
pub(crate) struct Patience<'a> {
    cancelled: Option<&'a mut dyn FnMut() -> bool>,
    gave_up: bool,
}

impl<'a> Patience<'a> {
    /// A caller that cannot give up.
    pub(crate) fn endless() -> Self {
        Self { cancelled: None, gave_up: false }
    }

    fn until(cancelled: &'a mut dyn FnMut() -> bool) -> Self {
        Self { cancelled: Some(cancelled), gave_up: false }
    }

    /// Ask the caller.
    pub(crate) fn over(&mut self) -> bool {
        if !self.gave_up
            && let Some(cancelled) = &mut self.cancelled
        {
            self.gave_up = cancelled();
        }
        self.gave_up
    }

    /// How long one wait may last before the caller is asked again, with `left` at most.
    pub(crate) fn slice(&self, left: Duration) -> Duration {
        if self.cancelled.is_some() { left.min(POLL) } else { left }
    }

    fn can_end(&self) -> bool {
        self.cancelled.is_some()
    }
}

/// The error of a wait its caller gave up; [`Patience`] is what tells it from a failure.
pub(crate) fn gave_up() -> std::io::Error {
    std::io::Error::other("given up by the caller")
}

/// The connection's reader, asking the caller while nothing arrives.
struct Asking<'a, 'b> {
    reader: &'a mut BufReader<ControlStream>,
    patience: &'a mut Patience<'b>,
}

impl BufRead for Asking<'_, '_> {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        if self.patience.can_end() && self.reader.buffer().is_empty() {
            wait_for_bytes(self.reader.get_ref(), self.patience)?;
        }
        self.reader.fill_buf()
    }

    fn consume(&mut self, n: usize) {
        self.reader.consume(n);
    }
}

impl Read for Asking<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.fill_buf()?.read(buf)?;
        self.consume(n);
        Ok(n)
    }
}

/// Wait until `stream` has something to read (or its end), for [`REPLY_TIMEOUT`] at most. It only
/// peeks: a wait that runs out never takes a byte.
fn wait_for_bytes(stream: &ControlStream, patience: &mut Patience) -> std::io::Result<()> {
    let started = Instant::now();
    stream.set_read_timeout(Some(POLL))?;
    let outcome = loop {
        match stream.peek(&mut [0]) {
            Ok(_) => break Ok(()),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                if patience.over() {
                    break Err(gave_up());
                }
                if started.elapsed() >= REPLY_TIMEOUT {
                    break Err(e);
                }
            }
            Err(e) => break Err(e),
        }
    };
    stream.set_read_timeout(Some(REPLY_TIMEOUT))?;
    outcome
}

/// Write `line`, asking the caller while the app takes nothing. The error comes with whether any of
/// it went out.
fn send(stream: &mut ControlStream, line: &[u8], patience: &mut Patience) -> Result<(), (std::io::Error, bool)> {
    if !patience.can_end() {
        // How much of it went out is not known.
        return stream.write_all(line).map_err(|e| (e, true));
    }
    stream.set_nonblocking(true).map_err(|e| (e, false))?;
    let mut sent = 0;
    while sent < line.len() {
        let failed = match stream.write(&line[sent..]) {
            Ok(0) => ErrorKind::WriteZero.into(),
            Ok(n) => {
                sent += n;
                continue;
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                if !patience.over() {
                    std::thread::sleep(WRITE_PAUSE);
                    continue;
                }
                gave_up()
            }
            Err(e) => e,
        };
        return Err((failed, sent > 0));
    }
    stream.set_nonblocking(false).map_err(|e| (e, true))
}

impl Remote {
    /// Call one control method. `Ok` carries the `result`, `Err` the error message (with whether the
    /// operation may have completed, when the connection failed mid-call).
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.run(method, params, &mut Patience::endless()).map_err(|e| e.to_string())
    }

    /// [`Remote::call`], which the caller can give up: `cancelled` is asked on this thread, before
    /// anything is sent and then about every 100 ms, and once it says true the call returns. The
    /// error tells what is known of the call ([`CallError`]): given up in the queue
    /// ([`CallError::NothingRan`]: nothing was sent, nor will be), or after it was sent
    /// ([`CallError::MayHaveRun`]: the app cannot be stopped from here).
    ///
    /// The queue is the wait for the reply the app still owes to a call given up before: this one is
    /// sent only after that reply came (or its connection ended, or 90 s went by), as it would be
    /// by a caller that had waited. Nothing is ever sent twice.
    ///
    /// Only the attempt to connect (800 ms for each address) is not interrupted.
    pub fn call_cancellable(&mut self, method: &str, params: Value, mut cancelled: impl FnMut() -> bool) -> Result<Value, CallError> {
        self.run(method, params, &mut Patience::until(&mut cancelled))
    }

    fn run(&mut self, method: &str, params: Value, patience: &mut Patience) -> Result<Value, CallError> {
        let queued = self.owed;
        if patience.over() || !self.settle(patience) {
            let when = if queued { "while it waited for an earlier call" } else { "before it was sent" };
            return Err(self.unsent(method, when));
        }
        if let Err(e) = self.prepare_connection(patience) {
            self.conn = None;
            if patience.gave_up {
                return Err(self.unsent(method, "before it was sent"));
            }
            let why = format!("the app at {} is not reachable: {e}; `{method}`: nothing was sent", self.addr);
            return Err(CallError::NothingRan { given_up: false, why });
        }
        let id = self.next_id;
        self.next_id += 1;
        let mut line = json!({"id": id, "method": method, "params": params}).to_string();
        line.push('\n');
        let Some((_, writer)) = self.conn.as_mut() else {
            // Never: it was just prepared.
            return Err(CallError::NothingRan { given_up: false, why: format!("not connected to the app at {}: nothing was sent", self.addr) });
        };
        if let Err((e, went_out)) = send(writer, line.as_bytes(), patience) {
            self.conn = None;
            return Err(if !patience.gave_up {
                self.failed(method, &e)
            } else if went_out {
                self.abandoned(method)
            } else {
                self.unsent(method, "before it was sent")
            });
        }
        let mut buf = Vec::new();
        let v: Value = match self.read_reply(&mut buf, patience) {
            Ok(v) => v,
            Err(_) if patience.gave_up => {
                // With part of the reply taken, what follows on this connection is not a reply.
                if buf.is_empty() {
                    self.owed = true
                } else {
                    self.conn = None
                }
                return Err(self.abandoned(method));
            }
            Err(e) => {
                self.conn = None;
                return Err(self.failed(method, &e));
            }
        };
        if v.get("id").is_none() && v.get("ok").and_then(Value::as_bool) == Some(false) {
            // The app's refusals carry no id (too many connections, a line it would not read): it
            // ran nothing and closes the connection, so the next call starts a fresh one.
            self.conn = None;
            let why = v.get("error").and_then(Value::as_str).unwrap_or("unknown error");
            return Err(CallError::NothingRan {
                given_up: false,
                why: format!("the app at {} refused `{method}`: {why}; nothing was run", self.addr),
            });
        }
        if v.get("id") != Some(&json!(id)) {
            // Not the answer to this call: the stream is desynchronised (or the endpoint faulty), so
            // the connection is dropped and the next call starts a fresh one.
            self.conn = None;
            let why = format!(
                "the app at {}: reply id mismatch (expected {id}); connection dropped; operation may have completed; inspect state before retrying",
                self.addr
            );
            return Err(CallError::MayHaveRun { given_up: false, why });
        }
        if v.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(v.get("result").cloned().unwrap_or(Value::Null))
        } else {
            Err(CallError::Answered(v.get("error").and_then(Value::as_str).unwrap_or("unknown error").to_string()))
        }
    }

    /// Read and drop the reply the app still owes to a call given up, if any. False when the caller
    /// gave up meanwhile. A connection that has no such reply to give is dropped: the next one is
    /// fresh, and nothing of the call that waits here was sent on it.
    fn settle(&mut self, patience: &mut Patience) -> bool {
        if !self.owed {
            return true;
        }
        // Nothing was sent since that call, so its id is the last one given.
        let id = self.next_id - 1;
        let mut buf = Vec::new();
        let reply = self.read_reply(&mut buf, patience);
        if patience.gave_up && buf.is_empty() && reply.is_err() {
            return false;
        }
        self.owed = false;
        if !reply.is_ok_and(|v| v.get("id") == Some(&json!(id))) {
            self.conn = None;
        }
        !patience.gave_up
    }

    /// One reply line. `buf` holds what was taken of it, also on an error.
    fn read_reply(&mut self, buf: &mut Vec<u8>, patience: &mut Patience) -> std::io::Result<Value> {
        let Some((reader, _)) = self.conn.as_mut() else {
            return Err(std::io::Error::new(ErrorKind::NotConnected, "not connected to the app"));
        };
        if !read_line_capped(&mut Asking { reader, patience }, buf, MAX_REPLY_BYTES)? {
            return Err(std::io::Error::new(ErrorKind::UnexpectedEof, "control channel closed"));
        }
        if buf.len() > MAX_REPLY_BYTES {
            return Err(std::io::Error::new(ErrorKind::InvalidData, format!("control reply longer than {MAX_REPLY_BYTES} bytes")));
        }
        let reply = std::str::from_utf8(buf).map_err(|e| std::io::Error::new(ErrorKind::InvalidData, e))?;
        serde_json::from_str(reply.trim()).map_err(|e| std::io::Error::new(ErrorKind::InvalidData, format!("bad reply from app: {e}")))
    }

    /// Given up before anything went out.
    fn unsent(&self, method: &str, when: &str) -> CallError {
        CallError::NothingRan { given_up: true, why: format!("the app at {}: `{method}` cancelled {when}: nothing was sent", self.addr) }
    }

    /// Given up once it was sent.
    fn abandoned(&self, method: &str) -> CallError {
        let why = format!(
            "the app at {}: `{method}` failed: cancelled; the app may still finish what it was asked, which can't be stopped from here; operation may have completed; inspect state before retrying",
            self.addr
        );
        CallError::MayHaveRun { given_up: true, why }
    }

    /// The connection failed once the call was sent.
    fn failed(&self, method: &str, e: &std::io::Error) -> CallError {
        let why = format!("the app at {}: `{method}` failed: {e}; operation may have completed; inspect state before retrying", self.addr);
        CallError::MayHaveRun { given_up: false, why }
    }
}

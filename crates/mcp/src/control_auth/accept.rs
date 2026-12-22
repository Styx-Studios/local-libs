//! The accept loop: every connection through the gate, the authenticated ones to the app.

use std::io::{BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::json;

use super::events::{GateEvent, emit};
use super::{BUSY, Gate};

/// The first wait after a failed accept; it doubles while accepts keep failing.
const FIRST_RETRY: Duration = Duration::from_millis(50);
/// The longest wait between failed accepts.
const MAX_RETRY: Duration = Duration::from_secs(5);
/// How long stopping the loop waits to wake it with a connection of its own.
const WAKE_TIMEOUT: Duration = Duration::from_secs(1);

impl Gate {
    /// Serve `listener` for as long as it lives (this call does not return): see
    /// [`Gate::spawn`], which runs the same loop on a thread of its own and can be stopped.
    pub fn accept_loop<F>(&self, listener: TcpListener, serve: F)
    where
        F: Fn(BufReader<TcpStream>, TcpStream) + Send + Sync + 'static,
    {
        self.run(listener, Arc::new(serve), &AtomicBool::new(false));
    }

    /// Serve `listener` on a thread of its own (`control-listener`) until the returned
    /// [`AcceptLoop`] is stopped or dropped. Every connection is [admitted](Gate::admit) and, on a
    /// thread of its own (`control-client`), [handshaken](super::Admitted::handshake); an
    /// authenticated one is handed to `serve`, the app's request loop, on that thread, with its
    /// place among the authenticated connections held until `serve` returns (or panics). `serve`
    /// reads the requests through the reader (it may already hold one the client sent with its
    /// token) and owns its line limit and its replies; a line it refuses is answered with
    /// [`Gate::refuse_and_close`].
    ///
    /// With [`super::AuthLimits::max_handshakes`] handshakes alive, a new connection is closed on
    /// the accepting thread. A failed accept waits (50 ms, doubling up to 5 s while it keeps
    /// failing). Both, and a connection no thread can be started for (closed), are told to
    /// [`Gate::on_event`].
    pub fn spawn<F>(&self, listener: TcpListener, serve: F) -> std::io::Result<AcceptLoop>
    where
        F: Fn(BufReader<TcpStream>, TcpStream) + Send + Sync + 'static,
    {
        let addr = listener.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let gate = self.clone();
        let flag = Arc::clone(&stop);
        let serve = Arc::new(serve);
        let thread = std::thread::Builder::new().name("control-listener".into()).spawn(move || gate.run(listener, serve, &flag))?;
        Ok(AcceptLoop { addr, stop, thread: Some(thread) })
    }

    fn run<F>(&self, listener: TcpListener, serve: Arc<F>, stop: &AtomicBool)
    where
        F: Fn(BufReader<TcpStream>, TcpStream) + Send + Sync + 'static,
    {
        let mut retry = FIRST_RETRY;
        for stream in listener.incoming() {
            if stop.load(Ordering::Acquire) {
                break;
            }
            let stream = match stream {
                Ok(stream) => {
                    retry = FIRST_RETRY;
                    stream
                }
                Err(error) => {
                    emit(&self.events, GateEvent::AcceptFailed { error, retry_in: retry });
                    std::thread::sleep(retry);
                    retry = retry.saturating_mul(2).min(MAX_RETRY);
                    continue;
                }
            };
            if self.handshakes() >= self.limits.max_handshakes {
                turn_away(stream);
                emit(&self.events, GateEvent::TooManyHandshakes);
                continue;
            }
            let admitted = self.admit(stream);
            let serve = Arc::clone(&serve);
            let spawned = std::thread::Builder::new().name("control-client".into()).spawn(move || {
                // A refused, evicted or busy peer was answered and closed by the handshake.
                if let Ok(conn) = admitted.handshake() {
                    conn.serve(|reader, writer| serve(reader, writer));
                }
            });
            // Without a thread the closure was dropped, and with it the connection (closed), its
            // waiting place and its handshake count.
            if let Err(error) = spawned {
                emit(&self.events, GateEvent::NoThread { error });
            }
        }
        emit(&self.events, GateEvent::Stopped);
    }
}

/// Close a connection on the accepting thread: one `busy` line (a fresh socket's send buffer is
/// empty, so it never waits on the peer), then the close. Best effort: no thread is spent on the
/// peer, which may lose the line to a reset if it had sent something.
fn turn_away(mut stream: TcpStream) {
    let _ = writeln!(stream, "{}", json!({"ok": false, "error": BUSY}));
}

/// The accept loop started by [`Gate::spawn`]. [`AcceptLoop::stop`], or dropping it, ends the loop
/// and closes the listener; connections already admitted or served go on until they end.
#[derive(Debug)]
#[must_use = "dropping it stops the accept loop"]
pub struct AcceptLoop {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl AcceptLoop {
    /// The address the loop listens on.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Stop the loop and wait for its thread: it is woken by a connection of its own, which it
    /// closes unanswered. The error says why it could not be woken (the loop then ends at its
    /// next connection); the thread is not waited for then.
    pub fn stop(mut self) -> std::io::Result<()> {
        self.halt()
    }

    /// Raise the stop flag only, as a stop that has not dialed yet (tests).
    #[cfg(test)]
    pub(crate) fn raise_flag(&self) {
        self.stop.store(true, Ordering::Release);
    }

    /// The loop's thread has ended (tests).
    #[cfg(test)]
    pub(crate) fn finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    fn halt(&mut self) -> std::io::Result<()> {
        self.stop.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else { return Ok(()) };
        TcpStream::connect_timeout(&self.addr, WAKE_TIMEOUT)?;
        thread.join().map_err(|_| std::io::Error::other("the control accept loop panicked"))
    }
}

impl Drop for AcceptLoop {
    fn drop(&mut self) {
        // A destructor cannot report: `stop` is the call that says why the loop could not be
        // woken (it then ends at its next connection).
        let _ = self.halt();
    }
}

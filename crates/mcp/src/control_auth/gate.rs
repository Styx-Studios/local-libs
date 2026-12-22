//! The server side: the gate every connection goes through, and the accept loop around it.
//!
//! The accepting thread hands every new connection to [`Gate::admit`], which takes one of the
//! gate's own places for connections still waiting to authenticate. With every place taken, the
//! connection that has waited longest is let go: it is told [`super::BUSY`] on its own thread and
//! closed, so connections that never send a byte cannot keep the token's owner out (an attacker
//! has to keep opening new ones faster than the owner's handshake, a few milliseconds on loopback).
//! The connection's thread then calls [`Admitted::handshake`] (see `handshake.rs`). Only an
//! [`super::Authenticated`] connection reaches the app, within [`AuthLimits::max_authenticated`].
//!
//! [`Gate::accept_loop`] is that whole loop; the app gives it its own request loop.

use std::collections::VecDeque;
use std::io::BufReader;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use super::handshake::Admitted;
use super::{AuthLimits, Token};

/// The server's half of the handshake, shared by the accepting thread and the connections.
#[derive(Debug, Clone)]
pub struct Gate {
    token: Arc<Token>,
    waiting: Arc<Mutex<Waiting>>,
    authenticated: Arc<AtomicUsize>,
    handshakes: Arc<AtomicUsize>,
    limits: AuthLimits,
}

/// The connections waiting to authenticate, oldest first.
#[derive(Debug, Default)]
struct Waiting {
    next: u64,
    queue: VecDeque<(u64, Arc<AtomicBool>)>,
}

impl Gate {
    /// A gate for `token` with [`AuthLimits::default`].
    pub fn new(token: Token) -> Self {
        Self::with_limits(token, AuthLimits::default())
    }

    pub fn with_limits(token: Token, limits: AuthLimits) -> Self {
        Self {
            token: Arc::new(token),
            waiting: Arc::new(Mutex::new(Waiting::default())),
            authenticated: Arc::new(AtomicUsize::new(0)),
            handshakes: Arc::new(AtomicUsize::new(0)),
            limits: limits.normalized(),
        }
    }

    /// The limits in force (zeros already read as [`AuthLimits`] documents).
    pub fn limits(&self) -> AuthLimits {
        self.limits
    }

    /// Connections waiting to authenticate now.
    pub fn pending(&self) -> usize {
        lock(&self.waiting).queue.len()
    }

    /// Authenticated connections holding a place now ([`AuthLimits::max_authenticated`]).
    pub fn authenticated(&self) -> usize {
        self.authenticated.load(Ordering::Acquire)
    }

    /// Handshakes alive now (waiting, or being answered and closed): see
    /// [`AuthLimits::max_handshakes`].
    pub fn handshakes(&self) -> usize {
        self.handshakes.load(Ordering::Acquire)
    }

    /// Take a place for `stream` among the connections waiting to authenticate. With every place
    /// taken, the connection that has waited longest gives its place up: its handshake ends with
    /// [`super::HandshakeError::Evicted`] after it is told [`super::BUSY`]. Call it on the
    /// accepting thread; it never reads and never waits on a peer.
    pub fn admit(&self, stream: TcpStream) -> Admitted {
        let evicted = Arc::new(AtomicBool::new(false));
        let id = {
            let mut waiting = lock(&self.waiting);
            while waiting.queue.len() >= self.limits.max_pending {
                match waiting.queue.pop_front() {
                    Some((_, oldest)) => oldest.store(true, Ordering::Release),
                    None => break,
                }
            }
            let id = waiting.next;
            waiting.next = waiting.next.wrapping_add(1);
            waiting.queue.push_back((id, Arc::clone(&evicted)));
            id
        };
        let place = Place { waiting: Arc::clone(&self.waiting), id, evicted };
        let live = Live::take(&self.handshakes);
        Admitted::new(stream, place, live, Arc::clone(&self.token), Arc::clone(&self.authenticated), self.limits)
    }

    /// Serve `listener` for as long as it lives (this call does not return while it accepts): every
    /// connection is [admitted](Gate::admit) and, on a thread of its own (`control-client`),
    /// [handshaken](Admitted::handshake); an authenticated one is handed to `serve`, the app's
    /// request loop, on that thread, with its place among the authenticated connections held until
    /// `serve` returns. `serve` reads the requests through the reader (it may already hold one the
    /// client sent with its token) and owns its line limit and its replies; a line it refuses is
    /// answered with [`super::refuse_and_close`].
    ///
    /// A failed accept (out of sockets or handles) waits 50 ms instead of spinning. A connection no
    /// thread can be started for is closed, which its client reads as a busy app.
    pub fn accept_loop<F>(&self, listener: TcpListener, serve: F)
    where
        F: Fn(BufReader<TcpStream>, TcpStream) + Send + Sync + 'static,
    {
        let serve = Arc::new(serve);
        for stream in listener.incoming() {
            let Ok(stream) = stream else {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            };
            let admitted = self.admit(stream);
            let serve = Arc::clone(&serve);
            let spawned = std::thread::Builder::new().name("control-client".into()).spawn(move || {
                // A refused, evicted or busy peer was answered and closed by the handshake.
                if let Ok(conn) = admitted.handshake() {
                    conn.serve(|reader, writer| serve(reader, writer));
                }
            });
            // Without a thread the closure was dropped, and with it the connection (closed) and
            // its waiting place (given back): nothing is left to do for it.
            drop(spawned);
        }
    }

    /// [`Gate::accept_loop`] on a thread of its own (`control-listener`), which lives as long as the
    /// process: the gate it runs is a clone of this one.
    pub fn spawn<F>(&self, listener: TcpListener, serve: F) -> std::io::Result<()>
    where
        F: Fn(BufReader<TcpStream>, TcpStream) + Send + Sync + 'static,
    {
        let gate = self.clone();
        std::thread::Builder::new().name("control-listener".into()).spawn(move || gate.accept_loop(listener, serve)).map(drop)
    }
}

/// The lock of the waiting queue. A thread that panicked while holding it left the queue whole
/// (every change is one push, pop or retain), so a poisoned lock is used as is.
fn lock(waiting: &Mutex<Waiting>) -> std::sync::MutexGuard<'_, Waiting> {
    waiting.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A handshake alive ([`Gate::handshakes`]); dropping it counts it out.
#[derive(Debug)]
pub(crate) struct Live(Arc<AtomicUsize>);

impl Live {
    fn take(count: &Arc<AtomicUsize>) -> Self {
        count.fetch_add(1, Ordering::AcqRel);
        Self(Arc::clone(count))
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// A place among the waiting connections; dropping it gives the place back (unless it was taken
/// away from it already).
#[derive(Debug)]
pub(crate) struct Place {
    waiting: Arc<Mutex<Waiting>>,
    id: u64,
    evicted: Arc<AtomicBool>,
}

impl Place {
    /// A newer connection took this place: the handshake ends, with [`super::BUSY`].
    pub(crate) fn evicted(&self) -> bool {
        self.evicted.load(Ordering::Acquire)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        lock(&self.waiting).queue.retain(|(id, _)| *id != self.id);
    }
}

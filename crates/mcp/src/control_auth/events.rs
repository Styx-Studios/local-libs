//! What the gate tells the app about its connections ([`super::Gate::on_event`]): never a token,
//! never a byte a client sent.

use std::sync::Arc;
use std::time::Duration;

/// Something that happened at the gate, for the app's log or its tests.
#[derive(Debug)]
#[non_exhaustive]
pub enum GateEvent {
    /// The listener failed to accept; the loop waits `retry_in` (doubling up to a few seconds
    /// while it keeps failing) before it tries again.
    AcceptFailed { error: std::io::Error, retry_in: Duration },
    /// No thread could be started for a connection: it was closed (its client sees a busy app).
    NoThread { error: std::io::Error },
    /// [`super::AuthLimits::max_handshakes`] handshakes were alive: a new connection was closed on
    /// the accepting thread.
    TooManyHandshakes,
    /// A connection waiting for its first line gave its place to a newer one.
    LetGo,
    /// A handshake ended.
    Handshake(HandshakeOutcome),
    /// The accept loop stopped (its [`super::AcceptLoop`] was stopped or dropped).
    Stopped,
}

/// How a handshake ended, without the error's details.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum HandshakeOutcome {
    /// The right token, and a place among the authenticated connections.
    Authenticated,
    /// A wrong or missing token, not JSON, another method.
    Refused,
    /// A first line too long.
    TooLong,
    /// No first line in time.
    TimedOut,
    /// The peer closed first.
    Closed,
    /// Its waiting place went to a newer connection.
    Evicted,
    /// The right token with every authenticated place taken.
    Busy,
    /// The socket failed.
    Io(std::io::ErrorKind),
}

/// The app's callback, shared by the gate and its connections.
#[derive(Clone, Default)]
pub(crate) struct Events(pub(crate) Option<Arc<dyn Fn(GateEvent) + Send + Sync>>);

impl std::fmt::Debug for Events {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "Events(app callback)" } else { "Events(none)" })
    }
}

/// Tell the app, if it listens.
pub(crate) fn emit(events: &Events, event: GateEvent) {
    if let Some(f) = &events.0 {
        f(event);
    }
}

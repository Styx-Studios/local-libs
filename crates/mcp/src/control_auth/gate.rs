//! The server side of the handshake.
//!
//! The accepting thread hands every new connection to [`Gate::admit`], which takes one of the
//! gate's own places for connections still waiting to authenticate (or answers [`super::BUSY`]
//! and closes). The connection's thread then calls [`Admitted::handshake`]: it reads the first
//! line within [`AuthLimits::timeout`] and at most [`super::MAX_AUTH_LINE`] bytes, answers it,
//! and gives the place back however it ends. Only an [`Authenticated`] connection reaches the
//! app, so a stranger never takes a place of the app's own connection limit, nor holds a thread
//! past the timeout.

use std::io::BufReader;
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::Token;

/// How the gate treats connections that have not authenticated yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthLimits {
    /// How long a new connection may take to send its first line, in all.
    pub timeout: Duration,
    /// Connections waiting to authenticate at once; past this a new one is answered `busy`.
    pub max_pending: usize,
    /// How long a refused connection is drained, so the peer can read the refusal before the
    /// close.
    pub refused_grace: Duration,
    /// The read timeout an authenticated connection is left with (`None`: no timeout).
    pub idle_timeout: Option<Duration>,
}

impl Default for AuthLimits {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(10),
            max_pending: 16,
            refused_grace: Duration::from_millis(250),
            idle_timeout: Some(Duration::from_secs(600)),
        }
    }
}

/// Why a handshake failed. The peer was answered [`super::REFUSED`] and the connection closed in
/// every case but [`HandshakeError::Io`] (when the answer could not be written).
#[derive(Debug)]
pub enum HandshakeError {
    /// A first line that is not the `auth` request with the right token (wrong, missing, not
    /// JSON, another method).
    Refused,
    /// [`super::MAX_AUTH_LINE`] bytes without a newline.
    TooLong,
    /// No complete first line within [`AuthLimits::timeout`].
    TimedOut,
    /// The peer closed before a complete first line.
    Closed,
    /// The socket failed.
    Io(std::io::Error),
}

/// The server's half of the handshake, shared by the accepting thread and the connections.
#[derive(Debug, Clone)]
pub struct Gate {
    token: Arc<Token>,
    pending: Arc<AtomicUsize>,
    limits: AuthLimits,
}

impl Gate {
    /// A gate for `token` with [`AuthLimits::default`].
    pub fn new(token: Token) -> Self {
        Self::with_limits(token, AuthLimits::default())
    }

    pub fn with_limits(token: Token, limits: AuthLimits) -> Self {
        Self { token: Arc::new(token), pending: Arc::new(AtomicUsize::new(0)), limits }
    }

    /// Connections waiting to authenticate now.
    pub fn pending(&self) -> usize {
        self.pending.load(Ordering::Acquire)
    }

    /// Take a place for `stream` among the connections waiting to authenticate. With every place
    /// taken the peer is answered [`super::BUSY`] (no id) and the connection closed: `None`.
    /// Call it on the accepting thread; it never reads and never waits on the peer.
    pub fn admit(&self, stream: TcpStream) -> Option<Admitted> {
        let _ = stream;
        unimplemented!("red")
    }
}

/// A place among the waiting connections; dropping it gives the place back.
#[derive(Debug)]
struct Place(Arc<AtomicUsize>);

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// A connection that holds a waiting place; [`Admitted::handshake`] it on its own thread.
#[derive(Debug)]
pub struct Admitted {
    stream: TcpStream,
    place: Place,
    token: Arc<Token>,
    limits: AuthLimits,
}

impl Admitted {
    /// Read and answer the first line. `Ok` once the peer sent the right token (it was answered
    /// `{"id":…,"ok":true,"result":{"authenticated":true}}`); `Err` after the refusal was sent and
    /// the connection closed. The waiting place is given back either way.
    pub fn handshake(self) -> Result<Authenticated, HandshakeError> {
        let _ = (&self.stream, &self.place, &self.token, &self.limits);
        unimplemented!("red")
    }
}

/// A connection whose peer sent the right token. Read the requests through its reader: it may
/// already hold a request the peer sent in the same write as the token.
#[derive(Debug)]
pub struct Authenticated {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
}

impl Authenticated {
    /// The buffered reading half and the writing half of the connection.
    pub fn into_parts(self) -> (BufReader<TcpStream>, TcpStream) {
        (self.reader, self.writer)
    }
}

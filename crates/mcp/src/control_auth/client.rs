//! The client side: where the token comes from, and where it may go.

use std::io::BufReader;
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

use super::{ChannelName, Token, TokenDir};

/// Where a client finds the token of the app it connects to.
#[derive(Debug, Clone)]
pub enum TokenSource {
    /// A token the caller already has.
    Fixed(Token),
    /// Looked up at every (re)connection, so a restarted app's new token is found.
    Lookup(Lookup),
}

/// The places a [`TokenSource::Lookup`] reads, the first that has a token winning: the file the
/// user named, the app's environment variable, the file the app wrote for the port.
#[derive(Debug, Clone)]
pub struct Lookup {
    /// The variable's name, for the error message ([`ChannelName::env_var`]).
    pub env_var: String,
    /// The variable's value when the source was made.
    pub env: Option<String>,
    /// A token file the user named (`--control-token-file`).
    pub file: Option<PathBuf>,
    /// The folder of the app's per-port token files.
    pub dir: Option<TokenDir>,
}

impl TokenSource {
    /// The usual places for `name`: `file` if given, the app's environment variable, then the
    /// user's [`TokenDir`] for the port.
    pub fn for_app(name: &ChannelName, file: Option<PathBuf>) -> Self {
        let env_var = name.env_var();
        let env = std::env::var(&env_var).ok();
        Self::Lookup(Lookup { env_var, env, file, dir: TokenDir::for_user(name) })
    }

    /// The token for the app on `port`, or a sentence saying where it was looked for.
    pub fn token_for_port(&self, port: u16) -> Result<Token, String> {
        let _ = port;
        unimplemented!("red")
    }
}

/// The token a client sends and how long the app has to answer it.
#[derive(Debug, Clone)]
pub(crate) struct ClientAuth {
    pub(crate) source: TokenSource,
    pub(crate) handshake_timeout: Duration,
}

/// The first of `addrs` that `attempt` succeeds on. The token is written on every connection, so
/// it only goes to this machine: an address that isn't loopback is skipped without connecting
/// (checked on the resolved address, which also catches a `localhost` that resolves elsewhere).
/// Any failure of `attempt` (the connection or the handshake after it) moves on to the next
/// address; the error of the attempt that got furthest is the one returned.
pub fn connect_first<T>(
    label: &str,
    addrs: impl IntoIterator<Item = SocketAddr>,
    attempt: impl FnMut(&SocketAddr) -> std::io::Result<T>,
) -> std::io::Result<T> {
    let _ = (label, addrs.into_iter().count(), attempt);
    unimplemented!("red")
}

/// Send the `auth` line on a fresh connection and read the app's answer within `timeout`.
pub(crate) fn client_handshake(conn: &mut (BufReader<TcpStream>, TcpStream), token: &Token, timeout: Duration) -> std::io::Result<()> {
    let _ = (conn, token, timeout);
    unimplemented!("red")
}

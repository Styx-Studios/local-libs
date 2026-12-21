//! The client side: where the token comes from, and where it may go.

use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use super::token_file::read_token_file;
use super::{ChannelName, REFUSED, Token, TokenDir, auth_line};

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
        let lookup = match self {
            Self::Fixed(token) => return Ok(token.clone()),
            Self::Lookup(lookup) => lookup,
        };
        if let Some(file) = &lookup.file {
            return read_token_file(file).map_err(|e| format!("no control token in {}: {e}", file.display()));
        }
        if let Some(raw) = lookup.env.as_deref().filter(|v| !v.trim().is_empty()) {
            return Token::parse(raw).map_err(|e| format!("{}: {e}", lookup.env_var));
        }
        let Some(dir) = &lookup.dir else {
            return Err(format!("no control token: set {}", lookup.env_var));
        };
        let path = dir.file_for_port(port);
        read_token_file(&path).map_err(|e| {
            format!("no control token: set {}, or start the app on this machine and user (it writes {}): {e}", lookup.env_var, path.display())
        })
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
    mut attempt: impl FnMut(&SocketAddr) -> std::io::Result<T>,
) -> std::io::Result<T> {
    // Nothing listening is the least an attempt can tell; any other error (the app refused the
    // token, it was busy, it did not answer) got further and wins.
    let shallow = |e: &std::io::Error| matches!(e.kind(), ErrorKind::ConnectionRefused | ErrorKind::AddrNotAvailable);
    let mut tried: Option<std::io::Error> = None;
    let mut skipped = None;
    for sa in addrs {
        if !sa.ip().is_loopback() {
            skipped.get_or_insert_with(|| {
                std::io::Error::new(ErrorKind::PermissionDenied, format!("{label}: the control channel is loopback only, not {}", sa.ip()))
            });
            continue;
        }
        match attempt(&sa) {
            Ok(done) => return Ok(done),
            Err(e) => {
                if tried.as_ref().is_none_or(|t| shallow(t) || !shallow(&e)) {
                    tried = Some(e);
                }
            }
        }
    }
    Err(tried.or(skipped).unwrap_or_else(|| std::io::Error::new(ErrorKind::NotFound, format!("cannot resolve {label}"))))
}

/// Send the `auth` line on a fresh connection and read the app's answer within `timeout`.
///
/// A refused token is [`ErrorKind::PermissionDenied`]. A server with every waiting place taken
/// answers [`super::BUSY`]; one that closes or resets before answering is reported the same way
/// ([`ErrorKind::ResourceBusy`]): the app is busy, or the port is not the app's.
pub(crate) fn client_handshake(conn: &mut (BufReader<TcpStream>, TcpStream), token: &Token, timeout: Duration) -> std::io::Result<()> {
    let (reader, writer) = conn;
    let mut reply = String::new();
    let sent = writer
        .write_all(format!("{}\n", auth_line(0, token)).as_bytes())
        .and_then(|()| writer.flush())
        .and_then(|()| reader.get_ref().set_read_timeout(Some(timeout)))
        .and_then(|()| Read::take(&mut *reader, 64 * 1024).read_line(&mut reply));
    match sent {
        Ok(0) => return Err(busy("closed the connection")),
        Ok(_) => {}
        Err(e) if matches!(e.kind(), ErrorKind::ConnectionAborted | ErrorKind::ConnectionReset | ErrorKind::BrokenPipe) => {
            return Err(busy(&format!("dropped the connection ({e})")));
        }
        Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
            return Err(std::io::Error::new(
                ErrorKind::TimedOut,
                format!("the port took the connection but did not answer the token within {timeout:?} (is it the app's control port?)"),
            ));
        }
        Err(e) => return Err(e),
    }
    let answer = serde_json::from_str::<Value>(reply.trim()).ok();
    if answer.as_ref().and_then(|v| v.get("ok")).and_then(Value::as_bool) == Some(true) {
        return Ok(());
    }
    match answer.as_ref().and_then(|v| v.get("error")).and_then(Value::as_str) {
        Some(REFUSED) => Err(std::io::Error::new(
            ErrorKind::PermissionDenied,
            "the app refused the control token (is the token variable or the app's token file for this port out of date?)",
        )),
        Some(e) if e.starts_with("busy") => Err(std::io::Error::new(ErrorKind::ResourceBusy, format!("the app answered: {e}"))),
        Some(e) => Err(std::io::Error::other(format!("the app did not accept the connection: {e}"))),
        None => Err(std::io::Error::new(ErrorKind::InvalidData, "the answer to the token is not a control reply")),
    }
}

/// The port took the connection and dropped it before answering the token.
fn busy(what: &str) -> std::io::Error {
    std::io::Error::new(
        ErrorKind::ResourceBusy,
        format!("the port {what} before answering the token: the app is busy, or this is not its control port"),
    )
}

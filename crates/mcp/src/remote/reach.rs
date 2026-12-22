//! Where an `mcp` command sends its calls: the app at `--connect`, the app at the default port, or
//! a headless session of its own.

use std::ffi::OsString;
use std::time::Duration;

use super::{DEFAULT_ADDR, Remote, normalize_addr};
use crate::control_auth::{ChannelName, ClientTokenFlags, ConnectError};

/// How long the app at the default port has to answer the token when nobody named the port: long
/// enough for an app on a loaded machine (the gate answers on its own thread), short enough that a
/// port held by something else does not hold the MCP server.
pub const PROBE_HANDSHAKE_TIMEOUT: Duration = Duration::from_millis(1500);

/// Where `mcp` sends its calls.
#[derive(Debug)]
pub enum Target {
    /// A running app, connected and authenticated.
    App(Remote),
    /// No app to drive: run a headless session. `why` is one line for the app's log.
    Headless { why: String },
}

/// Decide where `mcp` sends its calls, for the app `name`, from `--connect` (`connect`, raw: it is
/// normalized here) and the token flags.
pub fn reach_app(name: &ChannelName, connect: Option<&str>, tokens: ClientTokenFlags) -> Result<Target, ConnectError> {
    reach_app_in(name, connect, tokens, DEFAULT_ADDR, |var| std::env::var_os(var))
}

/// [`reach_app`] with the default address and the environment given (tests: a free port, never the
/// process's environment nor the user's folder).
pub(crate) fn reach_app_in(
    name: &ChannelName,
    connect: Option<&str>,
    tokens: ClientTokenFlags,
    default_addr: &str,
    var: impl Fn(&str) -> Option<OsString>,
) -> Result<Target, ConnectError> {
    let chosen = tokens.chosen();
    let source = tokens.source_in(name, &var);
    match connect {
        Some(raw) => {
            let addr = normalize_addr(raw).map_err(ConnectError::Address)?;
            Remote::connect_authenticated(&addr, source).map(Target::App)
        }
        None if chosen => Remote::connect_authenticated(default_addr, source).map(Target::App),
        None => match Remote::connect_authenticated(default_addr, source) {
            Ok(remote) => Ok(Target::App(remote)),
            Err(e) => Ok(Target::Headless { why: e.to_string() }),
        },
    }
}

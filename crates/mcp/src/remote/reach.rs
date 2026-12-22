//! Where an `mcp` command sends its calls: the app at `--connect`, the app at the default port, or
//! a headless session of its own.

use std::ffi::OsString;
use std::time::Duration;

use super::{DEFAULT_ADDR, Remote, normalize_addr};
use crate::control_auth::{ChannelName, ClientTokenFlags, ConnectError, Lookup, TokenSource, parse_env_value};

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
/// normalized here) and the token flags ([`ClientTokenFlags::take`]).
///
/// - `--connect ADDR`: the app there must answer; the token is the one given, else the named
///   file, else the app's variable, else the app's file for that port.
/// - No `--connect` but a token flag: the same, at [`DEFAULT_ADDR`].
/// - Neither: the app at [`DEFAULT_ADDR`] if one of this app's runs wrote its token file for that
///   port; the app's variable is never sent there (the port is the whole suite's default, and
///   another app may be listening), and the app has [`PROBE_HANDSHAKE_TIMEOUT`] to answer. Only
///   when there is no such file, or nothing listens there, is the answer [`Target::Headless`]; a
///   refused token, a busy app, a port that does not answer, an unreadable file or an invalid
///   variable is an error.
///
/// Refusing a token flag with `--headless` or the automation roots is the app's
/// ([`ClientTokenFlags::refuse_if_chosen`]). An error the app shows with a hint to start the app
/// only when [`ConnectError::nobody_listening`].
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
    reach_app_probing(name, connect, tokens, default_addr, PROBE_HANDSHAKE_TIMEOUT, var)
}

/// [`reach_app_in`] with the probe's timeout given (tests: a short one).
pub(crate) fn reach_app_probing(
    name: &ChannelName,
    connect: Option<&str>,
    tokens: ClientTokenFlags,
    default_addr: &str,
    probe: Duration,
    var: impl Fn(&str) -> Option<OsString>,
) -> Result<Target, ConnectError> {
    if let Some(raw) = connect {
        let addr = normalize_addr(raw).map_err(ConnectError::Address)?;
        return Remote::connect_authenticated(&addr, tokens.source_in(name, &var)).map(Target::App);
    }
    if tokens.chosen() {
        return Remote::connect_authenticated(default_addr, tokens.source_in(name, &var)).map(Target::App);
    }
    // An invalid variable is the user's mistake, whatever the branch: said, not ignored.
    let env_var = name.env_var();
    let env_set = parse_env_value(&env_var, var(&env_var)).map_err(ConnectError::BadToken)?.is_some();
    let source = TokenSource::Lookup(Lookup::port_files_in(name, cfg!(windows), &var));
    let mut remote = Remote::lazy_authenticated(default_addr, source).with_handshake_timeout(probe);
    match remote.reconnect() {
        Ok(()) => Ok(Target::App(remote)),
        Err(e @ (ConnectError::NoToken(_) | ConnectError::NotListening(_))) => {
            let note = if env_set { format!("; {env_var} is only sent to a port given with --connect") } else { String::new() };
            Ok(Target::Headless { why: format!("no app of this kind at {default_addr}: {e}{note}") })
        }
        Err(e) => Err(e),
    }
}

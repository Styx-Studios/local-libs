//! The server's token and the per-port file clients read it from.

use std::ffi::OsString;
use std::net::TcpListener;
use std::path::{Path, PathBuf};

use super::{ChannelName, Token};

/// The folder an app's token files live in, readable by the user only: `$XDG_RUNTIME_DIR/<app>`,
/// else `~/.cache/<app>` (made 0700); on Windows `%USERPROFILE%\.<app>`, inside the profile that
/// only the user (and administrators) can read. Each file is `control-<port>.token`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenDir(PathBuf);

impl TokenDir {
    /// The user's folder for `name`, or `None` when the environment names no home.
    pub fn for_user(name: &ChannelName) -> Option<Self> {
        Self::for_user_in(name, cfg!(windows), |var| std::env::var_os(var))
    }

    /// [`TokenDir::for_user`] with the environment read through `var`, as on Windows when `windows`.
    pub(crate) fn for_user_in(name: &ChannelName, windows: bool, var: impl Fn(&str) -> Option<OsString>) -> Option<Self> {
        let _ = (name, windows, var);
        unimplemented!("red")
    }

    /// A folder of the caller's choosing (a test's temporary folder, an app's own data folder).
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// The file for `port`: `control-<port>.token`.
    pub fn file_for_port(&self, port: u16) -> PathBuf {
        self.0.join(format!("control-{port}.token"))
    }

    /// Write `token` to the file of the port `listener` is bound to (never the port that was
    /// asked for, which may be 0). Returns the file.
    ///
    /// The folder is created private (0700 on Unix); a leftover file is replaced by a new one
    /// readable by the user only (0600), never reused. A folder or leftover that is a link is
    /// refused, and nothing is written.
    pub fn write_for(&self, listener: &TcpListener, token: &Token) -> std::io::Result<PathBuf> {
        let _ = (listener, token);
        unimplemented!("red")
    }

    /// The token the app wrote for `port`. A file that is a link is refused.
    pub fn read_port(&self, port: u16) -> std::io::Result<Token> {
        let _ = port;
        unimplemented!("red")
    }
}

/// The token a control server requires, and the file it was written to, if any.
#[derive(Debug)]
pub struct ServerToken {
    token: Token,
    file: Option<PathBuf>,
}

impl ServerToken {
    /// The token for the server on `listener`: `flag` (from [`super::take_token_flag`]) if given,
    /// else the app's environment variable ([`ChannelName::env_var`]), else a generated one written
    /// to the user's [`TokenDir`] under the listener's real port. A chosen token writes no file.
    /// An environment variable that holds an invalid token is an error, not a fallback.
    pub fn establish(name: &ChannelName, listener: &TcpListener, flag: Option<Token>) -> std::io::Result<Self> {
        let _ = (name, listener, flag);
        unimplemented!("red")
    }

    /// [`ServerToken::establish`] with the chosen token and the folder given: `chosen` is used as
    /// is; with none, a generated token goes to `dir` (no `dir` is an error, so the app never runs
    /// with a token nobody can read).
    pub fn establish_with(listener: &TcpListener, chosen: Option<Token>, dir: Option<&TokenDir>) -> std::io::Result<Self> {
        let _ = (listener, chosen, dir);
        unimplemented!("red")
    }

    pub fn token(&self) -> &Token {
        &self.token
    }

    /// The file the generated token was written to; `None` for a chosen token.
    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    pub fn into_token(self) -> Token {
        self.token
    }
}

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
        let set = |v: &str| var(v).filter(|v| !v.is_empty()).map(PathBuf::from);
        let app = name.as_str();
        let dir = if windows {
            set("USERPROFILE")?.join(format!(".{app}"))
        } else if let Some(run) = set("XDG_RUNTIME_DIR") {
            run.join(app)
        } else {
            set("HOME")?.join(".cache").join(app)
        };
        Some(Self(dir))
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
        use std::io::Write;
        let port = listener.local_addr()?.port();
        if port == 0 {
            return Err(std::io::Error::other("the control listener has no port"));
        }
        refuse_link(&self.0)?;
        std::fs::create_dir_all(&self.0)?;
        if !std::fs::symlink_metadata(&self.0)?.is_dir() {
            return Err(std::io::Error::other(format!("{} is not a folder", self.0.display())));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o700))?;
        }
        let path = self.file_for_port(port);
        // Replace rather than open: a leftover may have looser permissions. A link is refused
        // (removing it would hide a plant; following it would write elsewhere).
        refuse_link(&path)?;
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let mut opts = std::fs::OpenOptions::new();
        // `create_new` fails on anything that appeared at the path since, a link included.
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&path)?;
        file.write_all(token.as_str().as_bytes())?;
        file.write_all(b"\n")?;
        Ok(path)
    }

    /// The token the app wrote for `port`. A file that is a link is refused.
    pub fn read_port(&self, port: u16) -> std::io::Result<Token> {
        read_token_file(&self.file_for_port(port))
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
        let chosen = match flag {
            Some(token) => Some(token),
            None => env_token(name)?,
        };
        Self::establish_with(listener, chosen, TokenDir::for_user(name).as_ref())
    }

    /// [`ServerToken::establish`] with the chosen token and the folder given: `chosen` is used as
    /// is; with none, a generated token goes to `dir` (no `dir` is an error, so the app never runs
    /// with a token nobody can read).
    pub fn establish_with(listener: &TcpListener, chosen: Option<Token>, dir: Option<&TokenDir>) -> std::io::Result<Self> {
        if let Some(token) = chosen {
            return Ok(Self { token, file: None });
        }
        let dir = dir.ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no user folder for the control token"))?;
        let token = Token::generate()?;
        let file = dir.write_for(listener, &token)?;
        Ok(Self { token, file: Some(file) })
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

/// The token in the app's environment variable: `None` when unset or blank, an error when it is
/// set to something that is not a [`Token`].
fn env_token(name: &ChannelName) -> std::io::Result<Option<Token>> {
    let var = name.env_var();
    let Some(raw) = std::env::var_os(&var) else { return Ok(None) };
    let raw = raw.into_string().map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("{var} is not valid text")))?;
    if raw.trim().is_empty() {
        return Ok(None);
    }
    Token::parse(&raw).map(Some).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("{var}: {e}")))
}

/// The token in the file at `path`; a link or a file without a valid token is an error.
pub(crate) fn read_token_file(path: &Path) -> std::io::Result<Token> {
    refuse_link(path)?;
    let text = std::fs::read_to_string(path)?;
    Token::parse(&text).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, format!("{}: {e}", path.display())))
}

/// An error when `path` is a link (a junction on Windows counts); nothing there is fine.
fn refuse_link(path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{} is a link; the control token is never written or read through one", path.display()),
        )),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

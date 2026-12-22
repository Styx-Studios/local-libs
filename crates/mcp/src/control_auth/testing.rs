//! For an app's own tests of its control channel (feature `testing`, in the app's
//! `[dev-dependencies]`): a temporary token folder that goes when dropped, and a child process kept
//! off the user's profile and variable.
//!
//! [`TokenDir::for_user`] reads `USERPROFILE`/`HOME`/`XDG_RUNTIME_DIR` and [`Lookup::for_app`] the
//! machine's `<APP>_CONTROL_TOKEN`: a test that used them would write into the user's real folder
//! and send the user's real token. Nothing here touches either.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{ChannelName, Lookup, ServerToken, Token, TokenDir, TokenSource};

/// A fresh temporary folder for one test's token files, removed with what is in it when dropped.
#[derive(Debug)]
pub struct TestTokenDir {
    root: PathBuf,
}

impl TestTokenDir {
    /// A new, empty folder under the system's temporary folder; `tag` goes into its name.
    pub fn new(tag: &str) -> std::io::Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
        let tag: String = tag.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
        let root = std::env::temp_dir().join(format!("craft-mcp-test-{tag}-{}-{n}-{nanos}", std::process::id()));
        std::fs::create_dir(&root)?;
        Ok(Self { root })
    }

    /// The folder itself (for the test's other files).
    pub fn path(&self) -> &Path {
        &self.root
    }

    /// The token folder of a server in this process ([`ServerToken::establish_with`]).
    pub fn tokens(&self) -> TokenDir {
        TokenDir::at(self.root.join("tokens"))
    }

    /// The server's token for `listener` in [`TestTokenDir::tokens`]: `chosen`, else a generated
    /// one written there.
    pub fn establish(&self, listener: &std::net::TcpListener, chosen: Option<Token>) -> std::io::Result<ServerToken> {
        ServerToken::establish_with(listener, chosen, Some(&self.tokens()))
    }

    /// A client's lookup of the files in `dir` only ([`Lookup::files_only`]): never the variable.
    pub fn lookup(name: &ChannelName, dir: TokenDir) -> TokenSource {
        TokenSource::Lookup(Lookup::files_only(name, Some(dir)))
    }

    /// Run `command` (the app's own binary) with its user folders under this folder: `USERPROFILE`,
    /// `HOME` and `XDG_RUNTIME_DIR` point here and `<APP>_CONTROL_TOKEN` is removed. The app's
    /// generated token then lands in [`TestTokenDir::child_tokens`]. Other folders the app reads
    /// (its settings) are the app's to isolate.
    pub fn isolate<'a>(&self, command: &'a mut Command, name: &ChannelName) -> &'a mut Command {
        command
            .env("USERPROFILE", self.root.join("home"))
            .env("HOME", self.root.join("home"))
            .env("XDG_RUNTIME_DIR", self.root.join("run"))
            .env_remove(name.env_var())
    }

    /// Where an app started through [`TestTokenDir::isolate`] writes its token files.
    pub fn child_tokens(&self, name: &ChannelName) -> TokenDir {
        let home = self.root.join("home");
        let run = self.root.join("run");
        let var = |v: &str| match v {
            "USERPROFILE" | "HOME" => Some(home.clone().into_os_string()),
            "XDG_RUNTIME_DIR" => Some(run.clone().into_os_string()),
            _ => None,
        };
        // Always some: both variables are set above.
        TokenDir::for_user_in(name, cfg!(windows), var).unwrap_or_else(|| TokenDir::at(home.join(format!(".{}", name.as_str()))))
    }
}

impl Drop for TestTokenDir {
    fn drop(&mut self) {
        // Best effort: a folder a test could not remove is left in the temporary folder.
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

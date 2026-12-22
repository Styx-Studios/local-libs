//! The client's policy: `mcp` with and without `--connect`, the token flags, and errors a caller
//! can tell apart. The "default port" here is a free port of the test's; the environment is the
//! test's own, never the process's.

use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::net::{SocketAddr, TcpListener};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use super::super::{AuthLimits, ChannelName, ClientTokenFlags, ConnectError, Lookup, Token, TokenDir, TokenSource};
use super::gate::serve_on;
use super::{TempDir, test_token};
use crate::remote::{Remote, Target, reach_app_in};

fn name() -> ChannelName {
    ChannelName::new("localtest").unwrap()
}

type Env = Vec<(&'static str, OsString)>;

fn env(pairs: Env) -> impl Fn(&str) -> Option<OsString> {
    move |name: &str| pairs.iter().find(|(k, _)| *k == name).map(|(_, v)| v.clone())
}

/// A user whose profile is `tmp` (no `XDG_RUNTIME_DIR`), with these other variables.
fn user(tmp: &TempDir, more: Env) -> Env {
    let mut vars: Env = vec![("USERPROFILE", tmp.path().into()), ("HOME", tmp.path().into())];
    vars.extend(more);
    vars
}

/// The folder that user's app writes its token files to.
fn user_dir(tmp: &TempDir) -> TokenDir {
    TokenDir::for_user_in(&name(), cfg!(windows), env(user(tmp, vec![]))).unwrap()
}

/// Write `token` as the app's file for `port` in that user's folder.
fn file_for(tmp: &TempDir, port: u16, token: &Token) {
    let dir = user_dir(tmp);
    std::fs::create_dir_all(dir.path()).unwrap();
    std::fs::write(dir.file_for_port(port), token.as_str()).unwrap();
}

/// An address where nothing listens (bound, then let go).
fn nothing_at() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap()
}

fn flags(args: &[&str]) -> ClientTokenFlags {
    ClientTokenFlags::take(args.iter().map(|s| (*s).to_string()).collect()).unwrap().0
}

fn headless(target: Result<Target, ConnectError>) -> String {
    match target {
        Ok(Target::Headless { why }) => why,
        Ok(Target::App(remote)) => panic!("connected to {}", remote.addr()),
        Err(e) => panic!("an error, not a headless session: {e:?}"),
    }
}

fn error(target: Result<Target, ConnectError>) -> ConnectError {
    match target {
        Ok(Target::Headless { why }) => panic!("a headless session, not an error: {why}"),
        Ok(Target::App(remote)) => panic!("connected to {}", remote.addr()),
        Err(e) => e,
    }
}

/// A listener at a port of its own that answers nothing: each first line it gets is sent to the
/// receiver, and the connection is held for `hold` before it is dropped.
fn silent_listener(hold: Duration) -> (SocketAddr, std::sync::mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap();
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            let tx = tx.clone();
            std::thread::spawn(move || {
                let mut line = String::new();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                if reader.read_line(&mut line).is_ok_and(|n| n > 0) {
                    let _ = tx.send(line);
                }
                std::thread::sleep(hold);
                drop(stream);
            });
        }
    });
    (at, rx)
}

#[test]
fn without_connect_nothing_listening_and_no_token_file_is_headless() {
    let tmp = TempDir::new("reach-none");
    let why = headless(reach_app_in(&name(), None, flags(&[]), &nothing_at().to_string(), env(user(&tmp, vec![]))));
    assert!(!why.is_empty());
}

#[test]
fn without_connect_a_token_file_left_behind_and_nothing_listening_is_headless() {
    let tmp = TempDir::new("reach-stale");
    let at = nothing_at();
    file_for(&tmp, at.port(), &test_token());
    headless(reach_app_in(&name(), None, flags(&[]), &at.to_string(), env(user(&tmp, vec![]))));
}

#[test]
fn without_connect_a_refused_token_is_an_error_not_a_headless_session() {
    let tmp = TempDir::new("reach-refused");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let (at, _gate, _outcomes) = serve_on(listener, test_token(), AuthLimits::default());
    file_for(&tmp, at.port(), &test_token());
    let e = error(reach_app_in(&name(), None, flags(&[]), &at.to_string(), env(user(&tmp, vec![]))));
    assert!(matches!(e, ConnectError::Refused), "{e:?}");
}

#[test]
fn without_connect_an_invalid_variable_is_an_error() {
    let tmp = TempDir::new("reach-bad-env");
    let vars = user(&tmp, vec![("LOCALTEST_CONTROL_TOKEN", "short".into())]);
    let e = error(reach_app_in(&name(), None, flags(&[]), &nothing_at().to_string(), env(vars)));
    assert!(matches!(e, ConnectError::BadToken(_)), "{e:?}");
    let shown = e.to_string();
    assert!(shown.contains("LOCALTEST_CONTROL_TOKEN") && !shown.contains("short"), "{shown}");
}

/// The default port is the whole suite's: whoever listens there may be another app, which must
/// never get this app's variable.
#[test]
fn without_connect_the_variable_never_goes_to_the_default_port() {
    let tmp = TempDir::new("reach-env");
    let (at, lines) = silent_listener(Duration::ZERO);
    let secret = test_token();
    let vars = user(&tmp, vec![("LOCALTEST_CONTROL_TOKEN", secret.as_str().into())]);
    let why = headless(reach_app_in(&name(), None, flags(&[]), &at.to_string(), env(vars)));
    assert!(why.contains("LOCALTEST_CONTROL_TOKEN") && why.contains("--connect") && !why.contains(secret.as_str()), "{why}");
    assert!(lines.recv_timeout(Duration::from_millis(300)).is_err(), "something was sent to the default port");
}

#[test]
fn without_connect_a_port_that_never_answers_is_given_up_quickly() {
    let tmp = TempDir::new("reach-silent");
    let (at, _lines) = silent_listener(Duration::from_secs(4));
    file_for(&tmp, at.port(), &test_token());
    let started = Instant::now();
    let e = error(reach_app_in(&name(), None, flags(&[]), &at.to_string(), env(user(&tmp, vec![]))));
    assert!(matches!(e, ConnectError::TimedOut(_)), "{e:?}");
    assert!(started.elapsed() < Duration::from_millis(2500), "{:?}", started.elapsed());
}

#[test]
fn with_a_chosen_token_and_no_connect_the_app_must_answer() {
    let tmp = TempDir::new("reach-chosen");
    let token = test_token();
    let e = error(reach_app_in(&name(), None, flags(&["--control-token", token.as_str()]), &nothing_at().to_string(), env(user(&tmp, vec![]))));
    assert!(e.nobody_listening(), "{e:?}");
}

#[test]
fn with_connect_nobody_listening_is_told_apart_from_a_refusal() {
    let tmp = TempDir::new("reach-connect");
    let token = test_token();
    let port = nothing_at().port().to_string();
    let e = error(reach_app_in(&name(), Some(&port), flags(&["--control-token", token.as_str()]), "127.0.0.1:1", env(user(&tmp, vec![]))));
    assert!(e.nobody_listening(), "{e:?}");

    let (at, _gate, _outcomes) = serve_on(TcpListener::bind("127.0.0.1:0").unwrap(), test_token(), AuthLimits::default());
    let port = at.port().to_string();
    let e = error(reach_app_in(&name(), Some(&port), flags(&["--control-token", token.as_str()]), "127.0.0.1:1", env(user(&tmp, vec![]))));
    assert!(matches!(e, ConnectError::Refused) && !e.nobody_listening(), "{e:?}");
}

#[test]
fn with_connect_the_variable_is_used_and_reaches_the_app() {
    let tmp = TempDir::new("reach-env-connect");
    let token = test_token();
    let (at, _gate, outcomes) = serve_on(TcpListener::bind("127.0.0.1:0").unwrap(), token.clone(), AuthLimits::default());
    let vars = user(&tmp, vec![("LOCALTEST_CONTROL_TOKEN", token.as_str().into())]);
    let port = at.port().to_string();
    let Ok(Target::App(mut remote)) = reach_app_in(&name(), Some(&port), flags(&[]), "127.0.0.1:1", env(vars)) else {
        panic!("the app at --connect, with the variable's token")
    };
    assert_eq!(remote.call("doc.inspect", serde_json::json!({})).unwrap(), serde_json::json!("doc.inspect"));
    assert_eq!(outcomes.recv_timeout(Duration::from_secs(5)).unwrap(), "ok");
}

#[test]
fn no_token_to_find_and_a_token_that_cannot_be_used_are_told_apart() {
    let tmp = TempDir::new("reach-kinds");
    let at = nothing_at().to_string();
    let empty = TokenSource::Lookup(Lookup::files_only(&name(), Some(TokenDir::at(tmp.path().join("none")))));
    assert!(matches!(Remote::connect_authenticated(&at, empty).unwrap_err(), ConnectError::NoToken(_)));

    let missing = TokenSource::Lookup(Lookup::files_only(&name(), None).with_file(Some(tmp.path().join("named.token"))));
    assert!(matches!(Remote::connect_authenticated(&at, missing).unwrap_err(), ConnectError::BadToken(_)));

    let dir = TokenDir::at(tmp.path().join("bad"));
    std::fs::create_dir_all(dir.path()).unwrap();
    let port = nothing_at().port();
    std::fs::write(dir.file_for_port(port), "short").unwrap();
    let bad = TokenSource::Lookup(Lookup::files_only(&name(), Some(dir)));
    assert!(matches!(Remote::connect_authenticated(&format!("127.0.0.1:{port}"), bad).unwrap_err(), ConnectError::BadToken(_)));
}

/// On Linux the server writes to `$XDG_RUNTIME_DIR/<app>` when its environment has it, else to
/// `~/.cache/<app>`; a client started from another environment (a service, `sudo -u`, an IDE) may
/// see the other. It looks in both, in the server's order.
#[test]
fn a_client_finds_the_file_in_either_unix_folder() {
    let tmp = TempDir::new("reach-xdg");
    let run = tmp.path().join("run");
    let home = tmp.path().join("home");
    let vars: Env = vec![("XDG_RUNTIME_DIR", run.clone().into()), ("HOME", home.clone().into())];
    for (folder, port) in [(home.join(".cache").join("localtest"), 5), (run.join("localtest"), 6)] {
        let token = test_token();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(TokenDir::at(&folder).file_for_port(port), token.as_str()).unwrap();
        let lookup = TokenSource::Lookup(Lookup::for_app_in(&name(), false, env(vars.clone())));
        assert_eq!(lookup.find_token(port).unwrap(), token, "{}", folder.display());
        let port_files = TokenSource::Lookup(Lookup::port_files_in(&name(), false, env(vars.clone())));
        assert_eq!(port_files.find_token(port).unwrap(), token, "{}", folder.display());
    }
    let e = TokenSource::Lookup(Lookup::port_files_in(&name(), false, env(vars))).find_token(7).unwrap_err();
    let shown = e.to_string();
    assert!(matches!(e, ConnectError::NoToken(_)), "{e:?}");
    assert!(shown.contains(&run.join("localtest").display().to_string()), "{shown}");
}

#[test]
fn the_client_token_flags_are_strict() {
    let token = "a-token-the-user-chose-0123456789";
    let take = |v: &[&str]| ClientTokenFlags::take(v.iter().map(|s| (*s).to_string()).collect());
    let err = |v: &[&str]| take(v).err().expect("refused");
    assert!(err(&["--control-token", token, "--control-token-file", "t"]).contains("either"));
    assert!(err(&["--control-token-file"]).contains("needs a file"));
    assert!(err(&["--control-token-file", "--headless"]).contains("needs a file"));
    assert!(err(&["--control-token-file="]).contains("needs a file"));
    assert!(err(&["--control-token-file=a", "--control-token-file=b"]).contains("twice"));
    let short = err(&["--control-token", "short"]);
    assert!(short.contains("--control-token") && !short.contains("short"), "{short}");

    let (got, rest) = take(&["--connect", "7", "--control-token-file=t", "--", "--control-token-file", "x"]).unwrap();
    assert!(got.chosen());
    assert_eq!(rest, ["--connect", "7", "--", "--control-token-file", "x"]);
    let e = got.refuse_if_chosen("a headless session has no control channel").unwrap_err();
    assert!(e.contains("--connect") && e.contains("headless"), "{e}");

    let (none, rest) = take(&["--headless"]).unwrap();
    assert!(!none.chosen() && none.refuse_if_chosen("x").is_ok());
    assert_eq!(rest, ["--headless"]);
    let (given, _) = take(&["--control-token", token]).unwrap();
    assert!(matches!(given.source(&name()), TokenSource::Fixed(t) if t.as_str() == token));
    let shown = format!("{:?}", take(&["--control-token", token]).unwrap().0);
    assert!(!shown.contains(token), "{shown}");
}

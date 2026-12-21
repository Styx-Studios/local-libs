//! The client: where the token comes from, where it may go, and the whole round trip.

use std::cell::Cell;
use std::io::ErrorKind;
use std::net::{SocketAddr, TcpListener};
use std::path::PathBuf;

use serde_json::json;

use super::super::{AuthLimits, Lookup, ServerToken, TokenDir, TokenSource, connect_first};
use super::gate::{serve, serve_on};
use super::{TempDir, test_token};
use crate::remote::Remote;

fn addr(s: &str) -> SocketAddr {
    s.parse().unwrap()
}

#[test]
fn the_token_is_never_sent_to_an_address_that_is_not_loopback() {
    let tries = Cell::new(0);
    let e = connect_first("example:7979", [addr("192.0.2.1:7979"), addr("[2001:db8::1]:7979")], |_| {
        tries.set(tries.get() + 1);
        Ok(())
    })
    .unwrap_err();
    assert_eq!(tries.get(), 0, "no connection attempted");
    assert_eq!(e.kind(), ErrorKind::PermissionDenied);
    assert!(e.to_string().contains("loopback only"), "{e}");
}

#[test]
fn a_failed_handshake_moves_on_to_the_next_address() {
    let tried = std::cell::RefCell::new(Vec::new());
    let got = connect_first("localhost:7979", [addr("[::1]:7979"), addr("127.0.0.1:7979")], |sa| {
        tried.borrow_mut().push(*sa);
        if sa.is_ipv6() { Err(std::io::Error::new(ErrorKind::PermissionDenied, "the app refused the control token")) } else { Ok(sa.port()) }
    })
    .unwrap();
    assert_eq!(got, 7979);
    assert_eq!(tried.borrow().len(), 2);
}

#[test]
fn the_error_of_the_attempt_that_got_furthest_is_kept() {
    let refused = |sa: &SocketAddr| -> std::io::Result<()> {
        if sa.is_ipv6() {
            Err(std::io::Error::new(ErrorKind::ConnectionRefused, "nothing listening"))
        } else {
            Err(std::io::Error::new(ErrorKind::PermissionDenied, "the app refused the control token"))
        }
    };
    for order in [[addr("[::1]:1"), addr("127.0.0.1:1")], [addr("127.0.0.1:1"), addr("[::1]:1")]] {
        assert_eq!(connect_first("localhost:1", order, refused).unwrap_err().kind(), ErrorKind::PermissionDenied);
    }
}

fn lookup(env: Option<&str>, file: Option<PathBuf>, dir: Option<TokenDir>) -> TokenSource {
    TokenSource::Lookup(Lookup { env_var: "LOCALTEST_CONTROL_TOKEN".into(), env: env.map(str::to_string), file, dir })
}

#[test]
fn the_named_file_wins_then_the_variable_then_the_file_of_the_port() {
    let tmp = TempDir::new("lookup");
    let dir = TokenDir::at(tmp.path());
    let (named, from_env, by_port) = (test_token(), test_token(), test_token());
    let named_file = tmp.path().join("chosen.token");
    std::fs::write(&named_file, named.as_str()).unwrap();
    std::fs::write(dir.file_for_port(41), by_port.as_str()).unwrap();

    assert_eq!(lookup(Some(from_env.as_str()), Some(named_file), Some(dir.clone())).token_for_port(41).unwrap(), named);
    assert_eq!(lookup(Some(from_env.as_str()), None, Some(dir.clone())).token_for_port(41).unwrap(), from_env);
    assert_eq!(lookup(Some("  "), None, Some(dir.clone())).token_for_port(41).unwrap(), by_port);
    let e = lookup(None, None, Some(dir)).token_for_port(42).unwrap_err();
    assert!(e.contains("LOCALTEST_CONTROL_TOKEN") && e.contains("control-42.token"), "{e}");
}

#[test]
fn a_bad_token_in_the_variable_is_an_error_not_a_fallback() {
    let tmp = TempDir::new("bad-env");
    let dir = TokenDir::at(tmp.path());
    std::fs::write(dir.file_for_port(41), test_token().as_str()).unwrap();
    assert!(lookup(Some("short"), None, Some(dir)).token_for_port(41).is_err());
}

#[test]
fn a_client_finds_the_token_by_the_real_port_and_calls_the_app() {
    let tmp = TempDir::new("e2e");
    let dir = TokenDir::at(tmp.path().join("localtest"));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let server = ServerToken::establish_with(&listener, None, Some(&dir)).unwrap();
    let (at, _gate, outcomes) = serve_on(listener, server.into_token(), AuthLimits::default());

    let mut remote = Remote::lazy_authenticated(&at.to_string(), lookup(None, None, Some(dir)));
    assert_eq!(remote.call("doc.inspect", json!({})).unwrap(), json!("doc.inspect"));
    assert_eq!(remote.call("doc.save", json!({})).unwrap(), json!("doc.save"));
    assert_eq!(outcomes.try_iter().collect::<Vec<_>>(), vec!["ok"], "one connection, authenticated once");
}

#[test]
fn a_client_with_the_wrong_token_is_told_so_and_runs_nothing() {
    let (at, _gate, _outcomes) = serve(test_token(), AuthLimits::default());
    let mut remote = Remote::lazy_authenticated(&at.to_string(), TokenSource::Fixed(test_token()));
    let e = remote.call("doc.save", json!({})).unwrap_err();
    assert!(e.contains("refused the control token") && e.contains("nothing was sent"), "{e}");
}

#[test]
fn a_client_with_no_token_to_find_sends_nothing() {
    let tmp = TempDir::new("none");
    let (at, _gate, outcomes) = serve(test_token(), AuthLimits::default());
    let mut remote = Remote::lazy_authenticated(&at.to_string(), lookup(None, None, Some(TokenDir::at(tmp.path()))));
    let e = remote.call("doc.save", json!({})).unwrap_err();
    assert!(e.contains("no control token") && e.contains("nothing was sent"), "{e}");
    assert!(outcomes.try_recv().is_err(), "never connected");
}

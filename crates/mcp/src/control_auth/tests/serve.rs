//! The server's accept loop: the authenticated places, the refusals a client can still read, and
//! silent connections that must not keep the token's owner out.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::{AuthLimits, BUSY_CONNECTIONS, ConnectError, Gate, Token, TokenSource, auth_line, refuse_and_close};
use super::test_token;
use crate::remote::Remote;

const PATIENCE: Duration = Duration::from_secs(5);

/// The app's side: `gate.accept_loop` on a free port, every request answered with its method; a
/// request `"refuse"` is refused by the app (`refuse_and_close`).
pub(super) fn app(token: Token, limits: AuthLimits) -> (SocketAddr, Gate) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap();
    let gate = Gate::with_limits(token, limits);
    let looping = gate.clone();
    std::thread::spawn(move || {
        looping.accept_loop(listener, |mut reader: BufReader<TcpStream>, mut writer: TcpStream| {
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 0) {
                let req: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
                if req["method"] == "refuse" {
                    refuse_and_close(&mut reader, &mut writer, "request line too long");
                    return;
                }
                if writeln!(writer, "{}", json!({"id": req["id"], "ok": true, "result": req["method"]})).is_err() {
                    return;
                }
                line.clear();
            }
        });
    });
    (at, gate)
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "never: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Everything the server sends on a connection that wrote `first`, read once the server is done
/// with it (a close that resets the connection loses what was waiting to be read).
fn all_after(at: SocketAddr, first: &str) -> Result<String, std::io::Error> {
    let mut s = TcpStream::connect(at)?;
    s.set_read_timeout(Some(PATIENCE))?;
    s.write_all(first.as_bytes())?;
    std::thread::sleep(Duration::from_millis(400));
    let mut all = Vec::new();
    s.read_to_end(&mut all)?;
    Ok(String::from_utf8_lossy(&all).into_owned())
}

/// A request big enough that a close leaving it unread resets the connection.
fn padded(id: u64) -> String {
    json!({"id": id, "method": "file.save", "params": {"pad": "x".repeat(32 << 10)}}).to_string()
}

#[test]
fn past_the_authenticated_places_a_client_is_told_busy_instead_of_authenticated() {
    let token = test_token();
    let (at, gate) = app(token.clone(), AuthLimits { max_authenticated: 1, ..AuthLimits::default() });
    let mut first = Remote::connect_authenticated(&at.to_string(), TokenSource::Fixed(token.clone())).unwrap();
    assert_eq!(first.call("doc.inspect", json!({})).unwrap(), json!("doc.inspect"));
    until("one authenticated connection", || gate.authenticated() == 1);
    for round in 0..6 {
        let text = all_after(at, &format!("{}\n{}\n", auth_line(1, &token), padded(2))).unwrap_or_else(|e| panic!("round {round}: {e}"));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines, [json!({"ok": false, "error": BUSY_CONNECTIONS}).to_string()], "round {round}");

        let mut second = Remote::lazy_authenticated(&at.to_string(), TokenSource::Fixed(token.clone()));
        let e = second.call("doc.save", json!({})).unwrap_err();
        assert!(e.contains("busy") && e.contains("nothing was sent") && !e.contains("may have completed"), "round {round}: {e}");
        let busy = Remote::connect_authenticated(&at.to_string(), TokenSource::Fixed(token.clone())).unwrap_err();
        assert!(matches!(busy, ConnectError::Busy(_)), "round {round}: {busy:?}");
    }
    assert_eq!(gate.authenticated(), 1);
}

#[test]
fn the_place_is_given_back_when_the_app_is_done_with_the_connection() {
    let token = test_token();
    let (at, gate) = app(token.clone(), AuthLimits { max_authenticated: 1, ..AuthLimits::default() });
    let mut first = Remote::connect_authenticated(&at.to_string(), TokenSource::Fixed(token.clone())).unwrap();
    first.call("doc.inspect", json!({})).unwrap();
    drop(first);
    until("the place given back", || gate.authenticated() == 0);
    let mut second = Remote::connect_authenticated(&at.to_string(), TokenSource::Fixed(token)).unwrap();
    assert_eq!(second.call("doc.save", json!({})).unwrap(), json!("doc.save"));
}

#[test]
fn an_app_refusal_after_the_token_is_still_read_by_the_client() {
    let token = test_token();
    let (at, _gate) = app(token.clone(), AuthLimits::default());
    let refuse = json!({"id": 2, "method": "refuse"});
    for round in 0..6 {
        let text = all_after(at, &format!("{}\n{refuse}\n{}\n", auth_line(1, &token), padded(3))).unwrap_or_else(|e| panic!("round {round}: {e}"));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2, "round {round}: {text:?}");
        assert!(lines[0].contains("\"authenticated\":true"), "round {round}: {text:?}");
        assert_eq!(lines[1], json!({"ok": false, "error": "request line too long"}).to_string(), "round {round}");
    }
}

/// The pilot's reset: the server turns a connection away and closes it before the client's token
/// arrives; the token then reaches a closed socket, which resets the connection and, on Windows,
/// throws away the answer the client had not read yet. Whichever of two connections is turned
/// away, both read an answer: one `authenticated`, the other `busy`.
#[test]
fn a_client_turned_away_before_its_token_arrives_still_reads_why() {
    let token = test_token();
    for round in 0..3 {
        let (at, gate) = app(token.clone(), AuthLimits { max_pending: 1, ..AuthLimits::default() });
        let first = TcpStream::connect(at).unwrap();
        until("one waiting", || gate.pending() == 1);
        let second = TcpStream::connect(at).unwrap();
        // The server decides about the second connection before either token is sent.
        std::thread::sleep(Duration::from_millis(100));
        let mut answers = Vec::new();
        for mut s in [first, second] {
            s.set_read_timeout(Some(PATIENCE)).unwrap();
            writeln!(s, "{}", auth_line(1, &token)).unwrap();
            answers.push(s);
        }
        std::thread::sleep(Duration::from_millis(300));
        let mut lines = Vec::new();
        for (n, s) in answers.into_iter().enumerate() {
            let mut line = String::new();
            let read = BufReader::new(s).read_line(&mut line);
            assert!(matches!(read, Ok(n) if n > 0), "round {round}, connection {n} lost its answer: {read:?}");
            lines.push(line);
        }
        assert_eq!(lines.iter().filter(|l| l.contains("\"authenticated\":true")).count(), 1, "round {round}: {lines:?}");
        assert_eq!(lines.iter().filter(|l| l.contains("busy")).count(), 1, "round {round}: {lines:?}");
    }
}

/// The review's probe: sixteen connections that never send a byte, then the token's owner.
#[test]
fn sixteen_silent_connections_do_not_keep_the_owner_out() {
    let token = test_token();
    let (at, gate) = app(token.clone(), AuthLimits::default());
    let silent: Vec<TcpStream> = (0..16).map(|_| TcpStream::connect(at).unwrap()).collect();
    until("sixteen waiting", || gate.pending() == 16);
    let started = Instant::now();
    let mut owner = Remote::connect_authenticated(&at.to_string(), TokenSource::Fixed(token)).expect("the owner gets in");
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    assert_eq!(owner.call("doc.inspect", json!({})).unwrap(), json!("doc.inspect"));
    drop(silent);
}

#[test]
fn the_oldest_silent_connection_is_the_one_let_go() {
    let token = test_token();
    let (at, gate) = app(token.clone(), AuthLimits { max_pending: 2, ..AuthLimits::default() });
    let oldest = TcpStream::connect(at).unwrap();
    until("one waiting", || gate.pending() == 1);
    let newer = TcpStream::connect(at).unwrap();
    until("two waiting", || gate.pending() == 2);

    Remote::connect_authenticated(&at.to_string(), TokenSource::Fixed(token)).expect("the owner gets in");

    oldest.set_read_timeout(Some(PATIENCE)).unwrap();
    let started = Instant::now();
    let mut told = String::new();
    // The oldest is told and closed (or, where the close resets it, closed): quickly either way.
    let _ = BufReader::new(&oldest).read_to_string(&mut told);
    assert!(started.elapsed() < Duration::from_secs(2), "the oldest was kept {:?}", started.elapsed());
    assert!(told.is_empty() || told.contains("busy"), "{told:?}");
    newer.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
    let e = (&newer).read(&mut [0u8; 8]).unwrap_err();
    assert!(matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut), "the newer one is still waiting: {e}");
}

#[test]
fn the_authenticated_limit_is_the_apps_and_zero_is_one() {
    assert_eq!(AuthLimits::default().max_authenticated, 8);
    let gate = Gate::with_limits(test_token(), AuthLimits { max_authenticated: 0, ..AuthLimits::default() });
    assert_eq!(gate.limits().max_authenticated, 1);
}

/// The review's proof: the owner wrote the right token, then a stranger took its waiting place
/// before the owner's thread read it. Who proved the token is not "waiting" any more.
#[test]
fn a_connection_let_go_after_its_token_arrived_still_gets_in() {
    let token = test_token();
    let gate = Gate::with_limits(token.clone(), AuthLimits { max_pending: 1, ..AuthLimits::default() });
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap();
    let mut owner = TcpStream::connect(at).unwrap();
    owner.set_read_timeout(Some(PATIENCE)).unwrap();
    writeln!(owner, "{}", auth_line(1, &token)).unwrap();
    let owner_side = listener.accept().unwrap().0;
    owner_side.set_read_timeout(Some(PATIENCE)).unwrap();
    // The token is in the socket before anything else happens.
    owner_side.peek(&mut [0u8]).unwrap();
    let owner_admitted = gate.admit(owner_side);
    let _stranger = TcpStream::connect(at).unwrap();
    let _stranger_admitted = gate.admit(listener.accept().unwrap().0);

    let conn = owner_admitted.handshake();

    assert!(conn.is_ok(), "{:?}", conn.err());
    let mut line = String::new();
    BufReader::new(&owner).read_line(&mut line).unwrap();
    assert!(line.contains("\"authenticated\":true"), "{line}");
}

/// Connections that never send a byte, each letting the one before it go, while every one let go
/// drains for a long grace: the gate keeps at most `max_handshakes` handshakes alive, and closes
/// the rest on the accepting thread.
#[test]
fn past_the_handshake_cap_a_connection_is_closed_without_a_thread() {
    let limits = AuthLimits { max_pending: 1, max_handshakes: 2, refused_grace: Duration::from_secs(3), ..AuthLimits::default() };
    let (at, gate) = app(test_token(), limits);
    let first = TcpStream::connect(at).unwrap();
    until("one waiting", || gate.pending() == 1);
    let second = TcpStream::connect(at).unwrap();
    until("the first let go and draining", || gate.handshakes() == 2);
    let more: Vec<TcpStream> = (0..4).map(|_| TcpStream::connect(at).unwrap()).collect();
    for (n, s) in more.iter().enumerate() {
        s.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let mut rest = Vec::new();
        let read = (&*s).read_to_end(&mut rest);
        let closed = match &read {
            Ok(_) => true,
            Err(e) => !matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut),
        };
        assert!(closed, "connection {n} past the cap was kept: {read:?}");
    }
    assert!(gate.handshakes() <= 2, "{} handshakes alive", gate.handshakes());
    drop((first, second));
}

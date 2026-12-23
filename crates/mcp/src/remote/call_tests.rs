//! Calls a caller can give up: what each outcome says about the app, and what the next call finds.

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::*;
use crate::control_auth::Token;

const PATIENCE: Duration = Duration::from_secs(5);
/// How long the stand-in app works at most on what it is slow at.
const SLOW: Duration = Duration::from_secs(2);
/// When the tests give up, and well before `SLOW`.
const GIVE_UP: Duration = Duration::from_millis(150);
const QUICK: Duration = Duration::from_millis(1500);

/// A stand-in app without a token. Every request it reads is logged with the number of its
/// connection, then answered by its method: `slow` once released, `half` with the start of the
/// reply and the rest once released, `drip` in small pieces, `close` by closing, `refuse` without
/// an id, `error` with one, `swell` with a megabyte; anything else at once with its own name.
struct App {
    at: SocketAddr,
    log: Arc<Mutex<Vec<(usize, String)>>>,
    released: Arc<AtomicBool>,
}

impl App {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap();
        let app = Self { at, log: Arc::default(), released: Arc::default() };
        let (log, released) = (Arc::clone(&app.log), Arc::clone(&app.released));
        std::thread::spawn(move || {
            for (number, stream) in listener.incoming().enumerate() {
                let Ok(stream) = stream else { return };
                let (log, released) = (Arc::clone(&log), Arc::clone(&released));
                std::thread::spawn(move || serve(&stream, number, &log, &released));
            }
        });
        app
    }

    fn remote(&self) -> Remote {
        Remote::connect(&self.at.to_string()).unwrap()
    }

    fn release(&self) {
        self.released.store(true, Ordering::Release);
    }

    /// What the app read so far.
    fn log(&self) -> Vec<(usize, String)> {
        self.log.lock().unwrap().clone()
    }

    /// Wait until the app has read `n` requests.
    fn has_read(&self, n: usize) {
        let deadline = Instant::now() + PATIENCE;
        while self.log().len() < n {
            assert!(Instant::now() < deadline, "the app read only {:?}", self.log());
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn serve(stream: &TcpStream, number: usize, log: &Mutex<Vec<(usize, String)>>, released: &AtomicBool) {
    let wait = || {
        let end = Instant::now() + SLOW;
        while !released.load(Ordering::Acquire) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let mut reader = BufReader::new(stream);
    let mut out = stream;
    let mut line = String::new();
    while reader.read_line(&mut line).is_ok_and(|n| n > 0) {
        let Ok(request) = serde_json::from_str::<Value>(&line) else { return };
        line.clear();
        let method = request["method"].as_str().unwrap_or_default().to_string();
        log.lock().unwrap().push((number, method.clone()));
        let answer = |result: Value| format!("{}\n", json!({"id": request["id"], "ok": true, "result": result}));
        let reply = match method.as_str() {
            "close" => return,
            "refuse" => format!("{}\n", json!({"ok": false, "error": "busy"})),
            "error" => format!("{}\n", json!({"id": request["id"], "ok": false, "error": "nothing selected"})),
            "swell" => answer(json!("x".repeat(1 << 20))),
            _ => answer(json!(method)),
        };
        let written = match method.as_str() {
            "slow" => {
                wait();
                out.write_all(reply.as_bytes())
            }
            "half" => {
                let (start, rest) = reply.split_at(8);
                out.write_all(start.as_bytes()).and_then(|()| {
                    wait();
                    out.write_all(rest.as_bytes())
                })
            }
            "drip" => reply.as_bytes().chunks(4).try_for_each(|piece| {
                std::thread::sleep(Duration::from_millis(20));
                out.write_all(piece)
            }),
            _ => out.write_all(reply.as_bytes()),
        };
        if written.is_err() {
            return;
        }
    }
}

/// True from `GIVE_UP` on.
fn soon() -> impl FnMut() -> bool {
    let started = Instant::now();
    move || started.elapsed() >= GIVE_UP
}

fn given_up_after_sending(outcome: &Result<Value, CallError>) -> bool {
    matches!(outcome, Err(CallError::MayHaveRun { given_up: true, .. }))
}

fn given_up_unsent(outcome: &Result<Value, CallError>) -> bool {
    matches!(outcome, Err(CallError::NothingRan { given_up: true, .. }))
}

/// Given up while the app works: said at once, and it may have run. The next call waits for the
/// app to be done with the first, on the same connection, and gets its own reply.
#[test]
fn a_call_given_up_after_it_was_sent_may_have_run_and_the_next_gets_its_own_reply() {
    let app = App::start();
    let mut remote = app.remote();
    let started = Instant::now();
    let given_up = remote.call_cancellable("slow", json!({}), soon());
    assert!(started.elapsed() < QUICK, "{:?}", started.elapsed());
    assert!(given_up_after_sending(&given_up), "{given_up:?}");
    let why = given_up.unwrap_err().to_string();
    assert!(why.contains("cancelled") && why.contains("may have completed") && !why.contains("nothing was sent"), "{why}");

    app.release();
    assert_eq!(remote.call("doc.inspect", json!({})), Ok(json!("doc.inspect")));
    assert_eq!(app.log(), [(0, "slow".to_string()), (0, "doc.inspect".to_string())], "one connection, nothing sent twice");
}

/// Given up while the app still works on an earlier one: never sent, then or later.
#[test]
fn a_call_given_up_in_the_queue_is_never_sent() {
    let app = App::start();
    let mut remote = app.remote();
    let first = remote.call_cancellable("slow", json!({}), soon());
    assert!(given_up_after_sending(&first), "{first:?}");
    let started = Instant::now();
    let queued = remote.call_cancellable("doc.save", json!({}), soon());
    assert!(started.elapsed() < QUICK, "{:?}", started.elapsed());
    assert!(given_up_unsent(&queued), "{queued:?}");
    let why = queued.unwrap_err().to_string();
    assert!(why.contains("cancelled") && why.contains("nothing was sent") && !why.contains("may have completed"), "{why}");

    app.release();
    assert_eq!(remote.call_cancellable("doc.inspect", json!({}), || false), Ok(json!("doc.inspect")));
    assert_eq!(app.log(), [(0, "slow".to_string()), (0, "doc.inspect".to_string())], "doc.save never went out");
}

#[test]
fn a_call_given_up_from_the_start_dials_nothing() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut remote = Remote::lazy(&listener.local_addr().unwrap().to_string());
    let outcome = remote.call_cancellable("doc.save", json!({}), || true);
    assert!(given_up_unsent(&outcome), "{outcome:?}");
    assert_eq!(listener.accept().map(|_| ()).unwrap_err().kind(), std::io::ErrorKind::WouldBlock, "it connected");
}

/// The port takes the connection and never answers the token: the caller does not wait for the
/// handshake's 30 s.
#[test]
fn a_call_given_up_during_the_handshake_was_not_sent() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap().to_string();
    let mut remote = Remote::lazy_authenticated(&at, TokenSource::Fixed(Token::generate().unwrap())).with_handshake_timeout(SLOW);
    let started = Instant::now();
    let outcome = remote.call_cancellable("doc.save", json!({}), soon());
    assert!(started.elapsed() < QUICK, "{:?}", started.elapsed());
    assert!(given_up_unsent(&outcome), "{outcome:?}");
}

/// Given up with the reply half read: that connection has no next reply to read, so it is dropped,
/// and the next call goes on a fresh one.
#[test]
fn a_reply_given_up_half_way_is_never_taken_for_the_next_one() {
    let app = App::start();
    let mut remote = app.remote();
    let outcome = remote.call_cancellable("half", json!({}), soon());
    assert!(given_up_after_sending(&outcome), "{outcome:?}");
    app.release();
    assert_eq!(remote.call("doc.inspect", json!({})), Ok(json!("doc.inspect")));
    assert_eq!(app.log(), [(0, "half".to_string()), (1, "doc.inspect".to_string())]);
}

/// The app goes away while the bridge waits for the reply to a call given up: nothing of the next
/// one was sent there, so it goes, once, on a fresh connection.
#[test]
fn the_app_closing_under_a_call_given_up_does_not_fail_the_next() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap();
    let mut remote = Remote::connect(&at.to_string()).unwrap();
    let first = listener.accept().unwrap().0;
    let outcome = remote.call_cancellable("slow", json!({}), soon());
    assert!(given_up_after_sending(&outcome), "{outcome:?}");
    BufReader::new(&first).read_line(&mut String::new()).unwrap();
    drop(first);
    let log = Mutex::default();
    let result = std::thread::scope(|scope| {
        scope.spawn(|| {
            let second = listener.accept().unwrap().0;
            serve(&second, 1, &log, &AtomicBool::new(true));
        });
        let result = remote.call_cancellable("doc.save", json!({}), || false);
        drop(remote);
        result
    });
    assert_eq!(result, Ok(json!("doc.save")));
    assert_eq!(*log.lock().unwrap(), [(1, "doc.save".to_string())]);
}

/// A connection that fails mid-call: it may have run, nobody gave it up, and it is not sent again.
#[test]
fn a_failure_after_the_call_was_sent_is_told_apart_and_never_replayed() {
    let app = App::start();
    let mut remote = app.remote();
    let outcome = remote.call_cancellable("close", json!({}), || false);
    assert!(matches!(outcome, Err(CallError::MayHaveRun { given_up: false, .. })), "{outcome:?}");
    app.has_read(1);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(app.log(), [(0, "close".to_string())]);
}

#[test]
fn an_answer_and_a_refusal_are_told_apart() {
    let app = App::start();
    let mut remote = app.remote();
    assert_eq!(remote.call_cancellable("error", json!({}), || false), Err(CallError::Answered("nothing selected".into())));
    let refused = remote.call_cancellable("refuse", json!({}), || false);
    assert!(matches!(&refused, Err(CallError::NothingRan { given_up: false, why }) if why.contains("busy")), "{refused:?}");
    let nobody = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
    let unreachable = Remote::lazy(&nobody).call_cancellable("doc.save", json!({}), || false);
    assert!(matches!(&unreachable, Err(CallError::NothingRan { given_up: false, why }) if why.contains("nothing was sent")), "{unreachable:?}");
}

/// Looking whether to give up between the pieces of a reply loses none of it.
#[test]
fn a_reply_that_comes_slowly_or_large_arrives_whole() {
    let app = App::start();
    let mut remote = app.remote();
    assert_eq!(remote.call_cancellable("drip", json!({}), || false), Ok(json!("drip")));
    let swell = remote.call_cancellable("swell", json!({}), || false).unwrap();
    assert_eq!(swell.as_str().map(str::len), Some(1 << 20));
    let big = json!({"pad": "y".repeat(3 << 20)});
    assert_eq!(remote.call_cancellable("doc.save", big, || false), Ok(json!("doc.save")), "a large request too");
    assert_eq!(app.log().iter().filter(|(connection, _)| *connection == 0).count(), 3);
}

/// An app that takes the connection and reads nothing: a request too large for the socket's
/// buffers does not hold the caller.
#[test]
fn a_call_given_up_while_it_is_being_sent_may_have_run() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut remote = Remote::connect(&listener.local_addr().unwrap().to_string()).unwrap();
    let _silent = listener.accept().unwrap().0;
    let started = Instant::now();
    let outcome = remote.call_cancellable("doc.save", json!({"pad": "z".repeat(32 << 20)}), soon());
    assert!(started.elapsed() < PATIENCE, "{:?}", started.elapsed());
    assert!(given_up_after_sending(&outcome), "{outcome:?}");
}

# craft-mcp

The MCP plumbing of the Craft apps, shared so a second app is agent-native in a day instead of a
sprint.

The apps are agent-native: each exposes what it can do as **commands** (id, label, parameter
description, enabled state), and an agent drives it through a [Model
Context Protocol](https://modelcontextprotocol.io) server on stdio. This crate holds the part that
is the same in every app:

| module | what it is |
|---|---|
| `jsonrpc` | Newline-delimited JSON-RPC 2.0 framing, the MCP revisions this crate speaks, the bounded line reader. |
| `server` | `Server<H>` over stdio in front of a `Handler` the app implements (its tools, resources, prompts and the calls that run them). |
| `script` | `run --script job.json`: a JSON array or JSON Lines of steps, and the `"$N.path"` references between them. |
| `automation` | The `--automation-read-root` / `--automation-write-root` flags and the containment check they promise. |
| `control_auth` | The token every connection to an app's control channel sends first: the server's accept loop and handshake (`Gate`), the per-port token file (`ServerToken`, `TokenDir`), the client's lookup (`TokenSource`) and its errors (`ConnectError`), the `--control-token` and `--control-token-file` flags, and (feature `testing`) what an app's tests need to stay off the user's profile. |
| `remote` | The bridge to a running app over its loopback JSON control channel (`mcp --connect PORT`), with or without the token, and `reach_app`: where `mcp` sends its calls. |

The app still owns its commands, document model, renders and control channel (this crate gives
it the channel's authentication). This crate never
draws anything and keeps no state beyond one server's connection.

## Adopting it in an app

1. Vendor this crate at `libs/craft-libs/crates/mcp` (see the suite's `local-libs` protocol) and
   add it to the root `Cargo.toml`:
   ```toml
   craft-mcp = { path = "libs/craft-libs/crates/mcp/" }
   ```
2. Implement `Handler` over what the app already has. `call_tool` is the only required method;
   the tool schemas are the app's own (`tools()` returns them as MCP wants them).
3. Serve it from the app's CLI:
   ```rust
   let mut server = craft_mcp::Server::new(my_handler);
   server.serve(std::io::stdin().lock(), std::io::stdout().lock())?;
   ```
4. Take the same flags as the rest of the suite:
   ```rust
   let (roots, rest) = craft_mcp::automation::RootFlags::take(&args)?;
   ```
5. Read a batch or a job with `script::parse_commands` and substitute `"$N"` with `script::resolve`.
6. Document the server in the app's `docs/mcp.md` and point an MCP client at it; the same client
   configuration shape works for every app of the suite.

`Local Vector` (`local-vector`) is the reference implementation: its `crates/mcp` shows the full
surface (commands, resources, prompts, completion, progress and cancellation) on top of the
same ideas. Its engine already enforces the automation roots process-wide, so it uses
`RootFlags` only to read the command line the same way; an app without that uses `Roots` too.

## Flags (the suite contract)

```text
--automation-read-root DIR   (repeatable; --flag=DIR also works)
--automation-write-root DIR
```

- A path inside any of its kind's folders is allowed; `--root` itself counts as inside.
- A kind left out grants none of its access: read roots grant no writes, write roots grant no reads.
- The folders must exist when given; links are followed; a Windows device name (`NUL`) or an
  alternate data stream (`x.svg:evil`) is refused.
- `mcp --connect PORT` takes a bare port (loopback), `HOST:PORT`, or `localhost:PORT`; a host that
  isn't loopback is refused.
- `mcp` without `--connect` drives the app at the default port (7979) when one of this app's runs
  left its token file for that port, and runs headless when there is no such file or nothing
  listens there; any other failure (a refused token, a busy app, a port that does not answer
  within 1.5 s, an unreadable file, an invalid `<APP>_CONTROL_TOKEN`) is an error, not a silent
  headless session. With `--control-token` or `--control-token-file` (and no `--connect`) the app
  at the default port must answer. `remote::reach_app` is that decision.
- A loopback port is **not authentication**: anything on the machine, and a web page posting to
  `127.0.0.1`, reaches it. A control channel that can write files or run commands requires a token
  (below).

## Authenticated control channel (`control_auth`)

The first line of every connection is
`{"id":…,"method":"auth","params":{"token":"…"}}`. The right token is answered
`{"id":…,"ok":true,"result":{"authenticated":true}}`; anything else (a wrong or missing token, a
line that is not JSON, another method, more than 4096 bytes before the newline, no complete line
within 10 s) gets `{"ok":false,"error":"authentication required"}` and the connection is closed
before anything it sent runs. This is the wire format Local Sheets and Local Slides already speak.
Two refusals say `busy` instead (below); every refusal has no id.

- **The token** (`Token`) has at least 16 bytes of UTF-8 (not characters) and no control
  characters; a generated one is 256 random bits from the operating system (`getrandom`), as 64
  hex characters. `Debug` never shows it (nor does that of `TokenSource`, `ClientTokenFlags` or
  `Remote`), and `==` compares in constant time.
- **Where it comes from** (`ServerToken::establish`): `--control-token VALUE` (`take_token_flag`:
  a missing value, a value starting with `--`, a short one or the flag twice is an error, and
  the message never repeats the value), else the app's variable (`<APP>_CONTROL_TOKEN`, from
  `ChannelName`; an invalid one is an error), else a generated one written to the user's folder:
  `%USERPROFILE%\.<app>` on Windows, `$XDG_RUNTIME_DIR/<app>` or `~/.cache/<app>` elsewhere
  (0700, file 0600), file `control-<port>.token`. The port is the one the listener really has, so
  `--control 0` writes a file the client finds; a listener that is not on loopback is refused. A
  folder or file that is a link (a junction too) is refused for writing and reading; a leftover
  file is replaced, never reused. A chosen token writes no file, and removes the file an earlier
  run left for the same port (a client would send that stale token and be refused).
- **Who can read the file**: on Unix only the user (0600 in a 0700 folder). On Windows the file
  inherits the ACL of the user's profile: the user, and also the machine's administrators and
  `SYSTEM`. It is not "only you".
- **The file's life**: the app keeps the `ServerToken` in its own state, which the main thread
  drops on the way out, and gives the `Gate` a clone of the token. Dropping it removes the file,
  unless another instance has since rewritten it. No destructor runs when the process is killed,
  when the session ends under it, when it leaves by `std::process::exit`, nor on a panic with
  `panic = "abort"` (the apps' release profile): the file then stays until the next server on the
  same port replaces it (or, with a chosen token, removes it). An exit path that skips
  destructors calls `ServerToken::remove_file` first.
- **The accept loop** (`Gate::accept_loop`, or `Gate::spawn` on a thread of its own) admits every
  connection, runs its handshake on a thread of its own, and hands an authenticated one to the
  app's request loop, `serve(reader, writer)`, on that thread. The app keeps its request loop, its
  line limit and its dispatch; the crate keeps the rest:
  - **Waiting connections** have a pool of their own (`AuthLimits::max_pending`, 16) and never
    take a place of the authenticated ones. When a new connection comes with every place taken,
    the one that has waited longest gives way: it is answered
    `{"ok":false,"error":"busy: too many connections waiting to authenticate"}` and closed. Silent
    connections therefore never keep the token's owner out: a local process can still flood the
    port, but it has to keep opening connections faster than the owner's handshake (milliseconds
    on loopback), not leave sixteen idle ones. None holds a thread past `AuthLimits::timeout` (a
    total, not per read; at most `MAX_AUTH_TIMEOUT`, one hour).
  - **Authenticated connections** are limited too (`AuthLimits::max_authenticated`, 8), counted
    before the `authenticated` reply: a client with the right token past the limit is answered
    `{"ok":false,"error":"busy: too many control connections"}` in its place, and nothing it sent
    runs (the client reports "busy… nothing was sent"). The place is held until `serve` returns.
  - **Refusals are read** by the client: the refusal, then the FIN, then what the peer had sent or
    sends meanwhile (a pipelined request, the token of a client that was let go before it wrote
    it) is drained for `AuthLimits::refused_grace` (250 ms). A close with unread input resets the
    connection, and on Windows the reset throws away the answer the client had not read yet. The
    app's own refusals after the token (a line too long, not JSON) go through `refuse_and_close`
    for the same reason.
  - An authenticated connection is handed over with `idle_timeout` (600 s) as its read timeout, set
    on `reader.get_ref()` (on Windows a timeout set on the other handle of a `try_clone` pair does
    not apply to the reader), and `write_timeout` (30 s). One idle that long is closed by the app's
    loop (the read fails) without a word to the client.
  - Every limit is the app's to choose (`Gate::with_limits`); its tests choose short ones instead
    of waiting 10 s or 600 s. `Admitted::handshake` and `Authenticated::serve`/`into_parts` are
    the same steps for an app whose accept loop is its own.
- **The client** (`TokenSource::for_app`) reads the file the user named, else the variable (read
  once, when the source is made), else the file for the port (read again at every reconnection,
  so a restarted app's new token is found; on Linux in `$XDG_RUNTIME_DIR/<app>` and then
  `~/.cache/<app>`, since the server picked one by its own environment). The token is a bearer
  secret: it goes to whoever listens on the port it is sent to. So it is only sent to loopback, a
  host name (`localhost`) only to its IPv4 loopback addresses (the apps listen on `127.0.0.1`, and
  anything on the machine may listen on `[::1]` at the same port; `[::1]` is tried when written as
  such), and a failed connection moves on to the next address while the token is written on the
  first connection made and nowhere else. For the same reason `mcp` without `--connect` never
  sends the variable to the default port, which the whole suite shares: only the file this app
  wrote for that port.
- **Client errors** (`ConnectError`) are told apart: `NotListening` (the only one where "start the
  app with `--control PORT`" is the right hint, `nobody_listening()`), `NoToken`, `BadToken` (the
  variable, the named file or the port's file is there but unusable), `Refused`, `Busy`,
  `TimedOut` (the port took the connection and did not answer the token), `Address`, `Io`. On
  Windows a connection to a closed loopback port is retried by the system and ends in a timeout,
  which is `NotListening` too.

The server, in the app:

```rust
use craft_mcp::control_auth::{ChannelName, Gate, ServerToken, refuse_and_close, take_token_flag};

let (flag, args) = take_token_flag(std::env::args().skip(1).collect())?;
let name = ChannelName::new("localsheets")?;
let listener = std::net::TcpListener::bind(("127.0.0.1", port))?;
// Kept in the app's state (here: `main`'s), dropped by the main thread on the way out, which
// removes the file. Not moved into the accept thread: that thread never ends.
let token = ServerToken::establish(&name, &listener, flag)?;
if let Some(file) = token.file() {
    eprintln!("localsheets: control token in {}", file.display()); // never the token itself
}
Gate::new(token.token().clone()).spawn(listener, move |mut reader, mut writer| {
    // The app's own loop, line limit and dispatch. `reader` may already hold a request.
    // A line it will not run: `refuse_and_close(&mut reader, &mut writer, "request line too long")`.
    serve_requests(&mut reader, &mut writer);
})?;
run_the_app(); // returns when the window closes; then `token` is dropped and its file goes
// An exit path that skips destructors (`std::process::exit`) calls `token.remove_file()` first.
```

The client (`mcp [--connect PORT] [--control-token T | --control-token-file F]`, a CLI):

```rust
use craft_mcp::control_auth::{ChannelName, ClientTokenFlags};
use craft_mcp::remote::{Target, reach_app};

let (tokens, rest) = ClientTokenFlags::take(args)?;
// … the app's own flags in `rest`: `--connect`, `--headless`, the automation roots …
if headless || roots.is_some() {
    tokens.refuse_if_chosen("a headless session has no control channel")?;
}
let name = ChannelName::new("localsheets")?;
match reach_app(&name, connect.as_deref(), tokens) {
    Ok(Target::App(remote)) => serve_mcp_with(remote),
    Ok(Target::Headless { why }) => { eprintln!("localsheets: headless ({why})"); serve_mcp_headless() }
    Err(e) if e.nobody_listening() => Err(format!("{e} (start the app with `local-sheets --control PORT`)")),
    Err(e) => Err(e.to_string()),
}
```

`Remote::lazy_authenticated(addr, source)` (and `connect_authenticated`, which reports a
`ConnectError`) is the bridge itself, for a client with its own policy;
`with_handshake_timeout` shortens the 30 s the app has to answer the token.

**Tests of an app** turn on the feature `testing` in `[dev-dependencies]`
(`craft-mcp = { path = "…", features = ["testing"] }`) and use `control_auth::testing::TestTokenDir`:
a temporary folder removed on drop; `establish` (the server's token, written there),
`TestTokenDir::lookup` (a client that reads only that folder, never the variable), and, for a test
that starts the app's own binary, `isolate(&mut command, &name)` (`USERPROFILE`, `HOME` and
`XDG_RUNTIME_DIR` inside the folder, `<APP>_CONTROL_TOKEN` removed) with `child_tokens(&name)`,
where that child writes its token. `TokenDir::for_user` and `Lookup::for_app` read the user's real
folder and variable: a test never uses them. The app's own settings folders are the app's to
isolate.

## Deliberate limits

- The stdio server is single-threaded: one request at a time, answered before the next line is
  read. No cancellation, no progress notifications, no "busy" replies. An app that needs those
  grows them on top (Local Vector's own server is the worked example); a new app should not need
  them on day one.
- The control channel's gate makes idle connections harmless, not floods: a local process that
  opens connections faster than the owner's handshake still keeps the owner out while it lasts,
  and every connection costs the app a thread until it gives way (at most `refused_grace` after).
  A process of the same user can also read the token file; the token keeps out other users'
  processes (on Unix) and web pages, not the user's own software.
- `script::resolve` binds at most 256 MiB of copied values per step and walks at most 64 levels
  deep; `parse_commands` takes at most 100 000 steps and `read_source` 64 MiB of text. Scripts are
  untrusted input.

## Provenance and licence

Adapted from **`storytold/vectorcraft`** (`crates/mcp`, `docs/mcp.md`, `docs/control-protocol.md`)
and **`storytold/wordcraft`** (the `mcp --connect` bridge and `run --script`), both
`MIT OR Apache-2.0`. What changed: the app-specific tools, resources, prompts, cancellation and
progress were left behind; the protocol framing, the automation-root containment and the step
references are theirs. `script::resolve` and its tests are Local Vector's
`crates/engine/src/steps.rs`, which is itself vectorcraft's, moved here so every app shares one
implementation.

This crate is `MIT OR Apache-2.0`, as the rest of the suite. The vendored copy is the mirror; the
source of truth is the suite's `local-libs` repository (`crates/mcp`), replicated by `sync.ps1`.

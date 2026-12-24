//! Whether the OpenGL driver of this computer can be loaded, tried in a copy of the app.
//!
//! wgpu loads the driver while it creates an instance that has OpenGL, and a driver that faults there
//! ends the process with no Rust error to handle. The one that goes down is therefore a copy of the app
//! that does nothing else, and its exit code is the answer.

use super::probe::block_on;
use eframe::wgpu::{Backends, Instance, InstanceDescriptor};
use std::{
    ffi::OsString,
    fmt,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// The only argument of the copy.
pub(super) const FLAG: &str = "--probe-opengl-driver";

/// In the environment of the copy and of whatever is started from it. A process that has it starts no
/// copy: if something between the two (a wrapper around the program) loses the argument, the app that
/// opens in the place of the copy is the last one.
pub(super) const GUARD: &str = "CRAFT_OPENGL_PROBE";

/// How long the driver has. A driver that faults answers at once, so only one that hangs costs this, and
/// it would hang the app for good. It is long because a cold disk and an antivirus that reads the program
/// and the driver for the first time take seconds, and giving up too early leaves a GPU unused.
const DEADLINE: Duration = Duration::from_secs(10);

/// How long a copy that was told to end is waited for: one stuck inside the system may never go.
const CLOSING: Duration = Duration::from_secs(1);

const POLL: Duration = Duration::from_millis(5);

/// The exit codes of a copy that got to the end. None is one a program ends with by itself (0, 1, 2, 101).
pub(super) const LOADED: i32 = 71;
pub(super) const LOADED_NO_ADAPTER: i32 = 72;

/// Proof that this program answers the OpenGL probe, for [`Launch::probe_opengl`](super::Launch::probe_opengl).
/// Only [`answer_opengl_probe`] makes one, and in the copy that the probe starts it never returns: an app
/// that has this value can't open a second time in the place of the copy.
///
/// ```compile_fail
/// let forged = craft_platform::graphics::OpenGlProbe { inside: false };
/// ```
#[derive(Clone, Debug)]
pub struct OpenGlProbe {
    /// This process descends from a copy.
    pub(super) inside: bool,
}

/// The first line of `main`, before `craft_update::self_update::finish`, the arguments, the
/// single-instance lock and anything else that has an effect:
///
/// ```no_run
/// let opengl = craft_platform::graphics::answer_opengl_probe();
/// // … the rest of `main`, down to the window:
/// let launch = craft_platform::graphics::Launch::new("Local App").probe_opengl(opengl);
/// ```
///
/// In the copy of the app that [`Launch`](super::Launch) starts to try the OpenGL driver, this loads the
/// driver and ends the process. In any other it only looks at the arguments and the environment, and
/// returns what [`Launch::probe_opengl`](super::Launch::probe_opengl) takes. What `main` does before this
/// line, the copy does too.
///
/// The request is one argument, alone on the command line. Whoever gives it to the app gets a process
/// that lists the OpenGL adapters, with no window to see, and ends: it reads and writes no file, uses no
/// network and starts nothing. Off Windows the argument means nothing here, and the app refuses it as it
/// does any other it doesn't know.
#[must_use = "without it, `Launch` does not try the OpenGL driver"]
pub fn answer_opengl_probe() -> OpenGlProbe {
    if cfg!(windows) && is_request(std::env::args_os().skip(1)) {
        std::process::exit(load());
    }
    OpenGlProbe { inside: std::env::var_os(GUARD).is_some() }
}

/// Whether `args`, without the program's name, ask for the probe and nothing else.
pub(super) fn is_request(mut args: impl Iterator<Item = OsString>) -> bool {
    args.next().is_some_and(|first| first == FLAG) && args.next().is_none()
}

/// What the copy does: an instance with OpenGL alone, and its adapters. Returns the exit code.
fn load() -> i32 {
    // The app may be gone (closed by the person) when the driver hangs. `abort` and not `exit`, which
    // would wait for a driver stuck while loading.
    let limit = DEADLINE + Duration::from_secs(5);
    let watch = thread::Builder::new().spawn(move || {
        thread::sleep(limit);
        std::process::abort();
    });
    if let Err(why) = watch {
        log::warn!("graphics: only the app limits the time of its OpenGL probe: {why}");
    }
    if !Instance::enabled_backend_features().contains(Backends::GL) {
        return LOADED_NO_ADAPTER;
    }
    let instance = Instance::new(InstanceDescriptor { backends: Backends::GL, ..InstanceDescriptor::new_without_display_handle() });
    if block_on(instance.enumerate_adapters(Backends::GL)).is_empty() { LOADED_NO_ADAPTER } else { LOADED }
}

/// What became of the copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Answer {
    /// It got to the end; `adapter` is whether OpenGL had one.
    Loads { adapter: bool },
    /// It ended in any other way, with this exit code.
    Died(Option<i32>),
    /// It was still there after this long, and was ended.
    Stuck(Duration),
    /// There was no copy to learn from: nothing is known of the driver.
    Unasked(String),
}

impl Answer {
    pub fn of_exit(code: Option<i32>) -> Self {
        match code {
            Some(LOADED) => Self::Loads { adapter: true },
            Some(LOADED_NO_ADAPTER) => Self::Loads { adapter: false },
            code => Self::Died(code),
        }
    }

    /// Why OpenGL can't be in the app's instance, in the words of the message to the person; `None` when it can.
    pub fn refusal(&self) -> Option<String> {
        match self {
            Self::Loads { .. } | Self::Unasked(_) => None,
            Self::Died(code) => Some(format!("the video driver ended the process that loaded it ({})", exit_code(*code))),
            Self::Stuck(limit) => Some(format!("the video driver did not finish loading in {limit:?}")),
        }
    }
}

/// For the record.
impl fmt::Display for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Loads { adapter: true } => write!(f, "it loads"),
            Self::Loads { adapter: false } => write!(f, "nothing failed, and it has no adapter"),
            Self::Died(code) => write!(f, "it ended the copy ({}); OpenGL is left out", exit_code(*code)),
            Self::Stuck(limit) => write!(f, "still loading after {limit:?}, and the copy was ended; OpenGL is left out"),
            Self::Unasked(why) => write!(f, "not known, the copy did not run ({why}); OpenGL stays"),
        }
    }
}

/// An exception of Windows is known by its hexadecimal code, and any other exit by the decimal one.
fn exit_code(code: Option<i32>) -> String {
    match code {
        Some(code) if code < 0 => format!("exit code {code:#x}"),
        Some(code) => format!("exit code {code}"),
        None => "no exit code".into(),
    }
}

impl OpenGlProbe {
    /// Starts the copy and waits for its answer.
    pub(super) fn ask(&self) -> Answer {
        if self.inside {
            return Answer::Unasked("this process comes from a probe".into());
        }
        match std::env::current_exe() {
            Ok(program) => ask(Command::new(program).arg(FLAG), DEADLINE),
            Err(why) => Answer::Unasked(why.to_string()),
        }
    }
}

/// [`OpenGlProbe::ask`] with the copy's command and its deadline passed in. No copy outlives this,
/// but for one the system itself can't end.
pub(super) fn ask(command: &mut Command, deadline: Duration) -> Answer {
    command.env(GUARD, "1").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    without_console(command);
    let started = Instant::now();
    let mut copy = match command.spawn() {
        Ok(copy) => copy,
        Err(why) => return Answer::Unasked(why.to_string()),
    };
    loop {
        match copy.try_wait() {
            Ok(Some(status)) => return Answer::of_exit(status.code()),
            Ok(None) if started.elapsed() < deadline => thread::sleep(POLL),
            Ok(None) => {
                end(&mut copy);
                return Answer::Stuck(deadline);
            }
            Err(why) => {
                end(&mut copy);
                return Answer::Unasked(why.to_string());
            }
        }
    }
}

fn end(copy: &mut Child) {
    if let Err(why) = copy.kill() {
        log::warn!("graphics: the copy that tried OpenGL could not be ended: {why}");
    }
    let told = Instant::now();
    while matches!(copy.try_wait(), Ok(None)) && told.elapsed() < CLOSING {
        thread::sleep(POLL);
    }
}

/// A debug build is a console program: the copy of one opened with no console would show its own.
fn without_console(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

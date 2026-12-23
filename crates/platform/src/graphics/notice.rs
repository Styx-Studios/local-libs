//! Telling the person why the window never opened: a release build on Windows has no console, so
//! the error `main` returns is read by nobody and the app just closes.

use super::launch::Failure;
use eframe::wgpu::Backends;
use std::{io::Write, path::Path};

/// What the person reads when no graphics could open the window. English by default; an app with
/// other languages gives its own. `{app}` stands for the window's title and `{backends}` for the
/// values `WGPU_BACKEND` takes on this system, in any of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailureText {
    /// The title of the message box.
    pub title: String,
    /// The first line: the app did not open.
    pub summary: String,
    /// Before the list of what was tried, each with its error (in English, wgpu's own words).
    pub tried: String,
    /// The way out that usually works: a new video driver.
    pub driver: String,
    /// How to choose the graphics by hand.
    pub by_hand: String,
    /// In the place of `by_hand` when `WGPU_BACKEND` is what chose the graphics that failed.
    pub chosen: String,
    /// Before the path of the record ([`super::Launch::record_in`]), when there is one.
    pub record: String,
}

impl Default for FailureText {
    fn default() -> Self {
        Self {
            title: "{app} could not start".into(),
            summary: "{app} did not open: none of the graphics drivers of this computer could draw its window.".into(),
            tried: "What was tried:".into(),
            driver: "Updating the video driver, from the maker of the graphics card or through Windows Update, usually solves this.".into(),
            by_hand: "To choose the graphics by hand, set the environment variable WGPU_BACKEND to one of {backends} and open {app} again.".into(),
            chosen: "The environment variable WGPU_BACKEND chose these graphics, so nothing else was tried. Remove it and open {app} again.".into(),
            record: "The details are in this file:".into(),
        }
    }
}

impl FailureText {
    /// Every line through `tr`, the app's lookup of an English source text in its catalogs: the
    /// lines of [`Self::default`] are the keys.
    #[must_use]
    pub fn translated(self, tr: impl Fn(&str) -> String) -> Self {
        let Self { title, summary, tried, driver, by_hand, chosen, record } = self;
        Self {
            title: tr(&title),
            summary: tr(&summary),
            tried: tr(&tried),
            driver: tr(&driver),
            by_hand: tr(&by_hand),
            chosen: tr(&chosen),
            record: tr(&record),
        }
    }
}

/// Where the person is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    MessageBox,
    Stderr,
}

/// A message box only on Windows, and only when stderr would tell nobody (`stderr_is_lost`): whoever
/// reads it, a person or a script that keeps it in a file, finds the text there, and a box would
/// leave the script waiting for a click. So would it the program that drives the app (`automated`).
pub(super) fn place(windows: bool, stderr_is_lost: bool, automated: bool) -> Place {
    if windows && stderr_is_lost && !automated { Place::MessageBox } else { Place::Stderr }
}

/// The whole message, title apart, in a build that has `enabled`.
pub(super) fn body(text: &FailureText, app: &str, enabled: Backends, failure: &Failure, record: Option<&Path>) -> String {
    let tried: String = failure.attempts.iter().map(|a| format!("\n- {}: {}", names(a.backends), one_line(&a.error))).collect();
    let way_out = if failure.chosen_by_user { &text.chosen } else { &text.by_hand };
    let mut body = [&text.summary, &format!("{}{tried}", text.tried), &text.driver, way_out].map(|part| filled(part, app, enabled)).join("\n\n");
    if let Some(path) = record {
        body.push_str(&format!("\n\n{}\n{}", filled(&text.record, app, enabled), path.display()));
    }
    body
}

/// `error` on one line and no longer than a message box can take: wgpu's validation errors span many.
fn one_line(error: &str) -> String {
    shortened(error, 240)
}

/// `text` on one line of at most `longest` characters, and an ellipsis when there was more.
pub(super) fn shortened(text: &str, longest: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(longest) {
        Some((end, _)) => format!("{}…", line.get(..end).unwrap_or(&line)),
        None => line,
    }
}

/// The values of `WGPU_BACKEND` worth trying by hand in a build that has `enabled`, the safest
/// first: on Windows (the only build with DirectX 12) that leaves Vulkan for last.
fn by_hand(enabled: Backends) -> String {
    let values = if enabled.contains(Backends::DX12) {
        [(Backends::DX12, "dx12"), (Backends::GL, "gl"), (Backends::VULKAN, "vulkan")]
    } else {
        [(Backends::METAL, "metal"), (Backends::VULKAN, "vulkan"), (Backends::GL, "gl")]
    };
    values.into_iter().filter(|(backend, _)| enabled.contains(*backend)).map(|(_, value)| value).collect::<Vec<_>>().join(", ")
}

/// `text` with its `{app}` and `{backends}` filled in.
pub(super) fn filled(text: &str, app: &str, enabled: Backends) -> String {
    text.replace("{app}", app).replace("{backends}", &by_hand(enabled))
}

/// `backends` as people know them. An app that brings an instance of its own names none: what drew
/// is whatever that app set up.
pub(super) fn names(backends: Backends) -> String {
    let known = [
        (Backends::DX12, "DirectX 12"),
        (Backends::VULKAN, "Vulkan"),
        (Backends::METAL, "Metal"),
        (Backends::GL, "OpenGL"),
        (Backends::BROWSER_WEBGPU, "WebGPU"),
        (Backends::NOOP, "no-op"),
    ];
    let names: Vec<_> = known.into_iter().filter(|(backend, _)| backends.contains(*backend)).map(|(_, name)| name).collect();
    if names.is_empty() { "default".into() } else { names.join(", ") }
}

/// Says `title` and `body` at `place`: `show` is the message box, `stderr` the standard error.
pub(super) fn tell(place: Place, title: &str, body: &str, show: impl FnOnce(&str, &str), stderr: &mut impl Write) {
    match place {
        Place::MessageBox => show(title, body),
        Place::Stderr => {
            if let Err(why) = writeln!(stderr, "{title}\n\n{body}") {
                log::warn!("graphics: nobody could be told on stderr: {why}");
            }
        }
    }
}

/// The system's own message box; returns when the person closes it. Only [`Place::MessageBox`]
/// leads here, and that is Windows.
pub(super) fn message_box(title: &str, body: &str) {
    #[cfg(windows)]
    rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title(title).set_description(body).set_buttons(rfd::MessageButtons::Ok).show();
    #[cfg(not(windows))]
    let _ = (title, body);
}

//! Opening the window: the backends, eframe, and a second start on the other backend when the first
//! finds no graphics to draw with.

use super::{
    Basis, Choice, configure, fallback_backends,
    notice::{self, FailureText},
    set_backends,
};
use eframe::{
    AppCreator, Error, NativeOptions,
    egui::ViewportBuilder,
    egui_wgpu::WgpuSetup,
    wgpu::{Backends, Instance},
};
use std::{cell::RefCell, io::IsTerminal, rc::Rc};

/// Opens the app's window, in the place of [`configure`] and `eframe::run_native`:
///
/// ```no_run
/// # fn app(options: eframe::NativeOptions, creator: eframe::AppCreator<'_>) -> eframe::Result {
/// craft_platform::graphics::Launch::new("Local App").run(options, creator)
/// # }
/// ```
///
/// A start that fails with a graphics error before the app exists is tried once more with
/// [`fallback_backends`]. When that fails too, the person is told: a message box on Windows, stderr
/// elsewhere and wherever a box would be wrong ([`Launch::automated`]). The error is returned in
/// every case, for the exit code; any other error comes back as `run_native` returns it, unsaid.
#[derive(Clone, Debug)]
#[must_use = "`run` opens the window"]
pub struct Launch {
    app_name: String,
    automated: bool,
    text: FailureText,
}

impl Launch {
    /// `app_name` is `eframe::run_native`'s: eframe keeps the app's state under it.
    pub fn new(app_name: impl Into<String>) -> Self {
        Self { app_name: app_name.into(), automated: false, text: FailureText::default() }
    }

    /// Whether a program opened the app and drives it (a control channel): it reads stderr and the
    /// exit code, and nobody is there to close a message box. A terminal under stderr needs no
    /// telling: no box appears then either.
    pub fn automated(mut self, automated: bool) -> Self {
        self.automated = automated;
        self
    }

    /// The message in the app's language, in the place of the English one.
    pub fn failure_text(mut self, text: FailureText) -> Self {
        self.text = text;
        self
    }

    /// Configures `options` ([`configure`]), opens the window and returns when it closes, as
    /// `eframe::run_native` does. `creator` runs at most once, whatever the number of starts.
    ///
    /// The second start needs eframe to come back from the first: leave `run_and_return` on, its
    /// default (without it, eframe itself ends the process when a start fails).
    pub fn run(self, options: NativeOptions, creator: AppCreator<'_>) -> eframe::Result {
        let automated = self.automated;
        self.run_with(options, creator, configure, eframe::run_native, |title, body| {
            let place = notice::place(cfg!(windows), std::io::stderr().is_terminal(), automated);
            notice::tell(place, title, body, notice::message_box, &mut std::io::stderr());
        })
    }

    /// [`Self::run`] with the configuration, eframe and the telling (title and body) passed in.
    pub(super) fn run_with<'app>(
        self,
        options: NativeOptions,
        creator: AppCreator<'app>,
        configure: impl FnOnce(&mut NativeOptions) -> Option<Choice>,
        open: impl FnMut(&str, NativeOptions, AppCreator<'app>) -> eframe::Result,
        tell: impl FnOnce(&str, &str),
    ) -> eframe::Result {
        // What the person knows the app by: `app_name` may be an id.
        let title = options.viewport.title.clone().unwrap_or_else(|| self.app_name.clone());
        let (result, failure) = start(&self.app_name, options, creator, configure, open);
        if let Some(failure) = failure {
            tell(&notice::filled(&self.text.title, &title), &notice::body(&self.text, &title, &failure, None));
        }
        result
    }
}

/// One start that failed before the app existed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Attempt {
    pub backends: Backends,
    pub error: String,
}

/// The window never opened, for want of graphics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Failure {
    /// In the order they were made; never empty.
    pub attempts: Vec<Attempt>,
    /// `WGPU_BACKEND` chose the backends, so nothing else was tried.
    pub chosen_by_user: bool,
}

/// [`Launch::run`] with the configuration and eframe passed in. The [`Failure`] comes with a
/// graphics error from before the app existed, and with no other.
pub(super) fn start<'app>(
    app_name: &str,
    mut options: NativeOptions,
    creator: AppCreator<'app>,
    configure: impl FnOnce(&mut NativeOptions) -> Option<Choice>,
    mut open: impl FnMut(&str, NativeOptions, AppCreator<'app>) -> eframe::Result,
) -> (eframe::Result, Option<Failure>) {
    let choice = configure(&mut options);
    let chosen_by_user = choice.as_ref().is_some_and(|choice| choice.basis == Basis::Override);
    let mut second = choice.and_then(|choice| second_backends(&choice)).map(|backends| {
        let window_hook = options.window_builder.take().map(|hook| Rc::new(RefCell::new(Some(WindowHook::Waiting(hook)))));
        let mut again = options.clone();
        options.window_builder = window_hook.as_ref().map(WindowHook::share);
        again.window_builder = window_hook.as_ref().map(WindowHook::share);
        set_backends(&mut again, backends);
        again
    });
    // The app's creator waits here until a start gets as far as creating the app; one that fails
    // before leaves it for the next.
    let waiting = Rc::new(RefCell::new(Some(creator)));
    let mut attempts = Vec::new();
    loop {
        let backends = instance_backends(&options);
        let creator = Rc::clone(&waiting);
        let result = open(
            app_name,
            options,
            Box::new(move |cc| {
                // Taken before it runs, so nothing of it is borrowed while the app is created.
                let creator = creator.borrow_mut().take();
                creator.ok_or("the app was already created")?(cc)
            }),
        );
        let error = match &result {
            Err(Error::Wgpu(error)) if waiting.borrow().is_some() => error.to_string(),
            _ => return (result, None),
        };
        log::error!("graphics: the window did not open with {backends:?}: {error}");
        attempts.push(Attempt { backends, error });
        let Some(again) = second.take() else {
            return (result, Some(Failure { attempts, chosen_by_user }));
        };
        options = again;
        log::warn!("graphics: starting again with {:?}", instance_backends(&options));
    }
}

/// What a second start would use. Nothing when `WGPU_BACKEND` chose, when both backends were in the
/// first, or in a 32-bit build, whose DirectX 12 fails on every adapter.
fn second_backends(choice: &Choice) -> Option<Backends> {
    match choice.basis {
        Basis::Override | Basis::NoDx12Graphics => None,
        Basis::Probed(_) => fallback_backends(None, choice.backends),
    }
}

/// The backends of the window's instance that this build has.
fn instance_backends(options: &NativeOptions) -> Backends {
    match &options.wgpu_options.wgpu_setup {
        WgpuSetup::CreateNew(create) => create.instance_descriptor.backends & Instance::enabled_backend_features(),
        WgpuSetup::Existing(_) => Backends::empty(),
    }
}

/// The app's `window_builder` hook, for as many starts as there are. `NativeOptions::clone` drops
/// it, and it can only be called once: the starts after the first get the window it built. eframe
/// builds the same one for each, from the same options and the same saved state.
///
/// `event_loop_builder`, the other hook a clone drops, needs none of this: eframe spends it on the
/// event loop of the first start and keeps that loop for the second. A first start that failed to
/// build the loop is not a graphics error, and is not tried again.
enum WindowHook {
    Waiting(WindowBuilderHook),
    Built(Box<ViewportBuilder>),
}

type WindowBuilderHook = Box<dyn FnOnce(ViewportBuilder) -> ViewportBuilder>;

impl WindowHook {
    fn share(shared: &Rc<RefCell<Option<Self>>>) -> WindowBuilderHook {
        let shared = Rc::clone(shared);
        Box::new(move |viewport| {
            // Taken before it runs: nothing is borrowed inside the app's hook.
            let hook = shared.borrow_mut().take();
            let built = match hook {
                Some(Self::Waiting(hook)) => hook(viewport),
                Some(Self::Built(built)) => *built,
                None => viewport,
            };
            *shared.borrow_mut() = Some(Self::Built(Box::new(built.clone())));
            built
        })
    }
}

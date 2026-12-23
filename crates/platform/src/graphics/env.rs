//! `WGPU_BACKEND`, read so that a value naming no backend counts as no choice at all.

use eframe::wgpu::{Backends, Instance};

const VARIABLE: &str = "WGPU_BACKEND";

/// `choice`, unless it is the empty set wgpu's own `Backends::from_env` makes of a value it
/// doesn't know: nobody asked for a window with no backend.
pub(super) fn given(choice: Option<Backends>) -> Option<Backends> {
    choice.filter(|backends| !backends.is_empty())
}

/// The backends `WGPU_BACKEND` asks for; `None` when it isn't set, or names no backend this build
/// has (a warning says so).
pub(super) fn backends_from_env() -> Option<Backends> {
    let value = std::env::var_os(VARIABLE)?;
    let chosen = named_backends(&value.to_string_lossy(), Instance::enabled_backend_features());
    if chosen.is_none() {
        log::warn!("graphics: {VARIABLE} names no backend this build has; ignored");
    }
    chosen
}

/// Whether `WGPU_BACKEND` is set, to anything.
pub(super) fn is_set() -> bool {
    std::env::var_os(VARIABLE).is_some()
}

/// The backends of `enabled` that `value` (a comma-separated list) names, whatever else it says.
/// `None` when that leaves nothing: wgpu reads such a value as an empty set, and an instance made
/// from an empty set opens no window.
pub(super) fn named_backends(value: &str, enabled: Backends) -> Option<Backends> {
    given(Some(Backends::from_comma_list(value) & enabled))
}

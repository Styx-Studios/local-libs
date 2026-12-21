//! The graphics backends a suite app's window may use, set before wgpu creates its instance.
//! (Skeleton: the decision below is still the old DirectX 12-alone rule.)

mod probe;
#[cfg(test)]
mod tests;

use eframe::{
    NativeOptions,
    egui_wgpu::WgpuSetup,
    wgpu::{Backends, DeviceType, Dx12Compiler},
};
pub use probe::probe_dx12;

/// What the probe learned about one DirectX 12 adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dx12Adapter {
    /// `Cpu` is WARP, the software rasteriser.
    pub device_type: DeviceType,
    /// Whether the adapter offers the limits eframe will ask for when it creates the device.
    pub meets_limits: bool,
}

/// The platform [`configure_for`] configures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    /// Windows. `dx12_graphics` is false where DirectX 12 can't create graphics pipelines.
    Windows { dx12_graphics: bool },
    /// Every other platform: eframe's default stays.
    Other,
}

impl Platform {
    /// The platform this binary was built for.
    pub const CURRENT: Self = if cfg!(windows) { Self::Windows { dx12_graphics: cfg!(not(target_arch = "x86")) } } else { Self::Other };
}

/// What the backends were chosen from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Basis {
    /// `WGPU_BACKEND` chose them; the probe did not run.
    Override,
    /// A build whose DirectX 12 can't create graphics pipelines (32-bit); the probe did not run.
    NoDx12Graphics,
    /// What the DirectX 12 probe found.
    Probed(Vec<Dx12Adapter>),
}

/// What [`configure`] put in the instance, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub backends: Backends,
    pub basis: Basis,
}

/// The backends to initialize on Windows.
pub fn choose_backends(backend_override: Option<Backends>, _dx12_adapters: &[Dx12Adapter], _dx12_graphics: bool) -> Backends {
    backend_override.unwrap_or(Backends::DX12)
}

/// The backends for a second start after a graphics error.
pub fn fallback_backends(_backend_override: Option<Backends>, _first: Backends) -> Option<Backends> {
    None
}

/// Apply the suite's graphics defaults to `options`.
pub fn configure(options: &mut NativeOptions) -> Option<Choice> {
    configure_for(options, Platform::CURRENT, Backends::from_env(), Dx12Compiler::from_env(), probe_dx12)
}

/// [`configure`] with everything passed in.
pub fn configure_for(
    options: &mut NativeOptions,
    platform: Platform,
    backend_override: Option<Backends>,
    compiler_override: Option<Dx12Compiler>,
    _probe: impl FnOnce(&NativeOptions) -> Vec<Dx12Adapter>,
) -> Option<Choice> {
    if platform == Platform::Other {
        return None;
    }
    if let WgpuSetup::CreateNew(create) = &mut options.wgpu_options.wgpu_setup {
        create.instance_descriptor.backends = backend_override.unwrap_or(Backends::DX12);
        create.instance_descriptor.backend_options.dx12.shader_compiler = compiler_override.unwrap_or(Dx12Compiler::Fxc);
    }
    None
}

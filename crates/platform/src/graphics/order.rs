//! Which adapter of the window's instance draws, when the instance has more than one.
//!
//! wgpu orders by device type and never looks at the limits: a DirectX 12 GPU too weak for eframe's
//! device would win over the OpenGL driver of the same card, and the window would not open.

use super::probe::meets_limits;
use eframe::{
    egui_wgpu::WgpuSetupCreateNew,
    wgpu::{Adapter, AdapterInfo, Backend, DeviceType, PowerPreference, Surface},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// What the order looks at in an adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Candidate {
    pub backend: Backend,
    pub device_type: DeviceType,
    /// Every frame is drawn on the processor.
    pub software: bool,
    /// Whether it can create the device eframe will ask for.
    pub meets_limits: bool,
    /// Whether it can draw on the window.
    pub draws_window: bool,
}

impl Candidate {
    pub fn new(info: &AdapterInfo, meets_limits: bool, draws_window: bool) -> Self {
        // OpenGL tells no device type, so wgpu guesses it from the name: WARP behind Microsoft's
        // OpenGL-on-DirectX 12 layer comes out as `Other`.
        let software = info.device_type == DeviceType::Cpu || info.name.to_lowercase().contains("microsoft basic render");
        Self { backend: info.backend, device_type: info.device_type, software, meets_limits, draws_window }
    }

    /// The lower goes first; `None` can't draw the window. DirectX 12 on a GPU, OpenGL on a GPU,
    /// WARP, and then whatever else an app put in the instance. `preference` only decides between
    /// two GPUs of the same kind, in wgpu's own order.
    pub fn rank(&self, preference: PowerPreference) -> Option<(u8, u8)> {
        if !self.meets_limits || !self.draws_window {
            return None;
        }
        let kind = match (self.backend, self.software) {
            (Backend::Dx12, false) => 0,
            (Backend::Gl, false) => 1,
            (Backend::Dx12, true) => 2,
            _ => 3,
        };
        let device = match (preference, self.device_type) {
            (PowerPreference::None, _) => 0,
            (PowerPreference::HighPerformance, DeviceType::DiscreteGpu) | (PowerPreference::LowPower, DeviceType::IntegratedGpu) => 1,
            (PowerPreference::HighPerformance, DeviceType::IntegratedGpu) | (PowerPreference::LowPower, DeviceType::DiscreteGpu) => 2,
            (_, DeviceType::Other) => 3,
            (_, DeviceType::VirtualGpu) => 4,
            (_, DeviceType::Cpu) => 5,
        };
        Some((kind, device))
    }
}

/// What decides between the adapters, taken from the window's setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Order {
    pub preference: PowerPreference,
    /// For a second start, after DirectX 12 failed on the GPU: only OpenGL's GPU and WARP are left.
    pub without_dx12_gpu: bool,
}

impl Order {
    /// The order for `create` as it is now.
    pub fn of(create: &WgpuSetupCreateNew) -> Self {
        Self { preference: create.power_preference, without_dx12_gpu: false }
    }

    /// The place in `adapters` of the one that goes first by [`Candidate::rank`]; the one listed first
    /// on a tie.
    pub fn pick(&self, adapters: &[Candidate]) -> Option<usize> {
        let failed = |adapter: &Candidate| self.without_dx12_gpu && adapter.backend == Backend::Dx12 && !adapter.software;
        let left = adapters.iter().enumerate().filter(|(_, adapter)| !failed(adapter));
        let ranks = left.filter_map(|(place, adapter)| Some((adapter.rank(self.preference)?, place)));
        ranks.min().map(|(_, place)| place)
    }
}

/// Makes eframe pick the window's adapter in this order. An app's own selector stays. The power
/// preference and the device descriptor are the ones `create` has now.
pub(super) fn install(create: &mut WgpuSetupCreateNew) {
    if create.native_adapter_selector.is_none() {
        put(create, Order::of(create));
    }
}

/// Changes the order [`install`] left in `create` to one that passes over the GPUs of DirectX 12.
pub(super) fn leave_dx12_gpu_out(create: &mut WgpuSetupCreateNew) {
    put(create, Order { without_dx12_gpu: true, ..Order::of(create) });
}

fn put(create: &mut WgpuSetupCreateNew, order: Order) {
    let descriptor = Arc::clone(&create.device_descriptor);
    create.native_adapter_selector = Some(Arc::new(move |adapters: &[Adapter], surface: Option<&Surface<'_>>| {
        let candidate = |adapter: &Adapter| {
            let meets_limits = meets_limits(&descriptor(adapter).required_limits, &adapter.limits());
            let draws_window = surface.is_none_or(|surface| adapter.is_surface_supported(surface));
            Candidate::new(&adapter.get_info(), meets_limits, draws_window)
        };
        let candidates: Vec<_> = adapters.iter().map(candidate).collect();
        let picked = order.pick(&candidates).and_then(|place| adapters.get(place));
        picked.cloned().ok_or_else(|| format!("none of the {} adapters found can draw the window", adapters.len()))
    }));
}

/// Whether the selector of `create`, whoever's it is, has picked WARP: known once a start used it.
pub(super) fn watch_for_warp(create: &mut WgpuSetupCreateNew) -> Arc<AtomicBool> {
    let picked_warp = Arc::new(AtomicBool::new(false));
    if let Some(select) = create.native_adapter_selector.take() {
        let picked = Arc::clone(&picked_warp);
        create.native_adapter_selector = Some(Arc::new(move |adapters: &[Adapter], surface: Option<&Surface<'_>>| {
            let adapter = select(adapters, surface)?;
            let info = adapter.get_info();
            picked.store(info.backend == Backend::Dx12 && info.device_type == DeviceType::Cpu, Ordering::Relaxed);
            Ok(adapter)
        }));
    }
    picked_warp
}

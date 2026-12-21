//! The DirectX 12 probe: which adapters a DirectX 12-only instance finds, before eframe creates
//! the window's own instance.

use super::Dx12Adapter;
use eframe::{
    NativeOptions,
    egui_wgpu::WgpuSetup,
    wgpu::{Backends, Instance, InstanceDescriptor},
};
use std::{
    future::Future,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread::{self, Thread},
};

/// Lists the DirectX 12 adapters, checking each against the limits eframe's device descriptor in
/// `options` will require. Empty when this build has no DirectX 12 backend (every platform but
/// Windows) or `options` brings an instance of its own (`WgpuSetup::Existing`).
///
/// The probe's instance has DirectX 12 alone, so it loads no Vulkan or OpenGL driver, and takes the
/// flags and backend options of `options`, the DirectX 12 shader compiler included: creating a
/// DirectX 12 instance loads its compiler, and `Auto` would load whichever `dxcompiler.dll` the DLL
/// search path finds. It does load the DirectX 12 driver of each GPU, the one the window would use.
/// The instance and its adapters are dropped before this returns.
pub fn probe_dx12(options: &NativeOptions) -> Vec<Dx12Adapter> {
    // `Instance::new` panics when the build has no backend for the platform.
    if !Instance::enabled_backend_features().contains(Backends::DX12) {
        return Vec::new();
    }
    let WgpuSetup::CreateNew(create) = &options.wgpu_options.wgpu_setup else {
        return Vec::new();
    };
    let instance = Instance::new(InstanceDescriptor {
        backends: Backends::DX12,
        flags: create.instance_descriptor.flags,
        backend_options: create.instance_descriptor.backend_options.clone(),
        ..InstanceDescriptor::new_without_display_handle()
    });
    block_on(instance.enumerate_adapters(Backends::DX12))
        .iter()
        .map(|adapter| {
            let required = (create.device_descriptor)(adapter).required_limits;
            Dx12Adapter { device_type: adapter.get_info().device_type, meets_limits: required.check_limits(&adapter.limits()) }
        })
        .collect()
}

/// Wakes the thread that waits in [`block_on`].
struct Unpark(Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// Runs `future` to completion on this thread, sleeping between wakes: `pollster`'s job, without a
/// dependency for one call.
pub(super) fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            // A wake that came before this park leaves its token, so park returns at once.
            Poll::Pending => thread::park(),
        }
    }
}

/// Skeleton (round 2): the probe's instance descriptor.
pub fn probe_descriptor(_options: &NativeOptions, _enabled_backends: Backends) -> Option<eframe::wgpu::InstanceDescriptor> {
    None
}

/// Skeleton (round 2): the limits check.
pub fn meets_limits(_required: &eframe::wgpu::Limits, _offered: &eframe::wgpu::Limits) -> bool {
    true
}

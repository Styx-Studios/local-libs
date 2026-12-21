//! The DirectX 12 probe: which adapters a DirectX 12-only instance finds, before eframe creates
//! the window's own instance.

use super::Dx12Adapter;
use eframe::NativeOptions;
use std::future::Future;

/// Lists the DirectX 12 adapters, checking each against the limits eframe's device descriptor in
/// `options` will require. Empty when this build has no DirectX 12 backend (every platform but
/// Windows) or `options` brings an instance of its own (`WgpuSetup::Existing`).
pub fn probe_dx12(_options: &NativeOptions) -> Vec<Dx12Adapter> {
    Vec::new()
}

/// Runs `future` to completion on this thread.
pub(super) fn block_on<F: Future>(future: F) -> F::Output {
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    let mut future = std::pin::pin!(future);
    loop {
        if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
    }
}

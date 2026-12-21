use super::*;
use eframe::wgpu::DeviceType;
use std::cell::Cell;

const WINDOWS: Platform = Platform::Windows { dx12_graphics: true };
/// 32-bit Windows: DirectX 12 graphics pipelines fail there.
const WINDOWS_X86: Platform = Platform::Windows { dx12_graphics: false };

const fn adapter(device_type: DeviceType, meets_limits: bool) -> Dx12Adapter {
    Dx12Adapter { device_type, meets_limits }
}

const GPU: Dx12Adapter = adapter(DeviceType::IntegratedGpu, true);
const DISCRETE: Dx12Adapter = adapter(DeviceType::DiscreteGpu, true);
const WEAK_GPU: Dx12Adapter = adapter(DeviceType::IntegratedGpu, false);
const WARP: Dx12Adapter = adapter(DeviceType::Cpu, true);

/// Every probe result the table distinguishes: none, WARP alone, a usable GPU, a GPU that can't
/// create eframe's device (next to WARP), and a usable GPU next to WARP and a weaker one.
const PROBES: [&[Dx12Adapter]; 5] = [&[], &[WARP], &[GPU], &[WEAK_GPU, WARP], &[WARP, WEAK_GPU, DISCRETE]];

const OVERRIDES: [Backends; 5] = [Backends::VULKAN, Backends::GL, Backends::DX12, Backends::VULKAN.union(Backends::DX12), Backends::empty()];

/// The instance backends and DX12 compiler of `options` (`None`: not a `CreateNew` setup).
fn instance(options: &NativeOptions) -> Option<(Backends, Dx12Compiler)> {
    match &options.wgpu_options.wgpu_setup {
        WgpuSetup::CreateNew(create) => {
            Some((create.instance_descriptor.backends, create.instance_descriptor.backend_options.dx12.shader_compiler.clone()))
        }
        _ => None,
    }
}

/// What [`configure_for`] did: the instance it left, what it returned, and the DX12 compiler the
/// probe saw in the options (`None`: the probe never ran).
struct Run {
    instance: Option<(Backends, Dx12Compiler)>,
    choice: Option<Choice>,
    probe_saw: Option<Option<Dx12Compiler>>,
}

fn run(platform: Platform, backends: Option<Backends>, compiler: Option<Dx12Compiler>, found: &[Dx12Adapter]) -> Run {
    let mut options = NativeOptions::default();
    let calls = Cell::new(0);
    let mut probe_saw = None;
    let choice = configure_for(&mut options, platform, backends, compiler, |seen| {
        calls.set(calls.get() + 1);
        probe_saw = Some(instance(seen).map(|(_, c)| c));
        found.to_vec()
    });
    assert!(calls.get() <= 1, "the probe ran {} times", calls.get());
    Run { instance: instance(&options), choice, probe_saw }
}

// --- The decision table (`choose_backends`) ---

#[test]
fn no_dx12_adapter_uses_opengl() {
    // #316 (Writer): a GPU with no DirectX 12 driver still has an OpenGL one.
    assert_eq!(choose_backends(None, &[], true), Backends::GL);
}

#[test]
fn warp_alone_adds_opengl_and_keeps_dx12_as_last_resort() {
    // wgpu prefers any GPU over WARP, so DirectX 12 is only picked when OpenGL has nothing.
    assert_eq!(choose_backends(None, &[WARP], true), Backends::DX12 | Backends::GL);
}

#[test]
fn a_usable_hardware_adapter_keeps_dx12_alone() {
    assert_eq!(choose_backends(None, &[GPU], true), Backends::DX12);
    // Next to WARP and a weaker GPU, too.
    assert_eq!(choose_backends(None, &[WARP, WEAK_GPU, DISCRETE], true), Backends::DX12);
}

#[test]
fn a_gpu_that_cannot_create_the_device_uses_opengl_alone() {
    // DX12 | GL would let wgpu pick that GPU over the OpenGL one, and the device would fail.
    assert_eq!(choose_backends(None, &[WEAK_GPU, WARP], true), Backends::GL);
    assert_eq!(choose_backends(None, &[WEAK_GPU], true), Backends::GL);
}

#[test]
fn x86_uses_opengl_even_with_a_usable_gpu() {
    for adapters in PROBES {
        assert_eq!(choose_backends(None, adapters, false), Backends::GL, "{adapters:?}");
    }
}

#[test]
fn an_explicit_backend_choice_always_wins() {
    for backends in OVERRIDES {
        for adapters in PROBES {
            for dx12_graphics in [true, false] {
                assert_eq!(choose_backends(Some(backends), adapters, dx12_graphics), backends, "{adapters:?} {dx12_graphics}");
            }
        }
    }
}

#[test]
fn vulkan_is_never_chosen_unless_asked() {
    // Intel's Vulkan driver faults while loading (Sheets #120): whatever the probe finds, and
    // whatever a retry picks, no Vulkan.
    for adapters in PROBES {
        for dx12_graphics in [true, false] {
            let first = choose_backends(None, adapters, dx12_graphics);
            assert!(!first.contains(Backends::VULKAN), "{adapters:?} {dx12_graphics}");
            assert!(!first.is_empty(), "{adapters:?} {dx12_graphics}");
            if let Some(second) = fallback_backends(None, first) {
                assert!(!second.contains(Backends::VULKAN), "{adapters:?} {dx12_graphics}");
            }
        }
    }
}

#[test]
fn a_failed_start_retries_with_the_other_backend() {
    assert_eq!(fallback_backends(None, Backends::DX12), Some(Backends::GL));
    assert_eq!(fallback_backends(None, Backends::GL), Some(Backends::DX12));
    // Both were already tried: nothing left.
    assert_eq!(fallback_backends(None, Backends::DX12 | Backends::GL), None);
    // An explicit choice is never retried with something the user didn't ask for.
    for backends in OVERRIDES {
        assert_eq!(fallback_backends(Some(backends), backends), None, "{backends:?}");
    }
}

// --- `configure_for`: what reaches the instance, and when the probe runs ---

#[test]
fn windows_applies_the_decision_on_what_the_probe_found() {
    for adapters in PROBES {
        let got = run(WINDOWS, None, None, adapters);
        let expected = choose_backends(None, adapters, true);
        assert!(matches!(&got.instance, Some((b, Dx12Compiler::Fxc)) if *b == expected), "{adapters:?}: {:?}", got.instance);
        assert_eq!(got.choice, Some(Choice { backends: expected, basis: Basis::Probed(adapters.to_vec()) }));
    }
}

#[test]
fn the_probe_runs_with_the_compiler_the_window_will_use() {
    // A DirectX 12 instance loads its shader compiler when it is created: the probe must not load
    // a stray dxcompiler.dll that the window itself would never load (Writer #603, Sheets #339).
    assert!(matches!(run(WINDOWS, None, None, &[GPU]).probe_saw, Some(Some(Dx12Compiler::Fxc))));
    let asked = run(WINDOWS, None, Some(Dx12Compiler::Auto), &[GPU]);
    assert!(matches!(asked.probe_saw, Some(Some(Dx12Compiler::Auto))));
    assert!(matches!(asked.instance, Some((_, Dx12Compiler::Auto))));
}

#[test]
fn an_explicit_backend_choice_skips_the_probe() {
    for backends in OVERRIDES {
        for platform in [WINDOWS, WINDOWS_X86] {
            let got = run(platform, Some(backends), None, &[GPU]);
            assert!(got.probe_saw.is_none(), "{backends:?}: the probe ran");
            assert!(matches!(&got.instance, Some((b, Dx12Compiler::Fxc)) if *b == backends), "{backends:?}: {:?}", got.instance);
            assert_eq!(got.choice, Some(Choice { backends, basis: Basis::Override }));
        }
    }
}

#[test]
fn x86_skips_the_probe_and_uses_opengl() {
    let got = run(WINDOWS_X86, None, None, &[GPU]);
    assert!(got.probe_saw.is_none());
    assert!(matches!(got.instance, Some((b, Dx12Compiler::Fxc)) if b == Backends::GL));
    assert_eq!(got.choice, Some(Choice { backends: Backends::GL, basis: Basis::NoDx12Graphics }));
}

#[test]
fn other_platforms_keep_eframes_default_and_never_probe() {
    let untouched = instance(&NativeOptions::default()).map(|(b, _)| b);
    // Even an explicit choice is not applied here: off Windows eframe reads the environment itself.
    for (backends, compiler) in [(None, None), (Some(Backends::DX12), Some(Dx12Compiler::Auto))] {
        let got = run(Platform::Other, backends, compiler, &[GPU]);
        assert!(got.probe_saw.is_none());
        assert_eq!(got.instance.map(|(b, _)| b), untouched);
        assert_eq!(got.choice, None);
    }
}

#[test]
fn the_current_platform_is_the_one_this_was_built_for() {
    #[cfg(all(windows, target_arch = "x86_64"))]
    assert_eq!(Platform::CURRENT, WINDOWS);
    #[cfg(all(windows, target_arch = "x86"))]
    assert_eq!(Platform::CURRENT, WINDOWS_X86);
    #[cfg(not(windows))]
    assert_eq!(Platform::CURRENT, Platform::Other);
}

// --- The DirectX 12 shader compiler ---

#[test]
fn windows_default_replaces_a_compiler_that_searches_the_dll_path() {
    let mut options = NativeOptions::default();
    if let WgpuSetup::CreateNew(create) = &mut options.wgpu_options.wgpu_setup {
        create.instance_descriptor.backend_options.dx12.shader_compiler = Dx12Compiler::Auto;
    }
    configure_for(&mut options, WINDOWS, Some(Backends::DX12), None, |_| Vec::new());
    assert!(matches!(instance(&options), Some((_, Dx12Compiler::Fxc))));
}

#[test]
fn an_explicit_compiler_is_kept() {
    assert!(matches!(run(WINDOWS, Some(Backends::DX12), Some(Dx12Compiler::Auto), &[]).instance, Some((_, Dx12Compiler::Auto))));
    let dxc = Dx12Compiler::DynamicDxc { dxc_path: "custom/dxcompiler.dll".into() };
    let got = run(WINDOWS, Some(Backends::DX12), Some(dxc), &[]).instance;
    assert!(matches!(got, Some((_, Dx12Compiler::DynamicDxc { dxc_path })) if dxc_path == "custom/dxcompiler.dll"));
}

#[test]
fn the_compiler_variable_reads_as_configure_expects() {
    // `configure` takes `Dx12Compiler::from_env()`, which parses `WGPU_DX12_COMPILER` this way and
    // reads a value it doesn't know as no choice at all: FXC (Writer's `bogus` case).
    assert!(matches!("FXC".parse::<Dx12Compiler>(), Ok(Dx12Compiler::Fxc)));
    assert!(matches!("dxc".parse::<Dx12Compiler>(), Ok(Dx12Compiler::DynamicDxc { .. })));
    assert!(matches!("auto".parse::<Dx12Compiler>(), Ok(Dx12Compiler::Auto)));
    assert!("bogus".parse::<Dx12Compiler>().is_err());
}

// --- eframe's default, the probe and its executor ---

#[test]
fn eframe_default_would_load_vulkan_and_gl() {
    // The reason this module exists: if eframe's default stops including them, revisit it.
    // eframe's default reads `WGPU_BACKEND`: with it set, this says nothing about the default.
    if Backends::from_env().is_some() {
        return;
    }
    let (backends, _) = instance(&NativeOptions::default()).unwrap_or((Backends::empty(), Dx12Compiler::Fxc));
    assert!(backends.contains(Backends::VULKAN), "eframe's default no longer includes Vulkan: {backends:?}");
    assert!(backends.contains(Backends::GL), "eframe's default no longer includes GL: {backends:?}");
}

/// Pending until another thread sets `done` and wakes the waker it left; counts its polls.
struct WakeLater {
    polls: usize,
    done: std::sync::Arc<std::sync::atomic::AtomicBool>,
    waker: std::sync::Arc<std::sync::Mutex<Option<std::task::Waker>>>,
}

impl std::future::Future for WakeLater {
    type Output = usize;

    fn poll(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<Self::Output> {
        use std::sync::atomic::Ordering::SeqCst;
        self.polls += 1;
        if self.done.load(SeqCst) {
            return std::task::Poll::Ready(self.polls);
        }
        *self.waker.lock().unwrap() = Some(cx.waker().clone());
        if self.done.load(SeqCst) { std::task::Poll::Ready(self.polls) } else { std::task::Poll::Pending }
    }
}

#[test]
fn block_on_waits_for_a_wake_from_another_thread() {
    use std::sync::{Arc, Mutex, atomic::AtomicBool, atomic::Ordering::SeqCst};
    assert_eq!(probe::block_on(std::future::ready(7)), 7);
    let pending = WakeLater { polls: 0, done: Arc::new(AtomicBool::new(false)), waker: Arc::new(Mutex::new(None)) };
    let (done, slot) = (pending.done.clone(), pending.waker.clone());
    let waker_thread = std::thread::spawn(move || {
        // Wait for the first poll to leave its waker, then finish and wake it.
        let waker = loop {
            if let Some(waker) = slot.lock().unwrap().take() {
                break waker;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        };
        // Long enough for an executor that polls without waiting for the wake to show it.
        std::thread::sleep(std::time::Duration::from_millis(20));
        done.store(true, SeqCst);
        waker.wake();
    });
    // Once to start, once after the wake (a spurious unpark may add one): no busy polling.
    let polls = probe::block_on(pending);
    assert!((2..=4).contains(&polls), "polled {polls} times");
    assert!(waker_thread.join().is_ok());
}

#[cfg(not(windows))]
#[test]
fn the_probe_finds_nothing_where_wgpu_has_no_dx12() {
    assert_eq!(probe_dx12(&NativeOptions::default()), Vec::new());
}

/// The real probe on this machine: the adapters it finds and how long it takes. It loads the
/// DirectX 12 driver and depends on the GPU, so it only runs when asked:
/// `cargo test -p craft-platform --all-features probe_on_this_machine -- --ignored --nocapture`.
#[test]
#[ignore = "loads this machine's DirectX 12 driver; run by hand to measure the probe"]
fn probe_on_this_machine() {
    let mut options = NativeOptions::default();
    configure_for(&mut options, WINDOWS, Some(Backends::DX12), None, |_| Vec::new());
    for round in 0..3 {
        let start = std::time::Instant::now();
        let adapters = probe_dx12(&options);
        let elapsed = start.elapsed();
        println!("probe {round}: {elapsed:?}, {adapters:?}, backends {:?}", choose_backends(None, &adapters, true));
        assert!(!choose_backends(None, &adapters, true).contains(Backends::VULKAN));
    }
}

//! The OpenGL driver tried in a copy of the app: when it is, what each answer does to the starts, and
//! what a copy that ends well, dies or hangs answers. The copies here are this test program;
//! `tests/opengl_probe.rs` is a whole app with the real driver.

use super::{
    launch::{Build, Failure, configured, start},
    launch_tests::{Blank, GPU, LINUX_BUILD, WARP, WINDOWS, WINDOWS_BUILD, backends_of, graphics_error},
    opengl::{Answer, FLAG, LOADED, LOADED_NO_ADAPTER, is_request},
    record::Record,
    record_tests::Folder,
    *,
};
use std::{cell::Cell, ffi::OsString, rc::Rc, time::Duration};

const X86: Platform = Platform::Windows { dx12_graphics: false };
const DX12: Backends = Backends::DX12;
const GL: Backends = Backends::GL;
const BOTH: Backends = Backends::DX12.union(Backends::GL);
const LOADS: Answer = Answer::Loads { adapter: true };
const DIED: Answer = Answer::Died(Some(0xc000_0005_u32.cast_signed()));
const STUCK: Answer = Answer::Stuck(Duration::from_secs(10));

fn unasked() -> Answer {
    Answer::Unasked("no such file".into())
}

struct Run {
    starts: Vec<Backends>,
    /// How many times the driver was tried.
    asked: usize,
    failure: Option<Failure>,
    result: eframe::Result,
    record: String,
}

/// An app on `platform` with `WGPU_BACKEND` as `chosen`, where the DirectX 12 probe `found` that and
/// the copy that tries OpenGL gives `answer`. No start finds graphics, so all there are get made.
fn run(platform: Platform, chosen: Option<Backends>, found: &[Dx12Adapter], answer: Option<Answer>) -> Run {
    let enabled = if platform == Platform::Other { LINUX_BUILD } else { WINDOWS_BUILD };
    run_configured(enabled, answer, |options| configured(options, platform, enabled, chosen, None, |_| found.to_vec()))
}

fn run_configured(enabled: Backends, answer: Option<Answer>, configure: impl FnOnce(&mut NativeOptions) -> launch::Configured) -> Run {
    let asked = Rc::new(Cell::new(0));
    let count = Rc::clone(&asked);
    let try_opengl = answer.map(|answer| {
        Box::new(move || {
            count.set(count.get() + 1);
            answer
        }) as launch::TryOpenGl
    });
    let folder = Folder::new();
    let record = Rc::new(Record::start(Some(folder.file()), "Test App"));
    let mut starts = Vec::new();
    let (result, failure) = start(
        "Test App",
        NativeOptions::default(),
        Box::new(|_| Ok(Box::new(Blank))),
        Build { enabled, try_opengl },
        configure,
        |_, options, _| {
            starts.push(backends_of(&options));
            Err(graphics_error("no luck"))
        },
        &record,
    );
    let record = std::fs::read_to_string(folder.file()).expect("the record");
    Run { starts, asked: asked.get(), failure, result, record }
}

#[test]
fn an_opengl_that_loads_or_is_not_known_changes_no_start() {
    for (platform, found, expected) in
        [(WINDOWS, &[GPU, WARP][..], &[DX12, GL][..]), (WINDOWS, &[WARP], &[BOTH, DX12]), (WINDOWS, &[], &[GL, DX12]), (X86, &[], &[GL])]
    {
        let without = run(platform, None, found, None);
        assert_eq!((without.starts.as_slice(), without.asked), (expected, 0), "{found:?}: an app with no probe");
        assert!(!without.record.contains("OpenGL driver"), "{}", without.record);
        for answer in [LOADS, Answer::Loads { adapter: false }, unasked()] {
            let run = run(platform, None, found, Some(answer.clone()));
            assert_eq!((run.starts.as_slice(), run.asked), (expected, 1), "{platform:?} {found:?} {answer:?}");
            assert_eq!(run.failure, without.failure, "{platform:?} {found:?} {answer:?}");
        }
    }
}

#[test]
fn an_opengl_that_does_not_load_is_in_no_start_and_in_the_list_of_what_was_tried() {
    for (platform, found, expected, tried) in [
        // The first decision had it.
        (WINDOWS, &[WARP][..], &[DX12][..], &[GL, DX12][..]),
        (WINDOWS, &[], &[DX12], &[GL, DX12]),
        // Only the second start wanted it, and there is no other.
        (WINDOWS, &[GPU, WARP], &[DX12], &[DX12, GL]),
        // Nothing else draws in a 32-bit build.
        (X86, &[], &[], &[GL]),
    ] {
        for answer in [DIED, STUCK, Answer::Died(None), Answer::Died(Some(0))] {
            let run = run(platform, None, found, Some(answer.clone()));
            assert_eq!((run.starts.as_slice(), run.asked), (expected, 1), "{platform:?} {found:?} {answer:?}");
            let failure = run.failure.expect("nothing opened");
            assert_eq!(failure.attempts.iter().map(|attempt| attempt.backends).collect::<Vec<_>>(), tried, "{found:?} {answer:?}");
            assert!(!failure.chosen_by_user);
            assert!(matches!(run.result, Err(eframe::Error::Wgpu(_))), "the exit code is a failure: {:?}", run.result);
        }
    }
}

#[test]
fn the_driver_is_not_tried_where_opengl_is_not_the_librarys_choice() {
    for chosen in [GL, BOTH, DX12] {
        let run = run(WINDOWS, Some(chosen), &[WARP], Some(DIED));
        assert_eq!((run.starts, run.asked), (vec![chosen], 0), "WGPU_BACKEND chose");
    }
    let elsewhere = run(Platform::Other, None, &[], Some(DIED));
    assert_eq!((elsewhere.starts.len(), elsewhere.asked), (1, 0), "off Windows");
    let own_instance = run_configured(WINDOWS_BUILD, Some(DIED), |options| {
        set_backends(options, Backends::empty());
        launch::Configured { choice: None, chosen_by_user: false }
    });
    assert_eq!((own_instance.starts.len(), own_instance.asked), (1, 0), "an app with an instance of its own");
}

/// Nearly every computer.
#[test]
fn a_window_that_opens_on_a_gpu_of_directx_12_never_tries_the_driver() {
    let try_opengl: Option<launch::TryOpenGl> = Some(Box::new(|| panic!("the driver was tried")));
    let (result, failure) = start(
        "Test App",
        NativeOptions::default(),
        Box::new(|_| Ok(Box::new(Blank))),
        Build { enabled: WINDOWS_BUILD, try_opengl },
        |options| configured(options, WINDOWS, WINDOWS_BUILD, None, None, |_| vec![GPU, WARP]),
        |_, _, _| Ok(()),
        &Rc::new(Record::start(None, "Test App")),
    );
    assert!(result.is_ok() && failure.is_none());
}

#[test]
fn the_record_has_the_answer_in_one_line_before_the_start_it_decides() {
    for (answer, line) in [
        (LOADS, "it loads ("),
        (Answer::Loads { adapter: false }, "nothing failed, and it has no adapter ("),
        (DIED, "it ended the copy (exit code 0xc0000005); OpenGL is left out ("),
        (Answer::Died(Some(101)), "it ended the copy (exit code 101); OpenGL is left out ("),
        (STUCK, "still loading after 10s, and the copy was ended; OpenGL is left out ("),
        (unasked(), "not known, the copy did not run (no such file); OpenGL stays ("),
    ] {
        let record = run(WINDOWS, None, &[WARP], Some(answer)).record;
        let lines: Vec<_> = record.lines().collect();
        let place = lines.iter().position(|written| written.starts_with(&format!("OpenGL driver, tried in a copy of the app: {line}")));
        let place = place.unwrap_or_else(|| panic!("no {line:?} in {record}"));
        assert!(lines[place].ends_with(" ms)"), "{record}");
        assert!(lines[place + 1].starts_with("Start 1: DirectX 12"), "{record}");
        assert_eq!(record.matches("OpenGL driver").count(), 1, "{record}");
    }
    let record = run(X86, None, &[], Some(DIED)).record;
    assert!(record.ends_with("\nNo start: nothing is left to draw the window\n"), "{record}");
}

#[test]
fn the_message_says_what_became_of_opengl() {
    for (platform, found, answer, listed) in [
        (WINDOWS, &[WARP][..], DIED, "- OpenGL: the video driver ended the process that loaded it (exit code 0xc0000005)\n- DirectX 12: "),
        (WINDOWS, &[WARP], STUCK, "- OpenGL: the video driver did not finish loading in 10s\n- DirectX 12: "),
        (X86, &[], DIED, "- OpenGL: the video driver ended the process that loaded it (exit code 0xc0000005)\n\nUpdating the video driver"),
    ] {
        let failure = run(platform, None, found, Some(answer)).failure.expect("nothing opened");
        let message = notice::body(&FailureText::default(), "Test App", WINDOWS_BUILD, &failure, None);
        assert!(message.contains(&format!("What was tried:\n{listed}")), "{message}");
        assert!(!message.contains("WGPU_BACKEND"), "nothing is left to choose by hand: {message}");
    }
}

#[test]
fn only_the_argument_alone_is_a_request() {
    let asks = |args: &[&str]| is_request(args.iter().map(OsString::from));
    assert!(asks(&[FLAG]));
    for args in [&[][..], &["--version"], &[FLAG, "a file.txt"], &["a file.txt", FLAG], &[FLAG, FLAG], &["--probe-opengl-driver=1"]] {
        assert!(!asks(args), "{args:?}");
    }
}

#[test]
fn only_a_copy_that_got_to_the_end_answers_for_the_driver() {
    assert_eq!(Answer::of_exit(Some(LOADED)), LOADS);
    assert_eq!(Answer::of_exit(Some(LOADED_NO_ADAPTER)), Answer::Loads { adapter: false });
    // 0 and 2 are what an app that opened, or refused the argument, ends with.
    for code in [None, Some(0), Some(1), Some(2), Some(101), Some(0xc000_0005_u32.cast_signed())] {
        assert_eq!(Answer::of_exit(code), Answer::Died(code));
    }
}

/// Copies that are this test program, told what to do by their environment.
#[cfg(windows)]
mod copies {
    use super::*;
    use crate::graphics::{
        answer_opengl_probe,
        opengl::{GUARD, OpenGlProbe, ask},
    };
    use std::{fs::File, io::Write, os::windows::fs::OpenOptionsExt, path::Path, process::Command, time::Instant};

    const ROLE: &str = "CRAFT_PLATFORM_TEST_COPY";
    const HELD: &str = "CRAFT_PLATFORM_TEST_COPY_HOLDS";
    /// Of a test that waits for the end of a copy that does end.
    const PLENTY: Duration = Duration::from_secs(60);

    fn copy(role: &str) -> Command {
        let mut command = Command::new(std::env::current_exe().expect("this program"));
        command.args(["--exact", "graphics::opengl_tests::copies::a_copy"]).env(ROLE, role);
        command
    }

    /// What the copies run; nothing in any other run.
    #[test]
    fn a_copy() {
        let Ok(role) = std::env::var(ROLE) else { return };
        match role.as_str() {
            "loads" => std::process::exit(LOADED),
            "has no adapter" => std::process::exit(LOADED_NO_ADAPTER),
            "faults" => std::process::exit(0xc000_0005_u32.cast_signed()),
            "aborts" => std::process::abort(),
            // An app that opened in the place of the copy, and got as far as its own probe.
            "is the app" => {
                let refused = matches!(answer_opengl_probe().ask(), Answer::Unasked(_));
                std::process::exit(if refused { 40 } else { 41 });
            }
            "hangs" => {
                // Nobody else opens the file while this process lives.
                let held = std::env::var_os(HELD).expect("the file");
                let mut held = File::options().write(true).create_new(true).share_mode(0).open(held).expect("the file");
                held.write_all(b"held").expect("the file");
                std::thread::sleep(PLENTY);
            }
            role => panic!("no such role: {role}"),
        }
    }

    #[test]
    fn a_copy_that_ends_answers_with_its_exit_code() {
        for (role, answer) in [
            ("loads", LOADS),
            ("has no adapter", Answer::Loads { adapter: false }),
            ("faults", DIED),
            // `abort` is a fast fail: STATUS_STACK_BUFFER_OVERRUN.
            ("aborts", Answer::Died(Some(0xc000_0409_u32.cast_signed()))),
            // A panic.
            ("", Answer::Died(Some(101))),
        ] {
            assert_eq!(ask(&mut copy(role), PLENTY), answer, "{role:?}");
        }
    }

    #[test]
    fn a_copy_that_hangs_is_ended_at_the_deadline() {
        let folder = Folder::new();
        let held = folder.file().with_file_name("held");
        std::fs::create_dir_all(held.parent().expect("a folder")).expect("a folder");
        let deadline = Duration::from_secs(5);
        let started = Instant::now();
        let answer = ask(copy("hangs").env(HELD, &held), deadline);
        let took = started.elapsed();
        assert_eq!(answer, Answer::Stuck(deadline));
        assert!(took >= deadline && took < deadline + Duration::from_secs(5), "{took:?}");
        assert_eq!(std::fs::read(&held).expect("the copy is still there, or never ran"), b"held");
    }

    #[test]
    fn a_copy_that_does_not_start_says_nothing_of_the_driver() {
        let answer = ask(&mut Command::new(Path::new("Z:/no such folder/no such program.exe")), PLENTY);
        assert!(matches!(answer, Answer::Unasked(_)), "{answer:?}");
        assert_eq!(answer.refusal(), None);
    }

    #[test]
    fn whatever_opens_in_the_place_of_the_copy_starts_no_other() {
        assert_eq!(ask(&mut copy("is the app"), PLENTY), Answer::Died(Some(40)));
        assert!(matches!(OpenGlProbe { inside: true }.ask(), Answer::Unasked(_)));
        assert!(std::env::var_os(GUARD).is_none() && !answer_opengl_probe().inside, "this process is no copy");
    }
}

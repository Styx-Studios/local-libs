//! When the message box appears and what it says. None appears here.

use super::{
    launch::{Attempt, Failure},
    launch_tests::{LINUX_BUILD, MAC_BUILD, WINDOWS_BUILD},
    notice::{FailureText, Place, body, filled, names, place, tell},
    *,
};
use std::{cell::RefCell, path::Path};

fn failure(attempts: &[(Backends, &str)], chosen_by_user: bool) -> Failure {
    let attempts = attempts.iter().map(|(backends, error)| Attempt { backends: *backends, error: (*error).into() }).collect();
    Failure { attempts, chosen_by_user }
}

#[test]
fn the_box_appears_only_to_a_person_at_a_windows_desktop() {
    for windows in [true, false] {
        for terminal in [true, false] {
            for automated in [true, false] {
                let expected = if windows && !terminal && !automated { Place::MessageBox } else { Place::Stderr };
                assert_eq!(place(windows, terminal, automated), expected, "windows {windows}, terminal {terminal}, automated {automated}");
            }
        }
    }
}

#[test]
fn the_message_goes_to_one_place_only() {
    for (at, in_box) in [(Place::MessageBox, true), (Place::Stderr, false)] {
        let (boxes, mut stderr) = (RefCell::new(Vec::new()), Vec::new());
        tell(at, "The title", "The body", |title, body| boxes.borrow_mut().push((title.to_owned(), body.to_owned())), &mut stderr);
        let written = String::from_utf8(stderr).expect("text");
        if in_box {
            assert_eq!(*boxes.borrow(), [("The title".to_owned(), "The body".to_owned())]);
            assert_eq!(written, "");
        } else {
            assert!(boxes.borrow().is_empty());
            assert_eq!(written, "The title\n\nThe body\n");
        }
    }
}

#[test]
fn the_message_says_what_failed_what_was_tried_and_the_way_out() {
    let failed = failure(&[(Backends::DX12, "no device"), (Backends::GL, "no adapter")], false);
    let record = Path::new("C:/Users/x/AppData/Roaming/app/graphics.log");
    let message = body(&FailureText::default(), "Local App", WINDOWS_BUILD, &failed, Some(record));
    let expected = "\
Local App did not open: none of the graphics drivers of this computer could draw its window.

What was tried:
- DirectX 12: no device
- OpenGL: no adapter

Updating the video driver, from the maker of the graphics card or through Windows Update, usually solves this.

";
    assert!(message.starts_with(expected), "{message}");
    assert!(message.contains("set the environment variable WGPU_BACKEND to one of ") && message.contains("open Local App again"), "{message}");
    assert!(message.ends_with(&format!("\n\nThe details are in this file:\n{}", record.display())), "{message}");
    assert!(!message.contains('{'), "a placeholder was left: {message}");
}

#[test]
fn a_choice_of_the_user_is_what_the_message_tells_them_to_undo() {
    let message = body(&FailureText::default(), "Local App", WINDOWS_BUILD, &failure(&[(Backends::GL, "no adapter")], true), None);
    assert!(message.contains("Remove it and open Local App again"), "{message}");
    assert!(!message.contains("To choose the graphics by hand"), "{message}");
    assert!(!message.contains("this file"), "no record, no path: {message}");
}

#[test]
fn an_apps_own_text_replaces_every_line() {
    let own = FailureText {
        title: "O {app} não abriu".into(),
        summary: "resumo do {app}".into(),
        tried: "tentativas".into(),
        driver: "driver".into(),
        by_hand: "à mão: {backends}".into(),
        chosen: "escolhido".into(),
        record: "registro".into(),
    };
    let failed = failure(&[(Backends::DX12, "erro")], false);
    let by_hand = filled("{backends}", "", WINDOWS_BUILD);
    let message = body(&own, "Local Keys", WINDOWS_BUILD, &failed, Some(Path::new("arquivo.log")));
    assert_eq!(message, format!("resumo do Local Keys\n\ntentativas\n- DirectX 12: erro\n\ndriver\n\nà mão: {by_hand}\n\nregistro\narquivo.log"));
    assert_eq!(filled(&own.title, "Local Keys", WINDOWS_BUILD), "O Local Keys não abriu");
    let chosen = body(&own, "Local Keys", WINDOWS_BUILD, &failure(&[(Backends::DX12, "erro")], true), None);
    assert!(chosen.ends_with("\n\nescolhido"), "{chosen}");
}

#[test]
fn an_error_takes_one_short_line() {
    let long = format!("first line\n  second\tline {}", "x".repeat(1000));
    let message = body(&FailureText::default(), "Local App", WINDOWS_BUILD, &failure(&[(Backends::DX12, &long)], false), None);
    let line = message.lines().find(|line| line.starts_with("- DirectX 12: ")).expect("the attempt");
    assert!(line.starts_with("- DirectX 12: first line second line xxx") && line.ends_with('…'), "{line}");
    assert!(line.chars().count() < 260, "{} characters", line.chars().count());
}

#[test]
fn backends_have_the_names_people_know() {
    assert_eq!(names(Backends::DX12), "DirectX 12");
    assert_eq!(names(Backends::DX12 | Backends::GL), "DirectX 12, OpenGL");
    assert_eq!(names(Backends::VULKAN | Backends::GL), "Vulkan, OpenGL");
    assert_eq!(names(Backends::METAL), "Metal");
    assert_eq!(names(Backends::empty()), "default", "an app that brings its own instance");
}

#[test]
fn the_values_offered_by_hand_are_ones_the_build_takes() {
    for (enabled, expected) in [(WINDOWS_BUILD, "dx12, gl, vulkan"), (LINUX_BUILD, "vulkan, gl"), (MAC_BUILD, "metal")] {
        assert_eq!(filled("{backends}", "", enabled), expected);
        for value in expected.split(", ") {
            assert!(env::named_backends(value, enabled).is_some(), "{value:?} of {expected:?}");
        }
    }
}

#[test]
fn no_system_gets_a_message_with_a_blank_in_it() {
    let enabled = eframe::wgpu::Instance::enabled_backend_features();
    for enabled in [WINDOWS_BUILD, LINUX_BUILD, MAC_BUILD, enabled] {
        assert!(!filled("{backends}", "", enabled).is_empty(), "{enabled:?}: nothing to choose by hand");
        for tried in [enabled, Backends::empty()] {
            let message = body(&FailureText::default(), "Local App", enabled, &failure(&[(tried, "no adapter")], false), None);
            assert!(!message.contains("- -") && !message.contains("- :") && !message.contains("{"), "{message}");
        }
    }
}

#[test]
fn every_line_goes_through_the_apps_catalog() {
    let english = FailureText::default();
    let FailureText { title, summary, tried, driver, by_hand, chosen, record } = english.clone().translated(|source| format!("[{source}]"));
    let expected = [&english.title, &english.summary, &english.tried, &english.driver, &english.by_hand, &english.chosen, &english.record];
    assert_eq!([title, summary, tried, driver, by_hand, chosen, record], expected.map(|source| format!("[{source}]")));
}

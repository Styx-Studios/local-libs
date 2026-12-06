use egui::accesskit::Role;
use egui_kittest::Harness;

use super::{Options, unreachable};

fn harness(ui: impl FnMut(&mut egui::Ui) + 'static) -> Harness<'static> {
    let mut harness = Harness::builder().with_size(egui::vec2(400.0, 300.0)).build_ui(ui);
    harness.run();
    harness
}

/// A hand-drawn control: it reports a role and a name, and never takes focus.
fn drawn_by_hand(ui: &mut egui::Ui, role: Role) {
    let (_, response) = ui.allocate_exact_size(egui::vec2(80.0, 20.0), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(role, true, "Drawn by hand"));
}

#[derive(Default)]
struct Form {
    name: String,
    agree: bool,
}

/// Standard widgets all take focus: nothing to report.
#[test]
fn a_screen_of_standard_widgets_passes() {
    let mut form = Form::default();
    let mut h = harness(move |ui| {
        let label = ui.label("Name");
        ui.text_edit_singleline(&mut form.name).labelled_by(label.id);
        ui.checkbox(&mut form.agree, "I agree");
        let _ = ui.button("Save");
    });
    assert_eq!(unreachable(&mut h, &Options::default()), Vec::new());
}

/// A control that reports a role but never takes focus is out of the keyboard's reach.
#[test]
fn a_control_that_takes_no_focus_is_unreachable() {
    let mut h = harness(|ui| {
        let _ = ui.button("First");
        drawn_by_hand(ui, Role::Button);
        let _ = ui.button("Last");
    });
    let found = unreachable(&mut h, &Options::default());
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].role, found[0].name.as_str()), (Role::Button, "Drawn by hand"));
}

/// A disabled control is skipped by Tab, and that is not a finding.
#[test]
fn a_disabled_control_is_not_expected_in_the_walk() {
    let mut h = harness(|ui| {
        let _ = ui.button("First");
        ui.add_enabled(false, egui::Button::new("Off"));
        let _ = ui.button("Last");
    });
    assert_eq!(unreachable(&mut h, &Options::default()), Vec::new());
}

/// A role taken out of the walk is not reported; the others still are.
#[test]
fn an_exception_leaves_only_its_role_out() {
    let mut h = harness(|ui| {
        drawn_by_hand(ui, Role::ListBoxOption);
        drawn_by_hand(ui, Role::Slider);
    });
    let found = unreachable(&mut h, &Options::default().without_tab(&[Role::ListBoxOption]));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].role, Role::Slider);
}

/// A screen with nothing to focus closes the walk at once instead of pressing Tab to the limit.
#[test]
fn a_screen_without_controls_passes() {
    let mut h = harness(|ui| {
        ui.label("Nothing to do here");
    });
    assert_eq!(unreachable(&mut h, &Options::default()), Vec::new());
}

/// Focus that only ever lands on the same stop closes the walk on the second press.
#[test]
fn a_single_stop_closes_the_walk() {
    let mut h = harness(|ui| {
        let _ = ui.button("Only");
    });
    assert_eq!(unreachable(&mut h, &Options { max_tabs: 3, ..Options::default() }), Vec::new());
}

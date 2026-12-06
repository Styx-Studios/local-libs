use egui::accesskit::Role;
use egui_kittest::Harness;

use super::{Options, Problem, check, unnamed, unreachable};

fn harness(ui: impl FnMut(&mut egui::Ui) + 'static) -> Harness<'static> {
    let mut harness = Harness::builder().with_size(egui::vec2(400.0, 300.0)).build_ui(ui);
    harness.run_steps(2);
    harness
}

#[derive(Default)]
struct Form {
    name: String,
    notes: String,
    agree: bool,
}

/// Labelled controls, each reachable: nothing to report.
#[test]
fn a_well_formed_screen_passes() {
    let mut form = Form::default();
    let mut h = harness(move |ui| {
        let label = ui.label("Name");
        ui.text_edit_singleline(&mut form.name).labelled_by(label.id);
        ui.checkbox(&mut form.agree, "I agree");
        let _ = ui.button("Save");
    });
    assert_eq!(check(&mut h, &Options::default()), Vec::new());
}

/// A text field with no label and no `labelled_by` is reported, with its role.
#[test]
fn a_field_without_a_label_is_unnamed() {
    let mut form = Form::default();
    let h = harness(move |ui| {
        ui.label("Notes");
        ui.text_edit_singleline(&mut form.notes);
        let _ = ui.button("Save");
    });
    let found = unnamed(&h, &Options::default());
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].problem, found[0].role), (Problem::Unnamed, Role::TextInput));
}

/// A button with an icon and no text has no name either.
#[test]
fn an_icon_button_without_text_is_unnamed() {
    let h = harness(|ui| {
        let _ = ui.button("");
    });
    let found = unnamed(&h, &Options::default());
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].role, Role::Button);
}

/// A hand-drawn control that reports a role but never takes focus is out of the keyboard's reach.
#[test]
fn a_control_that_takes_no_focus_is_unreachable() {
    let mut h = harness(|ui| {
        let _ = ui.button("First");
        let (_, response) = ui.allocate_exact_size(egui::vec2(80.0, 20.0), egui::Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Drawn by hand"));
        let _ = ui.button("Last");
    });
    let found = unreachable(&mut h, &Options::default());
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].problem, found[0].name.as_str()), (Problem::Unreachable, "Drawn by hand"));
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

/// A role taken out of the walk still needs a name.
#[test]
fn an_exception_to_the_walk_keeps_the_name_check() {
    let mut h = harness(|ui| {
        let (_, response) = ui.allocate_exact_size(egui::vec2(80.0, 20.0), egui::Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, ""));
    });
    let options = Options::default().without_tab(&[Role::Button]);
    let found = check(&mut h, &options);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].problem, Problem::Unnamed);
}

/// A screen with nothing to focus closes the walk at once instead of pressing Tab to the limit.
#[test]
fn a_screen_without_controls_passes() {
    let mut h = harness(|ui| {
        ui.label("Nothing to do here");
    });
    assert_eq!(check(&mut h, &Options::default()), Vec::new());
}

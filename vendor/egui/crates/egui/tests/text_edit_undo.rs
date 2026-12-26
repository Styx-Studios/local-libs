//! The undo history of a [`TextEdit`] belongs to the text the widget edited: when the application
//! puts another text behind the same id, `Ctrl+Z` must not bring the old one into it.

use egui::{
    Context, DragValue, Event, Id, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Sense,
    TextEdit, Ui, ViewportBuilder, ViewportId, pos2, text_edit::TextEditState, vec2,
};

/// One text field whose text, focus and presence the test controls, two seconds apart per frame
/// (long enough for a text that did not change to become an undo point).
struct Field {
    ctx: Context,
    id: Id,
    viewport: ViewportId,
    text: String,
    password: bool,
    focus: bool,
    time: f64,
}

impl Field {
    fn new(text: &str) -> Self {
        Self {
            ctx: Context::default(),
            id: Id::unique("undo-field"),
            viewport: ViewportId::ROOT,
            text: text.to_owned(),
            password: false,
            focus: true,
            time: 0.0,
        }
    }

    /// A frame whose content is `run_ui`, which may run more than once.
    fn run(&mut self, events: Vec<Event>, mut run_ui: impl FnMut(&mut Self, &mut Ui)) {
        self.time += 2.0;
        let ctx = self.ctx.clone();
        let input = RawInput {
            viewport_id: self.viewport,
            viewports: core::iter::once((self.viewport, Default::default())).collect(),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| run_ui(self, ui));
        output.textures_delta.clear();
    }

    fn show(&mut self, ui: &mut Ui) {
        let id = self.id;
        if self.focus {
            ui.memory_mut(|mem| mem.request_focus(id));
        } else {
            ui.memory_mut(|mem| mem.surrender_focus(id));
        }
        self.show_as_is(ui);
    }

    /// Shows the field without touching the focus.
    fn show_as_is(&mut self, ui: &mut Ui) {
        let edit = TextEdit::singleline(&mut self.text)
            .id(self.id)
            .password(self.password)
            .cursor_at_end(true);
        ui.add(edit);
    }

    fn frame(&mut self, events: Vec<Event>) -> &str {
        self.run(events, |field, ui| field.show(ui));
        &self.text
    }

    /// Types `typed` in the focused field and waits until it is an undo point.
    fn type_text(&mut self, typed: &str) {
        self.focus = true;
        self.frame(vec![]);
        self.frame(vec![Event::Text(typed.to_owned())]);
        self.frame(vec![]);
    }

    /// Erases the whole text, as the person would.
    fn erase(&mut self) {
        self.frame(vec![
            key(Key::A, Modifiers::COMMAND),
            key(Key::Backspace, Modifiers::NONE),
        ]);
    }

    /// Leaves the field and shows it without the focus.
    fn leave(&mut self) {
        self.focus = false;
        self.frame(vec![]);
    }

    fn undo(&mut self) -> &str {
        self.focus = true;
        self.frame(vec![undo()])
    }

    fn redo(&mut self) -> &str {
        self.focus = true;
        self.frame(vec![key(Key::Y, Modifiers::COMMAND)])
    }

    /// Is there nothing in the history, neither the first point nor a change not yet a point?
    fn history_is_empty(&self) -> bool {
        let undoer = TextEditState::load(&self.ctx, self.id)
            .expect("the field stored its state")
            .undoer();
        !undoer.is_in_flux() && format!("{undoer:?}") == "Undoer { undo count: 0, redo count: 0 }"
    }
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn undo() -> Event {
    key(Key::Z, Modifiers::COMMAND)
}

fn set_value(id: Id, value: &str) -> Event {
    Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
        action: egui::accesskit::Action::SetValue,
        target_node: id.accesskit_id(),
        target_tree: egui::accesskit::TreeId::ROOT,
        data: Some(egui::accesskit::ActionData::Value(value.into())),
    })
}

#[test]
fn a_text_switched_without_the_focus_leaves_nothing_to_undo_or_redo() {
    let mut field = Field::new("note A");
    field.type_text(" typed");
    assert_eq!(field.undo(), "note A", "undo works while the text stays");
    assert_eq!(field.redo(), "note A typed");
    field.undo();
    field.leave();

    field.text = "note B".to_owned();
    assert_eq!(field.redo(), "note B");
    field.leave();
    field.text = "note C".to_owned();
    field.frame(vec![]);
    field.focus = true;
    field.frame(vec![]);
    assert_eq!(field.undo(), "note C");
    assert_eq!(field.undo(), "note C");
    assert_eq!(field.redo(), "note C");
}

#[test]
fn undo_in_the_frame_the_focus_arrives_finds_nothing_of_another_text() {
    let mut field = Field::new("note A");
    field.type_text(" typed");
    field.leave();
    field.text = "note B".to_owned();
    assert_eq!(field.undo(), "note B");
}

#[test]
fn a_text_switched_while_the_field_was_not_shown_leaves_nothing_to_undo() {
    let mut field = Field::new("note A");
    field.type_text(" typed");
    field.run(vec![], |_, _| {});
    field.text = "note B".to_owned();
    assert_eq!(field.undo(), "note B");
}

#[test]
fn a_text_switched_in_a_pass_without_the_field_leaves_nothing_to_undo_even_with_the_focus_kept() {
    let mut field = Field::new("note A");
    field.type_text(" typed");
    field.run(vec![], |field, ui| {
        // Another widget under the same id keeps the focus, as the button of a `DragValue` does.
        ui.interact(
            Rect::from_min_size(Pos2::ZERO, vec2(10.0, 10.0)),
            field.id,
            Sense::click(),
        );
    });
    assert!(field.ctx.memory(|mem| mem.has_focus(field.id)));
    field.text = "note B".to_owned();
    field.run(vec![undo()], |field, ui| {
        assert!(ui.memory(|mem| mem.has_focus(field.id)));
        field.show_as_is(ui);
    });
    assert_eq!(field.text, "note B");
}

/// `Enter` gives the focus up inside the field; the application moves on to the next item and
/// asks for the focus again before the pass ends, so the field is never shown without it.
#[test]
fn a_text_switched_on_enter_with_the_focus_asked_again_leaves_nothing_to_undo() {
    let mut field = Field::new("cell A1");
    field.type_text(" typed");
    field.run(vec![key(Key::Enter, Modifiers::NONE)], |field, ui| {
        field.show_as_is(ui);
        assert!(!ui.memory(|mem| mem.has_focus(field.id)));
        field.text = "cell A2".to_owned();
        ui.memory_mut(|mem| mem.request_focus(field.id));
    });
    assert_eq!(field.undo(), "cell A2");
}

/// The focus given up after the field was shown, and asked again before it is shown next.
#[test]
fn a_text_switched_between_two_passes_with_the_focus_moving_leaves_nothing_to_undo() {
    let mut field = Field::new("note A");
    field.type_text(" typed");
    field.run(vec![], |field, ui| {
        field.show_as_is(ui);
        ui.memory_mut(|mem| mem.surrender_focus(field.id));
    });
    field.text = "note B".to_owned();
    assert_eq!(field.undo(), "note B");
}

/// A list drawn before the field switches the item on the click that takes the focus from the field:
/// the field still handles that pass's events with the focus, over the new text.
#[test]
fn a_text_switched_by_the_click_that_takes_the_focus_leaves_nothing_to_undo() {
    let mut field = Field::new("note A");
    field.type_text(" typed");
    let away = pos2(390.0, 290.0);
    let button = |pressed| Event::PointerButton {
        pos: away,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    field.run(
        vec![Event::PointerMoved(away), button(true)],
        |field, ui| field.show_as_is(ui),
    );
    field.time -= 1.9; // A click is quick.
    field.run(vec![button(false)], |field, ui| {
        assert!(ui.memory(|mem| mem.has_focus(field.id)));
        if ui.input(|i| i.pointer.any_click()) {
            field.text = "note B".to_owned();
        }
        field.show_as_is(ui);
        assert!(!ui.memory(|mem| mem.has_focus(field.id)));
    });
    assert_eq!(field.text, "note B");
    assert_eq!(field.undo(), "note B");
}

/// The same, with the focus gone (or the field no longer shown) only in the next pass.
#[test]
fn a_text_switched_in_the_last_pass_with_the_focus_leaves_nothing_to_undo() {
    for shown_without_the_focus in [true, false] {
        let mut field = Field::new("note A");
        field.type_text(" typed");
        field.text = "note B".to_owned();
        field.frame(vec![]);
        if shown_without_the_focus {
            field.leave();
        } else {
            field.run(vec![], |_, _| {});
        }
        assert_eq!(field.undo(), "note B", "{shown_without_the_focus}");
    }
}

#[test]
fn undo_after_a_switch_goes_back_to_the_new_text() {
    let mut field = Field::new("note A");
    field.type_text(" typed");
    field.leave();
    field.text = "note B".to_owned();
    // Typed in the very frame the focus arrives.
    field.focus = true;
    assert_eq!(field.frame(vec![Event::Text("!".to_owned())]), "note B!");
    assert_eq!(field.undo(), "note B");
    assert_eq!(field.undo(), "note B");
    assert_eq!(field.redo(), "note B!");
}

#[test]
fn the_same_text_keeps_its_history() {
    let mut field = Field::new("note A");
    field.type_text(" typed");
    field.leave();
    field.frame(vec![]);
    field.focus = true;
    field.frame(vec![]);
    field.run(vec![], |_, _| {});
    assert_eq!(field.undo(), "note A");
    field.leave();
    assert_eq!(field.text, "note A");
}

#[test]
fn a_change_by_the_application_keeps_the_history_while_the_focus_stays() {
    let mut field = Field::new("");
    field.type_text("1234");
    field.text = "12:34".to_owned();
    field.frame(vec![]);
    assert_eq!(field.frame(vec![]), "12:34");
    assert_eq!(field.undo(), "1234");
    assert_eq!(field.undo(), "");
    // Leaving after it, the text still is the one the field left.
    assert_eq!(field.redo(), "1234");
    field.text = "12:34".to_owned();
    field.frame(vec![]);
    field.frame(vec![]);
    field.leave();
    assert_eq!(field.undo(), "1234");
}

#[test]
fn clear_undoer_is_for_a_switch_with_the_focus_kept() {
    let mut field = Field::new("note A");
    field.type_text(" typed");
    field.text = "note B".to_owned();
    let mut state = TextEditState::load(&field.ctx, field.id).expect("stored");
    state.clear_undoer();
    state.store(&field.ctx, field.id);
    assert_eq!(field.undo(), "note B");
}

#[test]
fn a_discarded_pass_keeps_the_history() {
    let mut field = Field::new("note A");
    field.type_text(" typed");
    let discard_first = |field: &mut Field, events, change: Option<&str>| {
        let mut passes = 0;
        field.run(events, |field, ui| {
            field.show(ui);
            passes += 1;
            if passes == 1 {
                ui.ctx().request_discard("test");
                if let Some(change) = change {
                    field.text = change.to_owned();
                }
            }
        });
        assert_eq!(passes, 2);
    };
    discard_first(&mut field, vec![], None);
    // The application changes the text in the discarded pass, with the focus kept.
    discard_first(&mut field, vec![], Some("note A TYPED"));
    field.frame(vec![]);
    assert_eq!(field.undo(), "note A typed");
    assert_eq!(field.undo(), "note A");

    // The focus arrives in a pass that is discarded: once is enough for the other text's history,
    // and what is typed in it can be undone in the next.
    field.leave();
    field.text = "note B".to_owned();
    field.focus = true;
    discard_first(&mut field, vec![Event::Text("!".to_owned())], None);
    assert_eq!(field.text, "note B!");
    assert_eq!(field.undo(), "note B");
}

#[test]
fn a_password_field_drops_its_history_when_it_loses_the_focus() {
    let mut field = Field::new("");
    field.password = true;
    field.type_text("hunter2");
    assert_eq!(field.undo(), "", "undo works while the focus stays");
    assert_eq!(field.redo(), "hunter2");
    assert!(!field.history_is_empty());

    field.leave();
    assert!(field.history_is_empty());
    assert_eq!(field.undo(), "hunter2", "even with the same text");

    // In the same pass, when the field itself gives the focus up.
    field.frame(vec![Event::Text("!".to_owned())]);
    assert!(!field.history_is_empty());
    field.run(vec![key(Key::Enter, Modifiers::NONE)], |field, ui| {
        field.show_as_is(ui);
    });
    assert!(field.history_is_empty());

    // Typed just before leaving.
    field.focus = true;
    field.frame(vec![]);
    field.frame(vec![Event::Text("?".to_owned())]);
    field.leave();
    assert!(field.history_is_empty());

    // Emptied by the application, as a lock screen does.
    field.text.clear();
    assert_eq!(field.undo(), "");
}

#[test]
fn a_password_field_that_vanished_with_the_focus_comes_back_without_history() {
    let mut field = Field::new("");
    field.password = true;
    field.type_text("hunter2");
    field.erase();
    assert_eq!(field.text, "", "the field left the text empty itself");
    field.run(vec![], |_, _| {});
    assert_eq!(field.undo(), "");
}

#[test]
fn revealing_a_password_does_not_bring_its_history_back() {
    let mut field = Field::new("");
    field.password = true;
    field.type_text("hunter2");
    field.erase();
    assert_eq!(field.text, "");
    // The dialog closed with the focus in the field. It opens for another entry, whose password
    // is empty too, already revealed.
    field.run(vec![], |_, _| {});
    field.password = false;
    assert_eq!(field.undo(), "");

    // The other way around: typed revealed, and back hidden.
    field.type_text("abc");
    field.erase();
    field.run(vec![], |_, _| {});
    field.password = true;
    assert_eq!(field.undo(), "");
    field.password = false;
    field.leave();

    // Hidden and revealed again without the focus.
    field.type_text("abc");
    field.leave();
    field.password = true;
    field.frame(vec![]);
    assert!(field.history_is_empty());
    field.password = false;
    field.frame(vec![]);
    assert_eq!(field.undo(), "abc");
}

#[test]
fn a_password_revealed_with_the_focus_kept_can_still_be_undone_until_it_is_left() {
    let mut field = Field::new("");
    field.password = true;
    field.type_text("hunter2");
    field.password = false;
    field.frame(vec![]);
    assert_eq!(field.undo(), "");
    assert_eq!(field.redo(), "hunter2");
    field.leave();
    assert!(field.history_is_empty());
}

#[test]
fn a_value_set_by_a_screen_reader_without_the_focus_can_be_undone_in_its_own_text() {
    let mut field = Field::new("note A");
    field.type_text(" typed");
    field.leave();
    assert_eq!(field.frame(vec![set_value(field.id, "spoken")]), "spoken");
    assert_eq!(field.undo(), "note A typed");
    assert_eq!(field.undo(), "note A");

    field.leave();
    field.text = "note B".to_owned();
    assert_eq!(field.frame(vec![set_value(field.id, "spoken")]), "spoken");
    assert_eq!(field.undo(), "note B");
    assert_eq!(field.undo(), "note B");

    // In the frame the focus arrives, over another text.
    field.leave();
    field.text = "note C".to_owned();
    field.focus = true;
    assert_eq!(field.frame(vec![set_value(field.id, "spoken")]), "spoken");
    assert_eq!(field.undo(), "note C");
    assert_eq!(field.undo(), "note C");

    field.leave();
    field.password = true;
    field.frame(vec![set_value(field.id, "hunter2")]);
    assert!(field.history_is_empty());
}

#[test]
fn a_middle_click_paste_can_be_undone_in_its_own_text() {
    let paste = || Event::MiddleClickPaste {
        pos: pos2(30.0, 15.0),
        text: "pasted".to_owned(),
    };
    let mut field = Field::new("");
    field.frame(vec![Event::PointerMoved(pos2(30.0, 15.0))]);
    field.type_text("A");
    field.leave();
    field.run(vec![paste()], |field, ui| field.show_as_is(ui));
    assert!(field.text.contains("pasted"), "{:?}", field.text);
    assert_eq!(field.undo(), "A");

    field.leave();
    field.text = "B".to_owned();
    field.run(vec![paste()], |field, ui| field.show_as_is(ui));
    assert!(field.text.contains("pasted"), "{:?}", field.text);
    assert_eq!(field.undo(), "B");
    assert_eq!(field.undo(), "B");
}

/// Two windows of one application showing a field under the same id share its state, and each has
/// its own focus and counts its own passes.
#[test]
fn the_same_id_in_another_viewport_does_not_share_the_history() {
    let mut field = Field::new("");
    field.ctx.set_embed_viewports(false);
    let mut texts = [String::from("window A"), String::from("window B")];
    let windows = [ViewportId::ROOT, ViewportId::from_hash_of("second window")];
    let mut frame = |window: usize, events: Vec<Event>| {
        field.viewport = windows[window];
        field.text.clone_from(&texts[window]);
        field.run(events, |field, ui| {
            if window == 0 {
                // Keeps the second window, and its focus, alive.
                let builder = ViewportBuilder::default();
                ui.ctx()
                    .show_viewport_deferred(windows[1], builder, |_, _| {});
            }
            field.show(ui);
        });
        texts[window].clone_from(&field.text);
        texts[window].clone()
    };
    frame(0, vec![]);
    frame(1, vec![]);
    frame(0, vec![Event::Text(" typed".to_owned())]);
    // Their pass numbers follow each other as those of one window would.
    for _ in 0..4 {
        assert_eq!(frame(1, vec![undo()]), "window B");
        assert_eq!(frame(0, vec![undo()]), "window A typed");
    }
}

#[test]
fn a_history_set_by_the_application_is_kept_for_the_text_at_hand() {
    let mut field = Field::new("draft");
    field.type_text("!");
    field.leave();
    // A button outside the field changes the text and records the one before it.
    let mut state = TextEditState::load(&field.ctx, field.id).expect("stored");
    let mut undoer = state.undoer();
    undoer.add_undo(&(Default::default(), field.text.clone()));
    state.set_undoer(undoer);
    state.store(&field.ctx, field.id);
    field.text = "inserted".to_owned();
    assert_eq!(field.undo(), "draft!");

    // Also when the field was completed by the application in its last pass with the focus.
    field.frame(vec![]);
    field.text = "completed".to_owned();
    field.frame(vec![]);
    let mut state = TextEditState::load(&field.ctx, field.id).expect("stored");
    state.set_undoer(state.undoer());
    state.store(&field.ctx, field.id);
    field.leave();
    assert_eq!(field.undo(), "draft!");

    // Once: the next switch is judged as any other.
    field.leave();
    field.text = "another".to_owned();
    assert_eq!(field.undo(), "another");
}

#[test]
fn a_state_kept_per_document_brings_its_own_history() {
    let mut field = Field::new("note A");
    field.type_text(" typed");
    let state_a = TextEditState::load(&field.ctx, field.id).expect("stored");

    TextEditState::default().store(&field.ctx, field.id);
    field.text = "note B".to_owned();
    assert_eq!(field.undo(), "note B");

    state_a.store(&field.ctx, field.id);
    field.text = "note A typed".to_owned();
    assert_eq!(field.undo(), "note A");
}

#[test]
fn a_drag_value_edited_again_starts_from_its_new_value() {
    let ctx = Context::default();
    let mut value = 5;
    let mut time = 0.0;
    let mut frame = |value: &mut i32, focus: bool, events: Vec<Event>| {
        time += 2.0;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let response = ui.add(DragValue::new(value));
            if focus && !response.has_focus() {
                response.request_focus();
            } else if !focus {
                response.surrender_focus();
            }
        });
        output.textures_delta.clear();
    };
    for events in [vec![], vec![], vec![Event::Text("7".to_owned())], vec![]] {
        frame(&mut value, true, events);
    }
    assert_eq!(value, 57);
    frame(&mut value, false, vec![]);
    value = 100;
    frame(&mut value, false, vec![]);
    for events in [vec![], vec![], vec![undo()], vec![undo()]] {
        frame(&mut value, true, events);
    }
    assert_eq!(value, 100);
}

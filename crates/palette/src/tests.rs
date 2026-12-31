use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use super::{Command, Labels, Palette, filter, step};

fn commands() -> Vec<Command> {
    vec![
        Command::new("open", "Abrir…", "Arquivo").shortcut("Ctrl+O"),
        Command::new("save", "Salvar", "Arquivo").shortcut("Ctrl+S"),
        Command::new("settings", "Configurações…", "Editar"),
        Command::new("undo", "Desfazer", "Editar").enabled(false),
        Command::new("zoom-in", "Aumentar zoom", "Exibir"),
    ]
}

#[test]
fn an_empty_query_lists_everything_in_the_apps_order() {
    assert_eq!(filter("", &commands()), vec![0, 1, 2, 3, 4]);
}

#[test]
fn words_match_word_starts_ignoring_case_and_accents() {
    let commands = commands();
    assert_eq!(filter("configuracoes", &commands), vec![2]);
    assert_eq!(filter("CONF", &commands), vec![2]);
    // A word of the group counts too, and every word of the query has to match.
    assert_eq!(filter("arquivo sal", &commands), vec![1]);
    // Inside a word is not a match ("var" is in "Salvar" but starts no word).
    assert!(filter("var", &commands).is_empty());
}

#[test]
fn a_label_that_starts_with_the_query_comes_first() {
    let commands = vec![Command::new("a", "Ajustar zoom", "Exibir"), Command::new("b", "Zoom", "Exibir")];
    assert_eq!(filter("zoom", &commands), vec![1, 0]);
}

/// What the row shows, typed as it is shown, finds the row: the punctuation splits the query as it splits the label.
#[test]
fn a_label_typed_as_it_is_shown_finds_its_command() {
    let labels = [
        "Tema: Escuro",
        "Importar/Exportar",
        "Auto-salvar",
        "Configurações…",
        "Colar (sem formatação)",
        "(Re)abrir",
        "Zoom: 100%",
        "Seleção → Início",
    ];
    let commands: Vec<Command> = labels.iter().map(|label| Command::new(*label, *label, "Exibir")).collect();
    for (index, label) in labels.iter().enumerate() {
        for query in [(*label).to_string(), label.to_uppercase(), format!("  {label} "), format!("{label} exibir")] {
            assert_eq!(filter(&query, &commands), vec![index], "{query:?}");
        }
    }
    assert_eq!(filter("tema: esc", &commands), vec![0]);
    assert_eq!(filter("sem formatacao)", &commands), vec![4]);
}

/// Punctuation between the words, or stuck to them, asks for nothing; the words still have to match.
#[test]
fn loose_punctuation_in_the_query_is_ignored() {
    let commands = commands();
    for query in ["arquivo - sal", "arquivo / sal", "arquivo > sal…", ": sal", "«sal»", "sal,arq"] {
        assert_eq!(filter(query, &commands), vec![1], "{query:?}");
    }
    assert!(filter("arquivo: xyz", &commands).is_empty());
    assert!(filter("s-alvar", &commands).is_empty(), "each side of the hyphen is a word of its own");
}

/// The sign is part of what was typed: of two commands with the same words, the one that has it comes first, and
/// Enter does not run the opposite one.
#[test]
fn the_sign_typed_picks_between_opposite_commands() {
    let (minus, plus) = ("Subtitle delay -0.5 s", "Subtitle delay +0.5 s");
    for labels in [[minus, plus], [plus, minus]] {
        let commands: Vec<Command> = labels.iter().map(|label| Command::new(*label, *label, "Subtitles")).collect();
        for (query, wanted) in [("delay +0.5", plus), ("DELAY -0.5", minus), ("+0.5", plus), (" -0.5 s ", minus)] {
            let found: Vec<&str> = filter(query, &commands).into_iter().map(|index| labels[index]).collect();
            assert_eq!(found, vec![wanted, if wanted == plus { minus } else { plus }], "{query:?} in {labels:?}");
        }
    }
}

/// With nothing but punctuation or an emoji there is no word to look for: only the names that have it, or nothing.
#[test]
fn a_query_of_punctuation_alone_finds_only_the_names_that_have_it() {
    let mut commands = commands();
    commands.push(Command::new("more", "… mais", "Exibir"));
    commands.push(Command::new("bracket", "Inserir [ ]", "Editar"));
    // The one that starts with it first, then the app's order.
    assert_eq!(filter("…", &commands), vec![5, 0, 2]);
    assert_eq!(filter(" [ ", &commands), vec![6]);
    for query in [":", "🙂", "- /", "()"] {
        assert!(filter(query, &commands).is_empty(), "{query:?}");
    }
    commands.pop();
    assert!(filter("[", &commands).is_empty());
    // The group is no name: its punctuation does not list everything in it.
    assert!(filter("[", &[Command::new("a", "Abrir", "Lista [1]")]).is_empty());
}

#[test]
fn a_query_of_spaces_alone_counts_as_empty() {
    for query in ["", " ", "   ", "\t"] {
        assert_eq!(filter(query, &commands()), vec![0, 1, 2, 3, 4], "{query:?}");
    }
}

/// With punctuation: the label that starts as typed, then the ones that have it further in, then the ones that only
/// have the words, in the app's order.
#[test]
fn a_query_with_punctuation_ranks_by_the_text_as_typed() {
    let labels = ["Escurecer: outro tema", "Temas escondidos", "Outro tema: escuro", "Tema: Escuro", "Reabrir (abrir)", "(Re)abrir"];
    let commands: Vec<Command> = labels.iter().map(|label| Command::new(*label, *label, "Exibir")).collect();
    assert_eq!(filter("tema: esc", &commands), vec![3, 2, 0, 1]);
    assert_eq!(filter("(re)ab", &commands), vec![5, 4]);
}

/// A query without punctuation is ranked by its first word alone, then by the app's order.
#[test]
fn the_order_without_punctuation_is_by_the_first_word() {
    let labels = ["Escurecer: outro tema", "Temas escondidos", "Tema: Escuro", "Tema escuro"];
    let commands: Vec<Command> = labels.iter().map(|label| Command::new(*label, *label, "Exibir")).collect();
    assert_eq!(filter("tema esc", &commands), vec![1, 2, 3, 0]);
    assert_eq!(filter("esc tema", &commands), vec![0, 1, 2, 3]);
    assert_eq!(filter("exibir tema", &commands), vec![0, 1, 2, 3]);
}

struct State {
    palette: Palette,
    commands: Vec<Command>,
    ran: Vec<String>,
    /// The events still in the input after the palette, for the app. (After a frame it is too late to ask the context:
    /// a palette that changed size draws the frame twice, and the second pass has no events.)
    left: Vec<egui::Event>,
}

fn harness() -> Harness<'static, State> {
    let mut palette = Palette::default();
    palette.open();
    harness_in(egui::vec2(800.0, 600.0), State { palette, commands: commands(), ran: Vec::new(), left: Vec::new() })
}

fn harness_in(window: egui::Vec2, state: State) -> Harness<'static, State> {
    Harness::builder().with_size(window).build_ui_state(
        |ui, state: &mut State| {
            let labels = Labels { placeholder: "Buscar comandos", empty: "Nada encontrado" };
            let ctx = ui.ctx().clone();
            if let Some(id) = state.palette.show(&ctx, &labels, &state.commands) {
                state.ran.push(id);
            }
            state.left.extend(ctx.input(|i| i.events.clone()));
        },
        state,
    )
}

/// Typing filters, Enter runs the first match, and the palette closes.
#[test]
fn typing_and_enter_run_the_first_match() {
    let mut harness = harness();
    harness.run_steps(2);
    harness.get_by_role(egui::accesskit::Role::TextInput).type_text("salv");
    harness.run_steps(2);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(2);
    assert_eq!(harness.state().ran, vec!["save".to_string()]);
    assert!(!harness.state().palette.is_open());
}

/// The same through the box: the command's name as the list shows it, typed whole, runs it.
#[test]
fn typing_the_name_as_shown_and_enter_run_it() {
    let mut harness = harness();
    harness.state_mut().commands.push(Command::new("dark", "Tema: Escuro", "Exibir"));
    harness.run_steps(2);
    harness.get_by_role(egui::accesskit::Role::TextInput).type_text("Tema: Escuro");
    harness.run_steps(2);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(2);
    assert_eq!(harness.state().ran, vec!["dark".to_string()]);
}

/// No command has the bracket: the list is empty, and Enter runs nothing.
#[test]
fn enter_on_punctuation_nothing_has_runs_nothing() {
    let mut harness = harness();
    harness.run_steps(2);
    harness.get_by_role(egui::accesskit::Role::TextInput).type_text("[");
    harness.run_steps(2);
    let _ = harness.get_by_label("Nada encontrado");
    harness.key_press(egui::Key::Enter);
    harness.run_steps(2);
    assert!(harness.state().ran.is_empty());
}

/// The arrows move the selection; a disabled command does not run; Escape closes without running anything.
#[test]
fn arrows_move_disabled_commands_do_not_run_and_escape_closes() {
    let mut harness = harness();
    harness.run_steps(2);
    for _ in 0..3 {
        harness.key_press(egui::Key::ArrowDown);
        harness.run_steps(1);
    }
    // The fourth row is "Desfazer", disabled.
    harness.key_press(egui::Key::Enter);
    harness.run_steps(2);
    assert!(harness.state().ran.is_empty());
    assert!(harness.state().palette.is_open());
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!harness.state().palette.is_open());
    assert!(harness.state().ran.is_empty());
}

#[test]
fn nothing_found_says_so() {
    let mut harness = harness();
    harness.run_steps(2);
    harness.get_by_role(egui::accesskit::Role::TextInput).type_text("xyz");
    harness.run_steps(2);
    let _ = harness.get_by_label("Nada encontrado");
}

/// The box has the keyboard as soon as the palette opens, and a long list scrolls: the arrows bring the selected
/// row into the visible part of the list (the wheel scrolls the same area).
#[test]
fn the_box_has_focus_and_a_long_list_scrolls_to_the_selection() {
    let mut palette = Palette::default();
    palette.open();
    let commands: Vec<Command> = (0..60).map(|i| Command::new(format!("c{i}"), format!("Command {i:02}"), "Group")).collect();
    let state = State { palette, commands, ran: Vec::new(), left: Vec::new() };
    let mut harness = Harness::builder().with_size(egui::vec2(800.0, 600.0)).build_ui_state(
        |ui, state: &mut State| {
            let labels = Labels { placeholder: "Buscar comandos", empty: "Nada encontrado" };
            let ctx = ui.ctx().clone();
            if let Some(id) = state.palette.show(&ctx, &labels, &state.commands) {
                state.ran.push(id);
            }
        },
        state,
    );
    harness.run_steps(3);
    assert!(harness.get_by_role(egui::accesskit::Role::TextInput).is_focused(), "the search box takes the keyboard on open");
    let top = harness.get_by_label("Command 00").rect().top();
    for _ in 0..40 {
        harness.key_press(egui::Key::ArrowDown);
        harness.run_steps(1);
    }
    harness.run_steps(10);
    let selected = harness.get_by_label("Command 40").rect();
    let list_bottom = top + 320.0;
    assert!(
        selected.top() >= top - 1.0 && selected.bottom() <= list_bottom + 1.0,
        "row 40 scrolled into view: {selected:?}, list {top}..{list_bottom}"
    );
    harness.key_press(egui::Key::Enter);
    harness.run_steps(2);
    assert_eq!(harness.state().ran, vec!["c40".to_string()]);
}

/// Reopened after scrolling far down, the palette starts at the top of its list again.
#[test]
fn the_palette_reopens_at_the_top_of_its_list() {
    let mut palette = Palette::default();
    palette.open();
    let commands: Vec<Command> = (0..60).map(|i| Command::new(format!("c{i}"), format!("Command {i:02}"), "Group")).collect();
    let state = State { palette, commands, ran: Vec::new(), left: Vec::new() };
    let mut harness = Harness::builder().with_size(egui::vec2(800.0, 600.0)).build_ui_state(
        |ui, state: &mut State| {
            let labels = Labels { placeholder: "Buscar comandos", empty: "Nada encontrado" };
            let ctx = ui.ctx().clone();
            if let Some(id) = state.palette.show(&ctx, &labels, &state.commands) {
                state.ran.push(id);
            }
        },
        state,
    );
    harness.run_steps(3);
    let top = harness.get_by_label("Command 00").rect().top();
    for _ in 0..40 {
        harness.key_press(egui::Key::ArrowDown);
        harness.run_steps(1);
    }
    harness.run_steps(10);
    assert!(harness.get_by_label("Command 00").rect().top() < top - 100.0, "the list scrolled down first");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    harness.state_mut().palette.open();
    harness.run_steps(3);
    let first = harness.get_by_label("Command 00").rect().top();
    assert!((first - top).abs() < 1.0, "row 0 back at the top: {first} vs {top}");
}

/// In a window narrower than the palette's measure, the box fits inside it (with the gutter) instead of being cut.
#[test]
fn the_palette_fits_a_narrow_window() {
    let mut palette = Palette::default();
    palette.open();
    let state = State { palette, commands: commands(), ran: Vec::new(), left: Vec::new() };
    let mut harness = Harness::builder().with_size(egui::vec2(340.0, 500.0)).build_ui_state(
        |ui, state: &mut State| {
            let labels = Labels { placeholder: "Buscar comandos", empty: "Nada encontrado" };
            let ctx = ui.ctx().clone();
            let _ = state.palette.show(&ctx, &labels, &state.commands);
        },
        state,
    );
    harness.run_steps(3);
    let input = harness.get_by_role(egui::accesskit::Role::TextInput).rect();
    assert!(input.left() >= 0.0 && input.right() <= 340.0, "the box stays inside a 340 pt window: {input:?}");
}

/// `key` going down again without coming up: what a held key sends. egui marks every one after the first as a repeat.
fn hold(harness: &mut Harness<'static, State>, key: egui::Key, frames: usize) {
    for _ in 0..frames {
        harness.key_down(key);
        harness.run_steps(1);
    }
}

/// An app that opens the palette by Ctrl+K, and counts the Ctrl+K that is left for it.
fn shortcut_harness() -> Harness<'static, (Palette, usize)> {
    Harness::builder().with_size(egui::vec2(800.0, 600.0)).build_ui_state(
        |ui, (palette, left): &mut (Palette, usize)| {
            let ctx = ui.ctx().clone();
            if Palette::shortcut_pressed(&ctx) {
                palette.toggle();
            }
            let _ = palette.show(&ctx, &Labels { placeholder: "", empty: "" }, &commands());
            *left += usize::from(ctx.input(|i| i.key_pressed(egui::Key::K)));
        },
        (Palette::default(), 0),
    )
}

/// Ctrl+K kept down opens the palette once, and its repeats reach nothing in the app.
#[test]
fn a_held_shortcut_toggles_the_palette_once() {
    let mut harness = shortcut_harness();
    harness.run_steps(1);
    let mut open = Vec::new();
    for _ in 0..5 {
        harness.key_down_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
        harness.run_steps(1);
        open.push(harness.state().0.is_open());
    }
    assert_eq!(open, vec![true; 5], "the repeats of the key opened and closed it");
    assert_eq!(harness.state().1, 0, "a repeat went on to the app");
    // Let go and pressed again, it closes.
    harness.key_up_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    harness.key_down_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    harness.run_steps(1);
    assert!(!harness.state().0.is_open());
}

/// The Enter that opened the palette (on the magnifier's button) is still down: it runs nothing, and does not reach
/// the app either. Let go and pressed again, it runs.
#[test]
fn an_enter_already_down_when_the_palette_opens_runs_nothing() {
    let mut harness = harness();
    harness.state_mut().palette.close();
    hold(&mut harness, egui::Key::Enter, 1);
    harness.state_mut().palette.open();
    hold(&mut harness, egui::Key::Enter, 5);
    assert_eq!(harness.state().ran, Vec::<String>::new());
    assert!(harness.state().palette.is_open());
    assert!(!harness.ctx.input(|i| i.key_pressed(egui::Key::Enter)), "the repeat went on to the app");
    harness.key_up(egui::Key::Enter);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(2);
    assert_eq!(harness.state().ran, vec!["open".to_string()]);
}

/// The command that Enter ran opens the palette again (a second list to choose from): the same press does not choose there.
#[test]
fn a_held_enter_runs_one_command_only() {
    let mut harness = harness();
    harness.run_steps(2);
    hold(&mut harness, egui::Key::Enter, 1);
    assert_eq!(harness.state().ran, vec!["open".to_string()]);
    harness.state_mut().palette.open();
    hold(&mut harness, egui::Key::Enter, 5);
    assert_eq!(harness.state().ran, vec!["open".to_string()]);
}

/// The arrows go on repeating: held, they walk the list.
#[test]
fn a_held_arrow_walks_the_list() {
    let mut harness = harness();
    harness.run_steps(2);
    hold(&mut harness, egui::Key::ArrowDown, 4);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(2);
    assert_eq!(harness.state().ran, vec!["zoom-in".to_string()]);
}

/// Everything in one frame, in this order: what a slow frame gathers.
fn frame(harness: &mut Harness<'static, State>, events: Vec<egui::Event>) {
    harness.input_mut().events.extend(events);
    harness.run_steps(1);
}

fn text(text: &str) -> egui::Event {
    egui::Event::Text(text.to_string())
}

fn key(key: egui::Key) -> egui::Event {
    egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }
}

/// The last letter and the Enter in one frame: Enter runs the first match of the text with that letter, not what the
/// list showed before it.
#[test]
fn text_and_enter_in_one_frame_run_what_the_new_text_finds() {
    let mut harness = harness();
    harness.run_steps(2);
    frame(&mut harness, vec![text("a")]);
    frame(&mut harness, vec![text("u"), key(egui::Key::Enter)]);
    assert_eq!(harness.state().ran, vec!["zoom-in".to_string()]);
    assert!(!harness.state().palette.is_open());

    // The selection starts again at the first match, wherever the arrows had left it.
    harness.state_mut().palette.open();
    harness.key_up(egui::Key::Enter);
    harness.run_steps(2);
    frame(&mut harness, vec![key(egui::Key::ArrowDown), key(egui::Key::ArrowDown)]);
    frame(&mut harness, vec![text("arquivo"), key(egui::Key::Enter)]);
    assert_eq!(harness.state().ran[1..], ["open".to_string()]);
}

/// Enter acts on the text as it was when it was pressed: what comes after it in the same frame is not part of it.
#[test]
fn text_after_the_enter_does_not_change_what_it_runs() {
    let mut harness = harness();
    harness.run_steps(2);
    frame(&mut harness, vec![text("salv"), key(egui::Key::Enter), text("x")]);
    assert_eq!(harness.state().ran, vec!["save".to_string()]);
    assert!(harness.state().left.contains(&text("x")), "what is not for the palette goes on to the app");

    // Escape in the same frame gives the whole thing up.
    harness.key_up(egui::Key::Enter);
    harness.state_mut().palette.open();
    harness.run_steps(2);
    harness.state_mut().left.clear();
    frame(&mut harness, vec![text("abrir"), key(egui::Key::Enter), key(egui::Key::Escape), text("x")]);
    assert_eq!(harness.state().ran, vec!["save".to_string()]);
    assert!(!harness.state().palette.is_open() && harness.state().left.contains(&text("x")));
}

#[test]
fn a_step_goes_round_the_list_and_stays_in_it() {
    assert_eq!((step(0, 1, 3), step(2, 1, 3), step(0, -1, 3), step(1, -5, 3), step(1, 0, 3)), (1, 0, 2, 2, 1));
    // The app may list fewer commands than in the last frame.
    assert_eq!((step(7, 0, 3), step(7, 1, 3), step(7, 1, 0)), (2, 0, 0));
}

/// With nothing to run (no match, or a disabled command) the palette stays, and so does the keyboard in its box.
#[test]
fn text_and_enter_that_run_nothing_leave_the_box_with_the_keyboard() {
    for nothing in ["xyz", "desfazer"] {
        let mut harness = harness();
        harness.run_steps(2);
        frame(&mut harness, vec![text(nothing), key(egui::Key::Enter)]);
        assert!(harness.state().ran.is_empty() && harness.state().palette.is_open(), "{nothing}");
        harness.key_up(egui::Key::Enter);
        harness.run_steps(1);
        assert!(harness.get_by_role(egui::accesskit::Role::TextInput).is_focused(), "{nothing}");
        frame(&mut harness, vec![key(egui::Key::Backspace); nothing.len()]);
        frame(&mut harness, vec![text("salv"), key(egui::Key::Enter)]);
        assert_eq!(harness.state().ran, vec!["save".to_string()], "{nothing}");
    }
}

/// The repeats of a held Enter still choose nothing, with text beside them or not, and Enter never goes on to the app.
#[test]
fn a_repeated_enter_beside_text_runs_nothing() {
    let enter_left = |harness: &Harness<'static, State>| {
        harness.state().left.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, .. }))
    };
    let mut harness = harness();
    harness.state_mut().palette.close();
    hold(&mut harness, egui::Key::Enter, 1);
    assert!(enter_left(&harness), "closed, the palette takes nothing");
    harness.state_mut().left.clear();
    harness.state_mut().palette.open();
    harness.run_steps(2);
    frame(&mut harness, vec![text("salv"), key(egui::Key::Enter)]);
    assert!(harness.state().ran.is_empty() && harness.state().palette.is_open());
    assert!(!enter_left(&harness), "the repeat went on to the app");
    harness.key_up(egui::Key::Enter);
    harness.run_steps(1);
    frame(&mut harness, vec![key(egui::Key::Enter), key(egui::Key::Enter)]);
    assert_eq!(harness.state().ran, vec!["save".to_string()]);
    assert!(!enter_left(&harness), "Enter went on to the app");
}

/// Arrows, text and Enter of one frame count in the order they were pressed: an arrow after the text moves in what the
/// text found, one before it is undone by it (new text starts at the first match), one after the Enter is too late.
#[test]
fn arrows_text_and_enter_in_one_frame_count_in_order() {
    use egui::Key::{ArrowDown, ArrowUp, Enter};
    // "a" finds "Abrir…", "Aumentar zoom" and "Salvar" (of "Arquivo"), in this order.
    let cases: [(Vec<egui::Event>, &str); 7] = [
        (vec![text("a"), key(ArrowDown), key(Enter)], "zoom-in"),
        (vec![key(ArrowDown), text("a"), key(Enter)], "open"),
        (vec![key(ArrowDown), text("a"), key(ArrowDown), key(ArrowDown), key(Enter)], "save"),
        (vec![text("a"), key(ArrowUp), key(Enter)], "save"),
        (vec![key(ArrowDown), key(ArrowDown), key(Enter)], "settings"),
        (vec![key(ArrowDown), key(Enter), key(ArrowDown)], "save"),
        (vec![key(ArrowDown), key(ArrowUp), key(ArrowUp), key(Enter)], "zoom-in"),
    ];
    for (events, wanted) in cases {
        let mut harness = harness();
        harness.run_steps(2);
        let shown = format!("{events:?}");
        frame(&mut harness, events);
        assert_eq!(harness.state().ran, vec![wanted.to_string()], "{shown}");
    }
}

/// The Enter on the button that opens the palette, in an app that draws it in that same frame, chooses nothing in it.
#[test]
fn the_enter_that_opens_the_palette_in_its_own_frame_runs_nothing() {
    let mut harness = Harness::builder().with_size(egui::vec2(800.0, 600.0)).build_ui_state(
        |ui, (palette, ran): &mut (Palette, Vec<String>)| {
            let ctx = ui.ctx().clone();
            if !palette.is_open() && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                palette.open();
            }
            ran.extend(palette.show(&ctx, &Labels { placeholder: "", empty: "" }, &commands()));
        },
        (Palette::default(), Vec::new()),
    );
    harness.run_steps(1);
    harness.key_down(egui::Key::Enter);
    harness.run_steps(3);
    assert!(harness.state().0.is_open());
    assert_eq!(harness.state().1, Vec::<String>::new());
}

/// How tall the whole palette is, box and list.
fn height(harness: &Harness<'static, State>) -> f32 {
    harness.ctx.memory(|m| m.area_rect(egui::Id::unique("craft-palette"))).map_or(0.0, |rect| rect.height())
}

/// The list takes its 320 pt (or what the window has below the box) whenever it has the commands for it: on the first
/// opening, after a filter that found little, and on opening again after closing on such a filter.
#[test]
fn a_long_list_has_its_whole_height_every_time() {
    for (window, least) in [(800.0, 340.0), (300.0, 200.0)] {
        let commands = (0..30).map(|i| Command::new(format!("c{i}"), format!("Command {i:02}"), "Group")).collect();
        let state = State { palette: Palette::default(), commands, ran: Vec::new(), left: Vec::new() };
        let mut harness = harness_in(egui::vec2(800.0, window), state);
        harness.run_steps(2);
        harness.state_mut().palette.open();
        harness.run_steps(3);
        let first = height(&harness);
        frame(&mut harness, vec![text("07")]);
        harness.run_steps(3);
        let little = height(&harness);
        frame(&mut harness, vec![key(egui::Key::Backspace), key(egui::Key::Backspace)]);
        harness.run_steps(3);
        let again = height(&harness);
        frame(&mut harness, vec![text("07")]);
        harness.run_steps(3);
        harness.state_mut().palette.close();
        harness.run_steps(3);
        harness.state_mut().palette.open();
        harness.run_steps(3);
        let reopened = height(&harness);
        assert!(first > least && first <= window - 72.0, "first opening, window of {window}: {first}");
        assert!(little < 100.0, "one match: {little}");
        assert!((again - first).abs() < 1.0, "many matches again, window of {window}: {again}, not {first}");
        assert!((reopened - first).abs() < 1.0, "opened again, window of {window}: {reopened}, not {first}");
    }
}

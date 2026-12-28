use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use super::{Command, Labels, Palette, filter};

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
}

fn harness() -> Harness<'static, State> {
    let mut palette = Palette::default();
    palette.open();
    let state = State { palette, commands: commands(), ran: Vec::new() };
    Harness::builder().with_size(egui::vec2(800.0, 600.0)).build_ui_state(
        |ui, state: &mut State| {
            let labels = Labels { placeholder: "Buscar comandos", empty: "Nada encontrado" };
            let ctx = ui.ctx().clone();
            if let Some(id) = state.palette.show(&ctx, &labels, &state.commands) {
                state.ran.push(id);
            }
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
    let state = State { palette, commands, ran: Vec::new() };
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
    let state = State { palette, commands, ran: Vec::new() };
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
    let state = State { palette, commands: commands(), ran: Vec::new() };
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

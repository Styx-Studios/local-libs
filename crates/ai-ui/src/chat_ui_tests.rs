//! The chat panel drawn in a headless egui (kittest): what the reader sees and reaches with the
//! keyboard. No network, no store: the panel is fed by hand, as the apps' streams feed it.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

use crate::chat::{ChatAction, ChatLabels, ChatPanel};
use crate::policy::ContextInfo;

fn chip(_: &ContextInfo) -> String {
    String::new()
}

/// The words of a Writer-like app: `not_configured` is set only while there is no connection.
fn labels(not_configured: &'static str) -> ChatLabels<'static> {
    ChatLabels {
        title: "AI assistant",
        not_configured,
        configure: "Open settings",
        settings: "Settings",
        clear: "Clear",
        close: "Close",
        send: "Send",
        stop: "Stop",
        insert: "Insert",
        retry: "Retry",
        dismiss: "Dismiss",
        empty: "Ask about the document.",
        input_hint: "Write to the assistant.",
        chip: &chip,
        model: "qa-model",
        suggestions: &[],
        to_end: "To the end",
    }
}

pub(crate) struct State {
    pub panel: ChatPanel,
    pub not_configured: &'static str,
    /// Every action the panel returned, in order (`None` left out).
    pub actions: Vec<ChatAction>,
}

/// egui's own faces (the tests turn its `default_fonts` on), as an app installs its fonts:
/// `monospace` keeps the code face, or leaves that family out (an app that never asked for one).
pub(crate) fn fonts(ctx: &egui::Context, monospace: bool) {
    let mut defs = egui::FontDefinitions::default();
    if !monospace {
        defs.families.remove(&egui::FontFamily::Monospace);
    }
    ctx.set_fonts(defs);
}

pub(crate) fn harness(panel: ChatPanel, not_configured: &'static str) -> Harness<'static, State> {
    harness_with(panel, not_configured, true)
}

pub(crate) fn harness_with(panel: ChatPanel, not_configured: &'static str, monospace: bool) -> Harness<'static, State> {
    let state = State { panel, not_configured, actions: Vec::new() };
    let mut harness = Harness::builder().with_size(egui::vec2(420.0, 640.0)).with_context_setup(move |ctx| fonts(ctx, monospace)).build_ui_state(
        |ui, state: &mut State| {
            let labels = labels(state.not_configured);
            let action = state.panel.show(ui, &labels);
            if action != ChatAction::None {
                state.actions.push(action);
            }
        },
        state,
    );
    harness.run_steps(3);
    harness
}

/// A panel with one question asked, its request taken, as the app does before streaming.
pub(crate) fn asked(question: &str) -> ChatPanel {
    let mut panel = ChatPanel::default();
    assert!(panel.ask(question));
    assert!(panel.take_request().is_some());
    panel
}

// ---- 1. A provider's error reads as a short sentence -------------------------------------------

/// The report's case: a 401 whose body is the provider's JSON. The roll says, in words, that the
/// key was refused and what the provider said; the JSON itself is not what the reader gets.
#[test]
fn a_refused_key_reads_as_a_sentence_not_as_json() {
    let mut panel = asked("hello");
    panel.finish(Err(r#"HTTP 401 Unauthorized: {"error":{"message":"Incorrect API key provided: sk-abc***xyz.","type":"invalid_request_error","code":"invalid_api_key"}}"#.into()));
    let harness = harness(panel, "");
    harness.get_by_label_contains("refused the API key");
    harness.get_by_label_contains("HTTP 401");
    assert!(harness.query_by_label_contains("\"type\"").is_none(), "the raw JSON is not the message");
    harness.get_by_label("Retry");
}

/// The whole text is one fold away, without the key, and a refused key leads to the form.
#[test]
fn the_details_and_the_form_are_a_click_away_from_a_refused_key() {
    let mut panel = asked("hello");
    panel.finish(Err(
        r#"HTTP 401 Unauthorized: {"error":{"message":"Incorrect API key provided: sk-abc***xyz.","type":"invalid_request_error"}}"#.into()
    ));
    let mut harness = harness(panel, "");
    harness.get_by_label("Details").click();
    harness.run_steps(3);
    harness.get_by_label_contains("invalid_request_error");
    assert!(harness.query_by_label_contains("sk-abc").is_none(), "the key never shows");
    harness.get_by_label("Open settings").click();
    harness.run_steps(2);
    assert_eq!(harness.state().actions, vec![ChatAction::Settings]);
}

/// A long HTML page from a gateway (a 502) is cut: the reader gets the sentence, not the page.
#[test]
fn an_unavailable_provider_reads_as_a_sentence() {
    let mut panel = asked("hello");
    let page = format!("HTTP 502 Bad Gateway: <html><body>{}</body></html>", "upstream connect error ".repeat(40));
    panel.finish(Err(page));
    let harness = harness(panel, "");
    harness.get_by_label_contains("unavailable");
    assert!(
        harness
            .query_all_by_label_contains("upstream connect error")
            .all(|node| node.accesskit_node().label().unwrap_or_default().chars().count() < 400),
        "the page is cut"
    );
}

/// A message the app wrote itself (not a provider's answer) is shown as it is.
#[test]
fn an_apps_own_error_is_shown_as_it_is() {
    let mut panel = asked("hello");
    panel.finish(Err("No AI connection yet. Open the AI settings and add one.".into()));
    let harness = harness(panel, "");
    harness.get_by_label("No AI connection yet. Open the AI settings and add one.");
}

// ---- 3. "Configure a connection first." opens the connection --------------------------------------

/// With no connection, the failure says so and offers the way to the connections form, which the
/// keyboard reaches too.
#[test]
fn no_connection_offers_the_connections_form() {
    let mut panel = asked("hello");
    panel.finish(Err("Configure a connection first.".into()));
    let mut harness = harness(panel, "Configure a connection first.");
    harness.get_by_label("Configure a connection first.");
    harness.get_by_label("Open settings").click();
    harness.run_steps(2);
    assert_eq!(harness.state().actions, vec![ChatAction::Settings]);

    // The keyboard: focus the button, then Enter.
    harness.state_mut().actions.clear();
    harness.get_by_label("Open settings").focus();
    harness.run_steps(1);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(2);
    assert_eq!(harness.state().actions, vec![ChatAction::Settings]);
}

/// A connection that is there: an ordinary failure offers retry, not the form.
#[test]
fn an_ordinary_failure_does_not_offer_the_form() {
    let mut panel = asked("hello");
    panel.finish(Err("Something else went wrong.".into()));
    let harness = harness(panel, "");
    harness.get_by_label("Retry");
    assert!(harness.query_by_label("Open settings").is_none());
}

/// An app whose sentence is not its `not_configured` label says so with `finish_unconfigured`.
#[test]
fn an_app_can_say_there_is_no_connection_in_its_own_words() {
    let mut panel = asked("hello");
    panel.finish_unconfigured("No AI connection yet. Open the AI settings and add one.");
    let mut harness = harness(panel, "");
    harness.get_by_label("No AI connection yet. Open the AI settings and add one.");
    harness.get_by_label("Open settings").click();
    harness.run_steps(2);
    assert_eq!(harness.state().actions, vec![ChatAction::Settings]);
    harness.get_by_label("Retry").click();
    harness.run_steps(2);
    assert_eq!(harness.state().actions, vec![ChatAction::Settings, ChatAction::Retry], "retry stays for after the form");
}

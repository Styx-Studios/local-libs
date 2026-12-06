//! The suite's keyboard-reach check, for kittest tests.
//!
//! kittest already fails a test when an input widget on screen has no accessible name
//! (`Harness::check_accessibility`, on by default). This crate adds the other half of the suite's
//! accessibility standard: **Tab reaches** every enabled input widget, so the screen works without
//! a mouse.
//!
//! The role comes from the widget (`WidgetInfo`), so a control drawn by hand that reports no role
//! is invisible here as it is to a screen reader: give it one with `Response::widget_info`.
//!
//! ```ignore
//! let mut harness = Harness::new_ui(|ui| my_screen(ui));
//! harness.run();
//! craft_a11y::assert_tab_reaches_all(&mut harness, "settings");
//! ```
//!
//! [`unreachable`] returns the findings instead of panicking, and [`Options`] narrows the check
//! where a screen has a documented exception (a canvas whose items are reached with the arrow
//! keys).

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::NodeT;

/// One enabled input widget a full round of Tab never gives focus to.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub role: Role,
    /// The control's name, empty when it has none.
    pub name: String,
    /// Where it is on the screen, to find it when it has no name.
    pub rect: egui::Rect,
}

impl std::fmt::Display for Finding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let r = self.rect;
        write!(f, "{:?} {:?} at ({:.0},{:.0}) {:.0}x{:.0} is not reached by Tab", self.role, self.name, r.min.x, r.min.y, r.width(), r.height())
    }
}

/// What to check. The default expects Tab to reach every input role (`egui::accessibility::is_input`).
#[derive(Clone, Debug)]
pub struct Options {
    /// Roles left out of the walk. Only for a documented exception, e.g. the rows of a list that
    /// takes focus as a whole and moves inside with the arrow keys.
    pub skipped: Vec<Role>,
    /// Most Tab presses in the walk; a screen with more stops than this fails loudly instead of
    /// passing half-checked.
    pub max_tabs: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self { skipped: Vec::new(), max_tabs: 500 }
    }
}

impl Options {
    /// The default without `roles` in the Tab walk.
    #[must_use]
    pub fn without_tab(mut self, roles: &[Role]) -> Self {
        self.skipped.extend_from_slice(roles);
        self
    }
}

/// A control as the check sees it.
struct Control {
    key: String,
    role: Role,
    name: String,
    rect: egui::Rect,
    enabled: bool,
}

/// The input widgets on screen now, in tree order. `key` identifies a node across frames (egui
/// keeps a widget's AccessKit id while the widget keeps its `Id`).
fn controls<State>(harness: &Harness<'_, State>, skipped: &[Role]) -> Vec<Control> {
    harness
        .root()
        .children_recursive()
        .filter_map(|node| {
            let ak = node.accesskit_node();
            let role = ak.role();
            if !egui::accessibility::is_input(role) || skipped.contains(&role) || ak.is_hidden() {
                return None;
            }
            Some(Control { key: format!("{:?}", ak.id()), role, name: ak.label().unwrap_or_default(), rect: node.rect(), enabled: !ak.is_disabled() })
        })
        .collect()
}

/// The node that has keyboard focus now, if any.
fn focused<State>(harness: &Harness<'_, State>) -> Option<String> {
    harness.root().children_recursive().find(|node| node.accesskit_node().is_focused()).map(|node| format!("{:?}", node.accesskit_node().id()))
}

/// Presses Tab until focus comes back to a control it already visited (or `max_tabs`), and
/// returns the enabled controls that never had focus. The walk moves focus: run it last, or on a
/// harness of its own.
///
/// # Panics
/// When the walk does not close within `max_tabs` presses: the screen has more stops than the
/// limit, or focus is trapped moving between nodes that never repeat.
pub fn unreachable<State>(harness: &mut Harness<'_, State>, options: &Options) -> Vec<Finding> {
    let wanted = controls(harness, &options.skipped);
    let mut visited: Vec<String> = Vec::new();
    let mut closed = false;
    // Presses in a row that left nothing focused: Tab may pass through "no focus" once when it
    // wraps, but a screen with nothing to focus never leaves it.
    let mut idle = 0;
    for _ in 0..options.max_tabs {
        harness.key_press(egui::Key::Tab);
        harness.run_steps(2);
        match focused(harness) {
            Some(key) if visited.contains(&key) => {
                closed = true;
                break;
            }
            Some(key) => {
                idle = 0;
                visited.push(key);
            }
            None => {
                idle += 1;
                if idle == 3 {
                    closed = true;
                    break;
                }
            }
        }
    }
    assert!(closed || wanted.is_empty(), "the Tab walk did not close in {} presses ({} stops so far)", options.max_tabs, visited.len());
    wanted.into_iter().filter(|c| c.enabled && !visited.contains(&c.key)).map(|c| Finding { role: c.role, name: c.name, rect: c.rect }).collect()
}

/// [`unreachable`] with the default [`Options`], failing the test with one line per finding.
///
/// # Panics
/// When Tab does not reach an enabled input widget. `screen` names the screen in the message.
pub fn assert_tab_reaches_all<State>(harness: &mut Harness<'_, State>, screen: &str) {
    assert_tab_reaches_all_with(harness, screen, &Options::default());
}

/// [`assert_tab_reaches_all`] with `options`.
///
/// # Panics
/// As [`assert_tab_reaches_all`].
pub fn assert_tab_reaches_all_with<State>(harness: &mut Harness<'_, State>, screen: &str, options: &Options) {
    let findings = unreachable(harness, options);
    let lines: Vec<String> = findings.iter().map(ToString::to_string).collect();
    assert!(findings.is_empty(), "{screen}: Tab does not reach {} control(s):\n{}", findings.len(), lines.join("\n"));
}

#[cfg(test)]
mod tests;

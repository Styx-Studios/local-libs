//! The suite's accessibility check, for kittest tests.
//!
//! A screen passes when, in the AccessKit tree egui builds for it:
//!
//! - every interactive control has a **name** (what a screen reader announces): its own label, or
//!   the label of the widget it is `labelled_by`;
//! - **Tab reaches** every enabled interactive control, so the screen works without a mouse.
//!
//! The role comes from the widget (`WidgetInfo`), so a control drawn by hand that reports no role
//! is invisible here as it is to a screen reader: give it one with `Response::widget_info`.
//!
//! ```ignore
//! let mut harness = Harness::new_ui(|ui| my_screen(ui));
//! harness.run_steps(2);
//! craft_a11y::assert_accessible(&mut harness, "settings");
//! ```
//!
//! [`check`] returns the findings instead of panicking, and [`Options`] narrows the check where a
//! screen has a documented exception (a canvas whose items are reached with the arrow keys).

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::NodeT;

/// Roles of controls a user operates. Containers (`Window`, `Group`, `List`…) and plain text are
/// not controls.
pub const INTERACTIVE: &[Role] = &[
    Role::Button,
    Role::CheckBox,
    Role::RadioButton,
    Role::Switch,
    Role::TextInput,
    Role::MultilineTextInput,
    Role::PasswordInput,
    Role::SearchInput,
    Role::ComboBox,
    Role::SpinButton,
    Role::Slider,
    Role::ColorWell,
    Role::Link,
    Role::Tab,
    Role::MenuItem,
    Role::MenuItemCheckBox,
    Role::MenuItemRadio,
    Role::ListBoxOption,
    Role::TreeItem,
    Role::DisclosureTriangle,
];

/// What the check found wrong with one control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// No label of its own and no `labelled_by`: a screen reader announces only the role.
    Unnamed,
    /// Enabled, but a full round of Tab never gives it focus.
    Unreachable,
}

/// One control that fails the check.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub problem: Problem,
    pub role: Role,
    /// The control's name, empty when it has none.
    pub name: String,
    /// Where it is on the screen, to find it when it has no name.
    pub rect: egui::Rect,
}

impl std::fmt::Display for Finding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let what = match self.problem {
            Problem::Unnamed => "has no name",
            Problem::Unreachable => "is not reached by Tab",
        };
        let r = self.rect;
        write!(f, "{:?} {:?} at ({:.0},{:.0}) {:.0}x{:.0} {what}", self.role, self.name, r.min.x, r.min.y, r.width(), r.height())
    }
}

/// What to check. The default checks everything.
#[derive(Clone, Debug)]
pub struct Options {
    /// Roles that need a name.
    pub named: Vec<Role>,
    /// Roles Tab has to reach. Take a role out only for a documented exception, e.g. the rows of a
    /// list that takes focus as a whole and moves inside with the arrow keys.
    pub tabbed: Vec<Role>,
    /// Most Tab presses in the walk; a screen with more stops than this fails loudly instead of
    /// passing half-checked.
    pub max_tabs: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self { named: INTERACTIVE.to_vec(), tabbed: INTERACTIVE.to_vec(), max_tabs: 500 }
    }
}

impl Options {
    /// The default without `roles` in the Tab walk (they still need a name).
    #[must_use]
    pub fn without_tab(mut self, roles: &[Role]) -> Self {
        self.tabbed.retain(|r| !roles.contains(r));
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

/// The controls on screen now, in tree order. `key` identifies a node across frames (egui keeps a
/// widget's AccessKit id while the widget keeps its `Id`).
fn controls<State>(harness: &Harness<'_, State>, roles: &[Role]) -> Vec<Control> {
    harness
        .root()
        .children_recursive()
        .filter_map(|node| {
            let ak = node.accesskit_node();
            let role = ak.role();
            if !roles.contains(&role) || ak.is_hidden() {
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

/// Interactive controls without a name, in tree order.
pub fn unnamed<State>(harness: &Harness<'_, State>, options: &Options) -> Vec<Finding> {
    controls(harness, &options.named)
        .into_iter()
        .filter(|c| c.name.trim().is_empty())
        .map(|c| Finding { problem: Problem::Unnamed, role: c.role, name: c.name, rect: c.rect })
        .collect()
}

/// Presses Tab until focus comes back to a control it already visited (or `max_tabs`), and
/// returns the enabled controls that never had focus. The walk moves focus: run it last, or on a
/// harness of its own.
///
/// # Panics
/// When the walk does not close within `max_tabs` presses: the screen has more stops than the
/// limit, or focus is trapped moving between nodes that are not in `options.tabbed`.
pub fn unreachable<State>(harness: &mut Harness<'_, State>, options: &Options) -> Vec<Finding> {
    let wanted = controls(harness, &options.tabbed);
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
    wanted
        .into_iter()
        .filter(|c| c.enabled && !visited.contains(&c.key))
        .map(|c| Finding { problem: Problem::Unreachable, role: c.role, name: c.name, rect: c.rect })
        .collect()
}

/// Everything the check finds on the screen the harness shows now: names first, then the Tab walk
/// (which moves focus).
pub fn check<State>(harness: &mut Harness<'_, State>, options: &Options) -> Vec<Finding> {
    let mut findings = unnamed(harness, options);
    findings.extend(unreachable(harness, options));
    findings
}

/// [`check`] with the default [`Options`], failing the test with one line per finding.
///
/// # Panics
/// When a control has no name or Tab does not reach it. `screen` names the screen in the message.
pub fn assert_accessible<State>(harness: &mut Harness<'_, State>, screen: &str) {
    assert_accessible_with(harness, screen, &Options::default());
}

/// [`assert_accessible`] with `options`.
///
/// # Panics
/// As [`assert_accessible`].
pub fn assert_accessible_with<State>(harness: &mut Harness<'_, State>, screen: &str, options: &Options) {
    let findings = check(harness, options);
    let lines: Vec<String> = findings.iter().map(ToString::to_string).collect();
    assert!(findings.is_empty(), "{screen}: {} accessibility problem(s):\n{}", findings.len(), lines.join("\n"));
}

#[cfg(test)]
mod tests;

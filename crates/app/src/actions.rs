//! Global action registry.
//!
//! [`ACTIONS`] is the single source of truth for every application action:
//! identifier, label, sentence, key bindings and icon. Key bindings, the
//! application menu and button tooltips are all derived from it, so adding an
//! action means adding one entry and one handler in [`crate::app`].

use gpui_kit::{Action, App, KeyBinding, Menu, MenuItem};
{% if preset != "minimal" %}
use std::collections::BTreeMap;
{% endif %}

gpui_kit::actions!(
    notes,
    [
        NewNote,
        DeleteNote,
        ToggleTheme,
        Quit,
        {% if preset != "minimal" %}
        OpenPalette,
        ClosePalette,
        OpenKeybindings,
        {% endif %}
    ]
);

/// Identifier of the "New Note" action.
pub const NEW_NOTE: &str = "new-note";
/// Identifier of the "Delete Note" action.
pub const DELETE_NOTE: &str = "delete-note";
/// Identifier of the "Toggle Theme" action.
pub const TOGGLE_THEME: &str = "toggle-theme";
/// Identifier of the "Quit" action.
pub const QUIT: &str = "quit";
{% if preset != "minimal" %}
/// Identifier of the "Command Palette" action.
pub const OPEN_PALETTE: &str = "open-palette";
/// Identifier of the "Close Command Palette" action.
pub const CLOSE_PALETTE: &str = "close-palette";
/// Identifier of the "Keyboard Shortcuts" action.
pub const OPEN_KEYBINDINGS: &str = "open-keybindings";
{% endif %}

/// One action's metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionDef {
    /// Stable identifier used by tests, handlers and menus.
    pub id: &'static str,
    /// Short label shown on buttons and in menus.
    pub label: &'static str,
    /// Sentence describing what the action does, shown in tooltips.
    pub sentence: &'static str,
    /// Key strokes in GPUI syntax (`secondary-n` resolves to Cmd on macOS and
    /// Ctrl elsewhere).
    pub keys: &'static [&'static str],
    /// Lucide icon name.
    pub icon: &'static str,
}

/// Every application action, in menu order.
pub const ACTIONS: &[ActionDef] = &[
    ActionDef {
        id: NEW_NOTE,
        label: "New Note",
        sentence: "Create a new note",
        keys: &["secondary-n"],
        icon: "file-plus",
    },
    ActionDef {
        id: DELETE_NOTE,
        label: "Delete Note",
        sentence: "Delete the selected note",
        keys: &["secondary-shift-d"],
        icon: "trash-2",
    },
    ActionDef {
        id: TOGGLE_THEME,
        label: "Toggle Theme",
        sentence: "Switch between light and dark appearance",
        keys: &["secondary-shift-l"],
        icon: "sun-moon",
    },
    ActionDef {
        id: QUIT,
        label: "Quit",
        sentence: "Quit the application",
        keys: &["secondary-q"],
        icon: "log-out",
    },
    {% if preset != "minimal" %}
    ActionDef {
        id: OPEN_PALETTE,
        label: "Command Palette",
        sentence: "Open the command palette",
        keys: &["secondary-shift-p"],
        icon: "command",
    },
    ActionDef {
        id: CLOSE_PALETTE,
        label: "Close Command Palette",
        sentence: "Close the command palette",
        keys: &["escape"],
        icon: "x",
    },
    ActionDef {
        id: OPEN_KEYBINDINGS,
        label: "Keyboard Shortcuts",
        sentence: "Customize keyboard shortcuts",
        keys: &["secondary-,"],
        icon: "keyboard",
    },
    {% endif %}
];

/// Looks up an action definition by identifier.
#[must_use]
pub fn def(id: &str) -> Option<&'static ActionDef> {
    ACTIONS.iter().find(|def| def.id == id)
}

/// Returns the label for `id`, falling back to the identifier itself.
#[must_use]
pub fn label(id: &str) -> &str {
    def(id).map_or(id, |def| def.label)
}

/// Returns a tooltip combining the sentence and the primary key binding.
#[must_use]
pub fn tooltip(id: &str) -> String {
    def(id).map_or_else(|| id.to_owned(), |def| {
        def.keys.first().map_or_else(
            || def.sentence.to_owned(),
            |key| format!("{} ({key})", def.sentence),
        )
    })
}

/// Returns the concrete GPUI action for `id`.
#[must_use]
pub fn action_for(id: &str) -> Option<Box<dyn Action>> {
    match id {
        NEW_NOTE => Some(Box::new(NewNote)),
        DELETE_NOTE => Some(Box::new(DeleteNote)),
        TOGGLE_THEME => Some(Box::new(ToggleTheme)),
        QUIT => Some(Box::new(Quit)),
        {% if preset != "minimal" %}
        OPEN_PALETTE => Some(Box::new(OpenPalette)),
        CLOSE_PALETTE => Some(Box::new(ClosePalette)),
        OPEN_KEYBINDINGS => Some(Box::new(OpenKeybindings)),
        {% endif %}
        _ => None,
    }
}

/// Builds key bindings from the registry.
///
/// `secondary-` keys are resolved against the host operating system.
#[must_use]
pub fn bindings(cx: &App) -> Vec<KeyBinding> {
    ACTIONS
        .iter()
        .flat_map(|def| {
            let action = action_for(def.id);
            def.keys.iter().filter_map(move |key| {
                let action = action.as_ref()?.boxed_clone();
                KeyBinding::load(key, action, None, true, None, cx).ok()
            })
        })
        .collect()
}
{% if preset != "minimal" %}
/// User key overrides: action id -> replacement key strokes.
pub type KeyOverrides = BTreeMap<String, Vec<String>>;

fn effective_keys(def: &ActionDef, overrides: &KeyOverrides) -> Vec<String> {
    overrides
        .get(def.id)
        .cloned()
        .unwrap_or_else(|| def.keys.iter().map(|key| (*key).to_owned()).collect())
}

fn unbind_key(cx: &App, action: &dyn Action, key: &str) -> Option<KeyBinding> {
    let name = action.name().to_owned();
    KeyBinding::load(
        key,
        Box::new(gpui_kit::Unbind(name.into())),
        None,
        true,
        None,
        cx,
    )
    .ok()
}

fn override_bindings(cx: &App, previous: &KeyOverrides, next: &KeyOverrides) -> Vec<KeyBinding> {
    let mut bindings = Vec::new();
    for def in ACTIONS {
        let Some(action) = action_for(def.id) else {
            continue;
        };
        let previous_keys = effective_keys(def, previous);
        let next_keys = effective_keys(def, next);
        for key in &next_keys {
            if let Ok(binding) = KeyBinding::load(key, action.boxed_clone(), None, true, None, cx) {
                bindings.push(binding);
            }
        }
        let mut stale: Vec<&str> = def.keys.to_vec();
        for key in &previous_keys {
            if !stale.contains(&key.as_str()) {
                stale.push(key.as_str());
            }
        }
        for key in stale {
            if next_keys.iter().any(|active| active == key) {
                continue;
            }
            if let Some(unbind) = unbind_key(cx, action.as_ref(), key) {
                bindings.push(unbind);
            }
        }
    }
    bindings
}

/// Builds key bindings from the registry with user overrides applied.
///
/// Each overridden action uses its replacement keys; its defaults that are no
/// longer effective are unbound.
#[must_use]
pub fn bindings_with_overrides(cx: &App, overrides: &KeyOverrides) -> Vec<KeyBinding> {
    override_bindings(cx, &KeyOverrides::new(), overrides)
}

/// Applies a change from `previous` to `next` overrides at runtime.
///
/// New bindings are appended after the defaults so they take precedence, and
/// keys that are no longer effective are unbound for the affected action.
pub fn apply_overrides(cx: &mut App, previous: &KeyOverrides, next: &KeyOverrides) {
    let bindings = override_bindings(cx, previous, next);
    cx.bind_keys(bindings);
}

/// Registers key bindings (with overrides) and application menus for `app_name`.
pub fn register_with_overrides(cx: &mut App, app_name: &str, overrides: &KeyOverrides) {
    let bindings = bindings_with_overrides(cx, overrides);
    cx.bind_keys(bindings);
    cx.set_menus(menus(app_name));
}
{% endif %}

/// Builds the application menu from the registry.
#[must_use]
pub fn menus(app_name: &str) -> Vec<Menu> {
    let item = |id: &str| -> Option<MenuItem> {
        let def = def(id)?;
        let action = action_for(id)?;
        Some(MenuItem::Action {
            name: def.label.into(),
            action,
            os_action: None,
            checked: false,
            disabled: false,
        })
    };
    let menus = vec![
        Menu::new(app_name.to_owned()).items(
            [item(NEW_NOTE), item(TOGGLE_THEME), Some(MenuItem::separator()), item(QUIT)]
                .into_iter()
                .flatten(),
        ),
        Menu::new("Edit").items([item(DELETE_NOTE)].into_iter().flatten()),
    ];
    {% if preset != "minimal" %}
    let mut menus = menus;
    menus.push(Menu::new("View").items(
        [
            item(OPEN_PALETTE),
            item(CLOSE_PALETTE),
            Some(MenuItem::separator()),
            item(OPEN_KEYBINDINGS),
        ]
        .into_iter()
        .flatten(),
    ));
    {% endif %}
    menus
}

/// Registers key bindings and application menus for `app_name`.
pub fn register(cx: &mut App, app_name: &str) {
    {% if preset != "minimal" %}
    register_with_overrides(cx, app_name, &KeyOverrides::new());
    {% else %}
    let bindings = bindings(cx);
    cx.bind_keys(bindings);
    cx.set_menus(menus(app_name));
    {% endif %}
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn registry_ids_keys_and_labels_are_unique_and_complete() {
        let mut ids: Vec<_> = ACTIONS.iter().map(|def| def.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), ACTIONS.len());

        let mut keys: Vec<_> = ACTIONS.iter().flat_map(|def| def.keys).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), ACTIONS.iter().map(|def| def.keys.len()).sum::<usize>());

        for def in ACTIONS {
            assert!(!def.label.is_empty(), "{} has a label", def.id);
            assert!(!def.sentence.is_empty(), "{} has a sentence", def.id);
            assert!(!def.icon.is_empty(), "{} has an icon", def.id);
            assert!(!def.keys.is_empty(), "{} has keys", def.id);
            assert!(action_for(def.id).is_some(), "{} has an action", def.id);
        }
    }

    #[test]
    fn tooltips_and_labels_come_from_the_registry() {
        assert_eq!(label(NEW_NOTE), "New Note");
        assert_eq!(tooltip(NEW_NOTE), "Create a new note (secondary-n)");
        assert_eq!(label("missing"), "missing");
    }

    #[test]
    fn menus_are_built_from_the_registry() {
        let menus = menus("demo");
        {% if preset != "minimal" %}
        assert_eq!(menus.len(), 3);
        {% else %}
        assert_eq!(menus.len(), 2);
        {% endif %}
        assert_eq!(menus[0].name, "demo");
        let file_labels: Vec<_> = menus[0]
            .items
            .iter()
            .filter_map(|item| match item {
                MenuItem::Action { name, .. } => Some(name.to_string()),
                _ => None,
            })
            .collect();
        assert_eq!(file_labels, vec!["New Note", "Toggle Theme", "Quit"]);
        {% if preset != "minimal" %}
        assert_eq!(menus[2].name, "View");
        let view_labels: Vec<_> = menus[2]
            .items
            .iter()
            .filter_map(|item| match item {
                MenuItem::Action { name, .. } => Some(name.to_string()),
                _ => None,
            })
            .collect();
        assert_eq!(
            view_labels,
            vec!["Command Palette", "Close Command Palette", "Keyboard Shortcuts"]
        );
        {% endif %}
    }
}

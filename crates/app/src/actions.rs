//! Global action registry.
//!
//! [`ACTIONS`] is the single source of truth for every application action:
//! identifier, label, sentence, key bindings and icon. Key bindings, the
//! application menu and button tooltips are all derived from it, so adding an
//! action means adding one entry and one handler in [`crate::app`].

use gpui_kit::{Action, App, KeyBinding, Menu, MenuItem};

gpui_kit::actions!(notes, [NewNote, DeleteNote, ToggleTheme, Quit]);

/// Identifier of the "New Note" action.
pub const NEW_NOTE: &str = "new-note";
/// Identifier of the "Delete Note" action.
pub const DELETE_NOTE: &str = "delete-note";
/// Identifier of the "Toggle Theme" action.
pub const TOGGLE_THEME: &str = "toggle-theme";
/// Identifier of the "Quit" action.
pub const QUIT: &str = "quit";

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
    vec![
        Menu::new(app_name.to_owned()).items(
            [item(NEW_NOTE), item(TOGGLE_THEME), Some(MenuItem::separator()), item(QUIT)]
                .into_iter()
                .flatten(),
        ),
        Menu::new("Edit").items([item(DELETE_NOTE)].into_iter().flatten()),
    ]
}

/// Registers key bindings and application menus for `app_name`.
pub fn register(cx: &mut App, app_name: &str) {
    let bindings = bindings(cx);
    cx.bind_keys(bindings);
    cx.set_menus(menus(app_name));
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
        assert_eq!(menus.len(), 2);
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
    }
}

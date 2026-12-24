//! Interaction tests for the standard/full modules: the command palette, the
//! keybindings settings page and the bundled WCAG AA theme.

#![allow(clippy::unwrap_used)]

use app::{actions, notes::NotesModel, theme::ThemeFile};
use app_core::paths::AppPaths;
use gpui_kit::component::{IndexPath, Theme, kbd::Kbd};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Keystroke, TestAppContext, Window};
use serde_json::{Value, json};

use super::open_app;
use crate::common::TempDir;

fn note_count(paths: &AppPaths) -> usize {
    NotesModel::open(paths.notes_file()).unwrap().notes().len()
}

fn read_prefs(paths: &AppPaths) -> Value {
    serde_json::from_str(&std::fs::read_to_string(paths.prefs_file()).unwrap()).unwrap()
}

fn window_texts(window: &Window) -> Vec<String> {
    gpui_kit::base::test_support::texts(window)
        .into_iter()
        .map(|text| text.text().to_owned())
        .collect()
}

fn action_index(id: &str) -> usize {
    actions::ACTIONS
        .iter()
        .position(|def| def.id == id)
        .expect("action is registered")
}

#[gpui_kit::test]
fn palette_opens_from_registry_shortcut_filters_runs_and_closes(cx: &mut TestAppContext) {
    let dir = TempDir::new("palette");
    let paths = AppPaths::from_root(dir.path());
    let (handle, _view) = open_app(cx, paths);
    let window_handle = handle.into();

    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("palette").is_none());
        window.press("secondary-shift-p", cx);
    })
    .unwrap();

    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("palette").visible());
        for (index, def) in actions::ACTIONS.iter().enumerate() {
            assert_eq!(
                window.find(IndexPath::new(index)).label(),
                Some(def.label),
                "registry action {} is listed",
                def.id
            );
        }
        let os = cx.platform_info().os;
        let hint = Kbd::format(&Keystroke::parse_with_os("secondary-n", os).unwrap());
        let texts = window_texts(window);
        assert!(
            texts.iter().any(|text| text.contains(&hint)),
            "palette shows the active key hint {hint:?}: {texts:?}"
        );
    })
    .unwrap();

    let theme_before = cx.update(|cx| Theme::global(cx).is_dark());
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        window.input("theme", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(IndexPath::new(0)).is_none());
        let toggle_theme = action_index(actions::TOGGLE_THEME);
        assert_eq!(
            window.find(IndexPath::new(toggle_theme)).selected(),
            Some(true)
        );
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("palette").is_none());
    })
    .unwrap();
    assert_ne!(cx.update(|cx| Theme::global(cx).is_dark()), theme_before);

    // Clicking a row executes its action and hides the palette.
    cx.dispatch_action(window_handle, actions::OpenPalette);
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("palette").visible());
        window.click(IndexPath::new(action_index(actions::NEW_NOTE)), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("palette").is_none());
        assert!(window.find("note-1").visible());
    })
    .unwrap();

    // The registry's close action hides the palette; Escape cancels it too.
    cx.dispatch_action(window_handle, actions::OpenPalette);
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("palette").visible());
    })
    .unwrap();
    cx.dispatch_action(window_handle, actions::ClosePalette);
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("palette").is_none());
    })
    .unwrap();

    cx.dispatch_action(window_handle, actions::OpenPalette);
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("palette").visible());
        window.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("palette").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn keybindings_page_rebinds_persists_and_resets(cx: &mut TestAppContext) {
    let dir = TempDir::new("keybindings");
    let paths = AppPaths::from_root(dir.path());
    std::fs::write(
        paths.prefs_file(),
        r#"{"future_setting":{"enabled":true},"keybindings":{"future-action":["secondary-f9"]}}"#,
    )
    .unwrap();
    let (handle, _view) = open_app(cx, paths.clone());
    let window_handle = handle.into();

    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("open-keybindings", cx);
    })
    .unwrap();

    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("keybindings-page").visible());
        assert_eq!(window.find("binding-new-note").label(), Some("secondary-n"));
        assert_eq!(
            window.find("binding-delete-note").label(),
            Some("secondary-shift-d")
        );
        assert_eq!(
            window.find("binding-open-palette").label(),
            Some("secondary-shift-p")
        );
        assert!(window.try_find("binding-future-action").is_none());
        assert!(window.try_find("reset-new-note").is_none());
        window.click("rebind-new-note", cx);
    })
    .unwrap();

    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("capture-indicator").visible());
        window.press("secondary-alt-n", cx);
    })
    .unwrap();

    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("capture-indicator").is_none());
        assert_eq!(
            window.find("binding-new-note").label(),
            Some("secondary-alt-n")
        );
        assert!(window.find("reset-new-note").visible());
    })
    .unwrap();
    let saved = read_prefs(&paths);
    assert_eq!(
        saved["keybindings"]["new-note"],
        json!(["secondary-alt-n"])
    );
    assert_eq!(
        saved["keybindings"]["future-action"],
        json!(["secondary-f9"])
    );
    assert_eq!(saved["future_setting"], json!({"enabled": true}));

    // Escape cancels a capture without changing the binding.
    cx.update_window(window_handle, |_, window, cx| {
        window.click("rebind-delete-note", cx);
    })
    .unwrap();
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("capture-indicator").visible());
        window.press("escape", cx);
    })
    .unwrap();
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("capture-indicator").is_none());
        assert_eq!(
            window.find("binding-delete-note").label(),
            Some("secondary-shift-d")
        );
        window.click("reset-new-note", cx);
    })
    .unwrap();
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("binding-new-note").label(), Some("secondary-n"));
        assert!(window.try_find("reset-new-note").is_none());
    })
    .unwrap();
    let saved = read_prefs(&paths);
    assert!(saved["keybindings"].get("new-note").is_none());
    assert_eq!(
        saved["keybindings"]["future-action"],
        json!(["secondary-f9"])
    );
    assert_eq!(saved["future_setting"], json!({"enabled": true}));
}

#[gpui_kit::test]
fn rebound_shortcut_from_page_takes_effect_after_back(cx: &mut TestAppContext) {
    let dir = TempDir::new("rebind-runtime");
    let paths = AppPaths::from_root(dir.path());
    let (handle, _view) = open_app(cx, paths.clone());
    let window_handle = handle.into();

    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("open-keybindings", cx);
    })
    .unwrap();
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("rebind-new-note", cx);
    })
    .unwrap();
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        window.press("secondary-alt-n", cx);
    })
    .unwrap();
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("keybindings-back", cx);
    })
    .unwrap();

    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("notes-app").visible());
        window.press("secondary-n", cx);
    })
    .unwrap();
    assert_eq!(note_count(&paths), 0, "the overridden default key is unbound");
    cx.update_window(window_handle, |_, window, cx| {
        window.press("secondary-alt-n", cx);
    })
    .unwrap();
    assert_eq!(note_count(&paths), 1, "the new key runs the action");
}

#[gpui_kit::test]
fn persisted_keybindings_apply_after_restart_and_update_the_palette_hint(cx: &mut TestAppContext) {
    let dir = TempDir::new("restart");
    let paths = AppPaths::from_root(dir.path());
    std::fs::write(
        paths.prefs_file(),
        r#"{"keybindings":{"new-note":["secondary-alt-n"]}}"#,
    )
    .unwrap();
    let mut restarted = cx.new_app();
    let (restarted_handle, _restarted_view) = open_app(&mut restarted, paths.clone());
    let restarted_window = restarted_handle.into();
    restarted
        .update_window(restarted_window, |_, window, cx| {
            window.render_frame(cx);
            window.press("secondary-n", cx);
        })
        .unwrap();
    assert_eq!(note_count(&paths), 0, "restart keeps the default key unbound");
    restarted
        .update_window(restarted_window, |_, window, cx| {
            window.press("secondary-alt-n", cx);
        })
        .unwrap();
    assert_eq!(note_count(&paths), 1, "restart keeps the override active");

    restarted.dispatch_action(restarted_window, actions::OpenPalette);
    restarted
        .update_window(restarted_window, |_, window, cx| {
            window.render_frame(cx);
            let os = cx.platform_info().os;
            let hint = Kbd::format(&Keystroke::parse_with_os("secondary-alt-n", os).unwrap());
            let texts = window_texts(window);
            assert!(
                texts.iter().any(|text| text.contains(&hint)),
                "palette reflects the overridden hint {hint:?}: {texts:?}"
            );
        })
        .unwrap();
}

#[test]
fn bundled_theme_has_accent_and_meets_wcag_aa_in_light_and_dark() {
    let theme = ThemeFile::bundled();
    assert_ne!(theme.light.accent, theme.dark.accent);
    for dark in [false, true] {
        let palette = theme.palette(dark);
        assert_ne!(palette.accent, palette.background);
        assert_ne!(palette.accent, palette.accent_foreground);
        for (pair, foreground, background) in palette.contrast_pairs() {
            let ratio = foreground.contrast_ratio(background);
            assert!(
                ratio >= 4.5,
                "{pair} in dark={dark} has contrast {ratio:.2}, expected >= 4.5"
            );
        }
        let accent_background = palette.accent.contrast_ratio(palette.background);
        assert!(
            accent_background >= 3.0,
            "accent/background in dark={dark} has contrast {accent_background:.2}, expected >= 3.0"
        );
    }
}

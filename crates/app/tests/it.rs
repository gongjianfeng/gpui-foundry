//! Interaction and state tests for the desktop app.
//!
//! Runs on GPUI's `TestPlatform` (no display server or GPU needed) on macOS
//! and Linux. Pixel tests belong to the separate `screens` target; this binary
//! covers window interactions, persistence and error handling.

#![allow(clippy::unwrap_used)]

extern crate gpui_kit as gpui;

mod common;
{% if preset != "minimal" %}
mod standard;
{% endif %}

use std::{cell::RefCell, rc::Rc};

use app::{
    actions,
    app::AppView,
    env::Hooks,
    notes::NotesModel,
    settings::{Settings, ThemePreference},
};
use app_core::{
    domain::{Note, NoteId, NotesDocument},
    notes::NotesStore,
    paths::AppPaths,
};
use common::{TempDir, open_window};
use gpui_kit::component::Theme;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Keystroke, TestAppContext, WindowHandle, base::Root, px, size,
};

fn open_app(
    cx: &mut TestAppContext,
    paths: AppPaths,
) -> (WindowHandle<Root>, gpui_kit::Entity<AppView>) {
    open_app_with_hooks(cx, paths, Hooks::resolve(|_| None, |_| {}))
}

/// Opens the app with explicit environment hooks; tests keep the hooks
/// independent of the process environment.
fn open_app_with_hooks(
    cx: &mut TestAppContext,
    paths: AppPaths,
    hooks: Hooks,
) -> (WindowHandle<Root>, gpui_kit::Entity<AppView>) {
    cx.update(gpui_kit::init);
    open_window(cx, Some(size(px(960.), px(640.))), |window, cx| {
        cx.new(|cx| AppView::new_with_hooks(window, cx, paths, hooks))
    })
}

fn write_document(paths: &AppPaths, notes: Vec<Note>) {
    let store = NotesStore::new(paths.notes_file());
    store
        .save(&NotesDocument::with_notes(notes))
        .expect("seed notes file");
}

#[gpui_kit::test]
fn window_shows_registry_labels_and_workspace(cx: &mut TestAppContext) {
    let dir = TempDir::new("labels");
    let paths = AppPaths::from_root(dir.path());
    let (handle, _view) = open_app(cx, paths);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("notes-app").visible());
        assert_eq!(
            window.find("new-note").label(),
            Some(actions::label(actions::NEW_NOTE))
        );
        assert_eq!(
            window.find("delete-note").label(),
            Some(actions::label(actions::DELETE_NOTE))
        );
        assert_eq!(
            window.find("toggle-theme").label(),
            Some(actions::label(actions::TOGGLE_THEME))
        );
        assert_eq!(window.find("delete-note").disabled(), Some(true));
        assert!(window.find("notes-empty").visible());
        assert!(window.find("editor-empty").visible());
    })
    .unwrap();
}

#[gpui_kit::test]
fn notes_can_be_created_edited_and_deleted_with_persistence(cx: &mut TestAppContext) {
    let dir = TempDir::new("lifecycle");
    let paths = AppPaths::from_root(dir.path());
    let (handle, _view) = open_app(cx, paths.clone());
    let window_handle = handle.into();

    // Input events are delivered after the window update finishes, so each
    // phase ends with its own update and assertions run in the next one.
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("new-note", cx);
        window.render_frame(cx);
        assert!(window.find("note-1").visible());
        window.click("note-title", cx);
        window.input("First note", cx);
        window.click("note-body", cx);
        window.input("Hello world", cx);
    })
    .unwrap();
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("note-title").value(), Some("First note"));
        assert_eq!(window.find("note-body").value(), Some("Hello world"));
    })
    .unwrap();

    let saved = NotesModel::open(paths.notes_file()).unwrap();
    assert_eq!(saved.notes().len(), 1);
    assert_eq!(saved.notes()[0].title, "First note");
    assert_eq!(saved.notes()[0].body, "Hello world");

    // Create a second note, then select the first one again and delete it.
    cx.update_window(window_handle, |_, window, cx| {
        window.click("new-note", cx);
    })
    .unwrap();
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("note-2").visible());
        assert_eq!(window.find("note-title").value(), Some(""));
        window.click("note-1", cx);
        window.render_frame(cx);
        assert_eq!(window.find("note-title").value(), Some("First note"));
        assert_eq!(window.find("note-body").value(), Some("Hello world"));
        window.click("delete-note", cx);
    })
    .unwrap();
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("note-1").is_none());
        assert!(window.find("note-2").visible());
        assert_eq!(window.find("note-title").value(), Some(""));
    })
    .unwrap();

    let after_delete = NotesModel::open(paths.notes_file()).unwrap();
    assert_eq!(after_delete.notes().len(), 1);
    assert_eq!(after_delete.notes()[0].id, NoteId::new(2));
}

#[gpui_kit::test]
fn persisted_notes_are_restored_on_the_next_open(cx: &mut TestAppContext) {
    let dir = TempDir::new("reload");
    let paths = AppPaths::from_root(dir.path());
    write_document(
        &paths,
        vec![
            Note::new(NoteId::new(4), "Persisted", "from disk", 1_700_000_000),
            Note::new(NoteId::new(5), "", "", 1_700_000_100),
        ],
    );
    let (handle, _view) = open_app(cx, paths);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("note-4").visible());
        assert!(window.find("note-5").visible());
        assert_eq!(window.find("note-title").value(), Some("Persisted"));
        assert_eq!(window.find("note-body").value(), Some("from disk"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn corrupt_notes_file_shows_error_page_until_retry(cx: &mut TestAppContext) {
    let dir = TempDir::new("error");
    let paths = AppPaths::from_root(dir.path());
    std::fs::write(paths.notes_file(), "{ not valid json").unwrap();
    let (handle, _view) = open_app(cx, paths.clone());
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("error-page").visible());
        assert!(window.find("error-retry").visible());
        assert!(window.try_find("notes-app").is_none());

        // Repair the file, then click Retry.
        write_document(
            &paths,
            vec![Note::new(NoteId::new(1), "Recovered", "ok", 1)],
        );
        window.click("error-retry", cx);
        window.render_frame(cx);
        assert!(window.find("notes-app").visible());
        assert!(window.find("note-1").visible());
        assert_eq!(window.find("note-title").value(), Some("Recovered"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn theme_toggle_flips_theme_and_persists_the_preference(cx: &mut TestAppContext) {
    let dir = TempDir::new("theme");
    let paths = AppPaths::from_root(dir.path());
    let (handle, _view) = open_app(cx, paths.clone());
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let before = Theme::global(cx).is_dark();

        window.click("toggle-theme", cx);
        window.render_frame(cx);
        let after_first = Theme::global(cx).is_dark();
        assert_ne!(after_first, before);
        let expected = if after_first {
            ThemePreference::Dark
        } else {
            ThemePreference::Light
        };
        assert_eq!(
            Settings::load(paths.settings_file()).unwrap().theme(),
            expected
        );

        window.click("toggle-theme", cx);
        window.render_frame(cx);
        assert_eq!(Theme::global(cx).is_dark(), before);
        let expected_second = if before {
            ThemePreference::Dark
        } else {
            ThemePreference::Light
        };
        assert_eq!(
            Settings::load(paths.settings_file()).unwrap().theme(),
            expected_second
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn action_dispatch_creates_and_deletes_notes(cx: &mut TestAppContext) {
    let dir = TempDir::new("dispatch");
    let paths = AppPaths::from_root(dir.path());
    let (handle, _view) = open_app(cx, paths);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
    })
    .unwrap();
    cx.dispatch_action(handle.into(), actions::NewNote);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("note-1").visible());
    })
    .unwrap();
    cx.dispatch_action(handle.into(), actions::DeleteNote);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("note-1").is_none());
        assert!(window.find("notes-empty").visible());
    })
    .unwrap();
}

#[gpui::test]
fn action_registry_bindings_resolve_for_every_key(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        actions::register(cx, "demo");
        let os = cx.platform_info().os;
        for def in actions::ACTIONS {
            for key in def.keys {
                let keystroke = Keystroke::parse_with_os(key, os).unwrap();
                let bindings = cx.all_bindings_for_input(&[keystroke]);
                assert!(
                    !bindings.is_empty(),
                    "no binding registered for {} ({key})",
                    def.id
                );
            }
        }
    });
}

#[gpui_kit::test]
fn visual_test_context_can_simulate_actions_and_typing(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let dir = TempDir::new("visual");
    let paths = AppPaths::from_root(dir.path());
    let (root, vcx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| AppView::new(window, cx, paths.clone()));
        Root::new(view, window, cx)
    });
    let _ = root;
    vcx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.find("notes-app").visible());
    });
    vcx.dispatch_action(actions::NewNote);
    vcx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.find("note-1").visible());
        window.click("note-title", cx);
    });
    vcx.simulate_input("Typed in VisualTestContext");
    vcx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("note-title").value(),
            Some("Typed in VisualTestContext")
        );
    });
    let saved = NotesModel::open(paths.notes_file()).unwrap();
    assert_eq!(saved.notes()[0].title, "Typed in VisualTestContext");
}

#[gpui::test]
fn theme_apply_installs_the_bundled_palette(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        assert!(!Theme::global(cx).is_dark());
        app::theme::apply(cx, true);
        assert!(Theme::global(cx).is_dark());
        assert_eq!(
            Theme::global(cx).background,
            app::theme::HexColor::parse("#18181b").unwrap().hsla()
        );
        app::theme::apply(cx, false);
        assert!(!Theme::global(cx).is_dark());
        assert_eq!(
            Theme::global(cx).background,
            app::theme::HexColor::parse("#ffffff").unwrap().hsla()
        );
    });
}

#[gpui_kit::test]
fn app_theme_env_overrides_the_startup_theme_without_writing_settings(cx: &mut TestAppContext) {
    let dir = TempDir::new("app-theme-env");
    let paths = AppPaths::from_root(dir.path());
    std::fs::write(paths.settings_file(), r#"{"theme":"light"}"#).unwrap();
    let hooks = Hooks::resolve(
        |key| (key == "APP_THEME").then(|| "dark".to_owned()),
        |_| {},
    );
    let (handle, _view) = open_app_with_hooks(cx, paths.clone(), hooks);
    cx.update_window(handle.into(), |_, _window, cx| {
        assert!(Theme::global(cx).is_dark(), "APP_THEME=dark wins over settings");
    })
    .unwrap();
    assert_eq!(
        Settings::load(paths.settings_file()).unwrap().theme(),
        ThemePreference::Light,
        "the override does not rewrite settings.json"
    );
}

#[gpui_kit::test]
fn app_dry_run_logs_actions_and_leaves_files_untouched(cx: &mut TestAppContext) {
    let dir = TempDir::new("dry-run");
    let paths = AppPaths::from_root(dir.path());
    let seeded = NotesDocument::with_notes(vec![Note::new(NoteId::new(1), "Seed", "kept", 1)]);
    NotesStore::new(paths.notes_file()).save(&seeded).unwrap();
    std::fs::write(paths.settings_file(), r#"{"theme":"light"}"#).unwrap();
    let notes_before = std::fs::read(paths.notes_file()).unwrap();
    let settings_before = std::fs::read(paths.settings_file()).unwrap();

    let log = Rc::new(RefCell::new(Vec::new()));
    let sink_log = Rc::clone(&log);
    let hooks = Hooks::resolve(
        |key| (key == "APP_DRY_RUN").then(|| "1".to_owned()),
        move |line| sink_log.borrow_mut().push(line.to_owned()),
    );
    let (handle, _view) = open_app_with_hooks(cx, paths.clone(), hooks);
    let window_handle = handle.into();

    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("new-note", cx);
    })
    .unwrap();
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("note-2").visible(), "the window reflects the in-memory note");
        window.click("note-title", cx);
        window.input("Dry run title", cx);
    })
    .unwrap();
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("note-title").value(), Some("Dry run title"));
        window.click("toggle-theme", cx);
    })
    .unwrap();
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("notes-app").visible());
    })
    .unwrap();

    assert_eq!(
        std::fs::read(paths.notes_file()).unwrap(),
        notes_before,
        "dry run must not rewrite notes.json"
    );
    assert_eq!(
        std::fs::read(paths.settings_file()).unwrap(),
        settings_before,
        "dry run must not rewrite settings.json"
    );
    let lines = log.borrow();
    for expected in [
        "[dry-run] enabled (no files will be written)",
        "[dry-run] NewNote",
        "[dry-run] EditNote",
        "[dry-run] ToggleTheme",
    ] {
        assert!(
            lines.iter().any(|line| line == expected),
            "missing {expected:?} in {lines:?}"
        );
    }
}

#[test]
fn renovate_config_updates_gpui_kit_weekly_with_release_notes_and_checklist() {
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../../../.github/renovate.json")).unwrap();
    assert_eq!(config["schedule"], serde_json::json!(["* * * * 1"]));
    assert_eq!(config["timezone"], "UTC");
    let extends = config["extends"].as_array().unwrap();
    assert!(extends.iter().any(|value| value == "config:recommended"));
    let rules = config["packageRules"].as_array().unwrap();
    let rule = rules
        .iter()
        .find(|rule| rule["matchPackageNames"] == serde_json::json!(["gpui-kit"]))
        .expect("a package rule for gpui-kit");
    assert!(
        rule["matchManagers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|manager| manager == "cargo")
    );
    assert_eq!(rule["rangeStrategy"], "replace");
    assert_eq!(rule["fetchChangeLogs"], "pr");
    assert_eq!(rule["automerge"], false);
    let template = rule["prBodyTemplate"].as_str().unwrap();
    let changelogs_placeholder = concat!("{", "{changelogs}", "}");
    assert!(
        template.contains(changelogs_placeholder),
        "the PR body must include the release notes excerpt: {template}"
    );
    let notes = rule["prBodyNotes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(serde_json::Value::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    for needle in [
        "mise run check",
        "mise run screens",
        "crates/app/tests/screens/linux/",
        "docs/lessons.md",
        "docs/upgrading.md",
    ] {
        assert!(notes.contains(needle), "checklist mentions {needle:?}: {notes}");
    }
}

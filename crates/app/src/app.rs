//! Root view, window setup and action handlers.
//!
//! This module is the only place that wires the sibling modules together:
//! [`crate::actions`] supplies labels, tooltips, bindings and menus,
//! [`crate::theme`] paints the palette, [`crate::settings`] persists the
//! appearance choice, [`crate::notes`] owns the document, and
//! [`crate::error_page`] takes over when the notes file cannot be loaded.

use gpui_kit::component::{
    ActiveTheme as _, Disableable as _,
    button::Button,
    input::{Input, InputEditsEvent, InputState},
    Theme,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Bounds, ClickEvent, Context, Entity, IntoElement, Render, Subscription,
    TestSupportExt as _, TitlebarOptions, Window, WindowAppearance, WindowBounds, WindowOptions,
    div, point, px, size,
};

use app_core::{
    domain::NoteId,
    now_unix,
    paths::AppPaths,
};

use crate::actions::{self, DeleteNote, NewNote, Quit, ToggleTheme};
use crate::error_page::ErrorPage;
use crate::notes::NotesModel;
use crate::settings::{Settings, ThemePreference};
use crate::theme;

/// Application window title and Linux/Windows app id.
pub const WINDOW_TITLE: &str = app_core::APP_ID;

/// Launches the single application window.
pub fn run() {
    gpui_kit::application()
        .with_assets(crate::assets::AppAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            actions::register(cx, WINDOW_TITLE);
            let paths = AppPaths::resolve(app_core::APP_ID);
            gpui_kit::open_window(window_options(), cx, |window, cx| {
                cx.new(|cx| AppView::new(window, cx, paths))
            })
            .detach_and_log_err(cx);
        });
}

/// Builds the options for the single application window.
///
/// The screenshot test opens the same window through the headless renderer so
/// it captures the real title, size and app id rather than a copy.
#[must_use]
pub fn window_options() -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(120.), px(120.)),
            size: size(px(960.), px(640.)),
        })),
        titlebar: Some(TitlebarOptions {
            title: Some(WINDOW_TITLE.into()),
            appears_transparent: false,
            traffic_light_position: None,
        }),
        app_id: Some(WINDOW_TITLE.to_owned()),
        ..Default::default()
    }
}

fn window_is_dark(window: &Window) -> bool {
    matches!(
        window.appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// What the root view is currently showing.
enum ViewState {
    Ready(NotesModel),
    Error { message: String },
}

/// Root view of the application.
pub struct AppView {
    paths: AppPaths,
    settings: Settings,
    state: ViewState,
    title_input: Entity<InputState>,
    body_input: Entity<InputState>,
    focus_handle: gpui_kit::FocusHandle,
    _subscriptions: Vec<Subscription>,
    status: Option<String>,
}

impl AppView {
    /// Builds the view, loading settings and the notes file from `paths`.
    ///
    /// A corrupt settings file falls back to defaults; a corrupt notes file
    /// switches the view to [`ErrorPage`] until the user retries.
    pub fn new(window: &mut Window, cx: &mut Context<Self>, paths: AppPaths) -> Self {
        let settings_path = paths.settings_file();
        let settings =
            Settings::load(&settings_path).unwrap_or_else(|_| Settings::empty(settings_path));
        let system_dark = window_is_dark(window);
        theme::apply(cx, settings.theme().is_dark(system_dark));

        let title_input = cx.new(|cx| InputState::new(window, cx).placeholder("Title"));
        let body_input = cx.new(|cx| InputState::new(window, cx).placeholder("Content"));
        let subscriptions = vec![
            cx.subscribe(&title_input, Self::on_input_edits),
            cx.subscribe(&body_input, Self::on_input_edits),
        ];
        let state = match NotesModel::open(paths.notes_file()) {
            Ok(model) => ViewState::Ready(model),
            Err(error) => ViewState::Error {
                message: error.to_string(),
            },
        };
        let focus_handle = cx.focus_handle();
        let mut view = Self {
            paths,
            settings,
            state,
            title_input,
            body_input,
            focus_handle,
            _subscriptions: subscriptions,
            status: None,
        };
        view.sync_inputs(window, cx);
        view.focus_handle.focus(window, cx);
        view
    }

    /// Copies the selected note's text into the inputs.
    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (title, body) = match &self.state {
            ViewState::Ready(model) => model.selected_note().map_or_else(
                || (String::new(), String::new()),
                |note| (note.title.clone(), note.body.clone()),
            ),
            ViewState::Error { .. } => return,
        };
        self.title_input
            .update(cx, |state, cx| state.set_value(title, window, cx));
        self.body_input
            .update(cx, |state, cx| state.set_value(body, window, cx));
    }

    /// Persists an input edit onto the selected note.
    ///
    /// `InputEditsEvent` carries an immutable snapshot of the text after the
    /// edit, so this works while the emitting input is still mid-update. The
    /// other input is only read, never mutated here.
    #[allow(clippy::needless_pass_by_value)] // entity subscription callbacks pass the emitter by value
    fn on_input_edits(
        &mut self,
        input: Entity<InputState>,
        event: &InputEditsEvent,
        cx: &mut Context<Self>,
    ) {
        let Some((_, snapshot)) = event.edits().last() else {
            return;
        };
        let edited = snapshot.to_string();
        let is_title = input.entity_id() == self.title_input.entity_id();
        let other = if is_title {
            self.body_input.read(cx).value().to_string()
        } else {
            self.title_input.read(cx).value().to_string()
        };
        let (title, body) = if is_title {
            (edited, other)
        } else {
            (other, edited)
        };
        let result = match &mut self.state {
            ViewState::Ready(model) => model.update_selected(title, body, now_unix()),
            ViewState::Error { .. } => return,
        };
        match result {
            Ok(true) => self.status = None,
            Ok(false) => {}
            Err(error) => self.status = Some(format!("Could not save note: {error}")),
        }
        cx.notify();
    }

    fn create_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let result = match &mut self.state {
            ViewState::Ready(model) => model.create("", "", now_unix()).map(|_| ()),
            ViewState::Error { .. } => return,
        };
        match result {
            Ok(()) => {
                self.status = None;
                self.sync_inputs(window, cx);
            }
            Err(error) => self.status = Some(format!("Could not create note: {error}")),
        }
        cx.notify();
    }

    fn delete_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let result = match &mut self.state {
            ViewState::Ready(model) => model.delete_selected(),
            ViewState::Error { .. } => return,
        };
        match result {
            Ok(true) => {
                self.status = None;
                self.sync_inputs(window, cx);
            }
            Ok(false) => {}
            Err(error) => self.status = Some(format!("Could not delete note: {error}")),
        }
        cx.notify();
    }

    fn select_note(&mut self, id: NoteId, window: &mut Window, cx: &mut Context<Self>) {
        let selected = match &mut self.state {
            ViewState::Ready(model) => model.select(id),
            ViewState::Error { .. } => false,
        };
        if selected {
            self.sync_inputs(window, cx);
        }
        cx.notify();
    }

    fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        let currently_dark = Theme::global(cx).is_dark();
        let next = if currently_dark {
            ThemePreference::Light
        } else {
            ThemePreference::Dark
        };
        self.settings.set_theme(next);
        let save_result = self.settings.save();
        theme::apply(cx, next.is_dark(false));
        self.status = save_result
            .err()
            .map(|error| format!("Could not save settings: {error}"));
        cx.notify();
    }

    fn retry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match NotesModel::open(self.paths.notes_file()) {
            Ok(model) => {
                self.state = ViewState::Ready(model);
                self.status = None;
                self.sync_inputs(window, cx);
            }
            Err(error) => {
                self.state = ViewState::Error {
                    message: error.to_string(),
                };
            }
        }
        cx.notify();
    }

    fn on_new_note_click(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.create_note(window, cx);
    }

    fn on_delete_note_click(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.delete_note(window, cx);
    }

    fn on_toggle_theme_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_theme(cx);
    }

    fn on_retry_click(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.retry(window, cx);
    }

    fn on_action_new_note(&mut self, _: &NewNote, window: &mut Window, cx: &mut Context<Self>) {
        self.create_note(window, cx);
    }

    fn on_action_delete_note(
        &mut self,
        _: &DeleteNote,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.delete_note(window, cx);
    }

    fn on_action_toggle_theme(
        &mut self,
        _: &ToggleTheme,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_theme(cx);
    }

    #[allow(clippy::unused_self)]
    fn on_action_quit(&mut self, _: &Quit, _: &mut Window, cx: &mut Context<Self>) {
        cx.quit();
    }

    fn render_header(model: &NotesModel, cx: &mut Context<Self>) -> AnyElement {
        let border = cx.theme().border;
        let mut delete_button = Button::new("delete-note")
            .label(actions::label(actions::DELETE_NOTE))
            .tooltip(actions::tooltip(actions::DELETE_NOTE))
            .on_click(cx.listener(Self::on_delete_note_click));
        if model.selected().is_none() {
            delete_button = delete_button.disabled(true);
        }
        div()
            .flex()
            .items_center()
            .justify_between()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(border)
            .child(div().text_lg().child("Notes"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("toggle-theme")
                            .label(actions::label(actions::TOGGLE_THEME))
                            .tooltip(actions::tooltip(actions::TOGGLE_THEME))
                            .on_click(cx.listener(Self::on_toggle_theme_click)),
                    )
                    .child(
                        Button::new("new-note")
                            .label(actions::label(actions::NEW_NOTE))
                            .tooltip(actions::tooltip(actions::NEW_NOTE))
                            .on_click(cx.listener(Self::on_new_note_click)),
                    )
                    .child(delete_button),
            )
            .into_any_element()
    }

    fn render_sidebar(model: &NotesModel, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let background = theme.background;
        let foreground = theme.foreground;
        let muted = theme.muted;
        let muted_foreground = theme.muted_foreground;
        let border = theme.border;

        let rows = model.notes().iter().map(|note| {
            let id = note.id;
            let row_background = if model.selected() == Some(id) {
                background
            } else {
                muted
            };
            div()
                .id(format!("note-{}", id.get()))
                .test_support()
                .px_3()
                .py_2()
                .rounded_md()
                .bg(row_background)
                .text_color(foreground)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.select_note(id, window, cx);
                }))
                .child(note.display_title().to_owned())
                .into_any_element()
        });

        div()
            .w(px(240.))
            .h_full()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .border_r_1()
            .border_color(border)
            .bg(muted)
            .children(rows)
            .when(model.notes().is_empty(), |this| {
                this.child(
                    div()
                        .id("notes-empty")
                        .test_support()
                        .px_2()
                        .py_2()
                        .text_sm()
                        .text_color(muted_foreground)
                        .child("No notes yet"),
                )
            })
            .into_any_element()
    }

    fn render_editor(&self, model: &NotesModel, cx: &mut Context<Self>) -> AnyElement {
        let muted_foreground = cx.theme().muted_foreground;
        model.selected_note().map_or_else(
            || {
                div()
                    .id("editor-empty")
                    .test_support()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(muted_foreground)
                    .child("Select or create a note")
                    .into_any_element()
            },
            |_| {
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_4()
                    .child(
                        Input::new(&self.title_input)
                            .id("note-title")
                            .aria_label("Note title"),
                    )
                    .child(
                        Input::new(&self.body_input)
                            .id("note-body")
                            .aria_label("Note body"),
                    )
                    .into_any_element()
            },
        )
    }

    fn render_notes(&self, model: &NotesModel, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let background = theme.background;
        let foreground = theme.foreground;
        let danger = theme.danger;
        let header = Self::render_header(model, cx);
        let sidebar = Self::render_sidebar(model, cx);
        let editor = self.render_editor(model, cx);

        div()
            .id("notes-app")
            .test_support()
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(background)
            .text_color(foreground)
            .on_action(cx.listener(Self::on_action_new_note))
            .on_action(cx.listener(Self::on_action_delete_note))
            .on_action(cx.listener(Self::on_action_toggle_theme))
            .on_action(cx.listener(Self::on_action_quit))
            .child(header)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .child(sidebar)
                    .child(editor),
            )
            .when_some(self.status.clone(), |this, status| {
                this.child(
                    div()
                        .id("status-message")
                        .test_support()
                        .px_4()
                        .py_2()
                        .text_sm()
                        .text_color(danger)
                        .child(status),
                )
            })
            .into_any_element()
    }
}

impl Render for AppView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.state {
            ViewState::Error { message } => ErrorPage::new(message.clone())
                .on_retry(cx.listener(Self::on_retry_click))
                .into_any_element(),
            ViewState::Ready(model) => self.render_notes(model, cx),
        }
    }
}

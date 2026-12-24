//! Full-window error page.
//!
//! Shown instead of the notes workspace when the notes file cannot be loaded
//! (for example after a manual edit left invalid JSON). The page keeps the
//! message and offers a Retry button wired by the caller.

use std::rc::Rc;

use gpui_kit::component::{ActiveTheme as _, button::Button};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, IntoElement, RenderOnce, SharedString, TestSupportExt as _, Window, div, px,
};

type RetryHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Full-window fallback view with a message and an optional Retry action.
#[derive(IntoElement)]
pub struct ErrorPage {
    message: SharedString,
    on_retry: Option<RetryHandler>,
}

impl ErrorPage {
    /// Creates an error page showing `message`.
    pub fn new(message: impl Into<SharedString>) -> Self {
        Self {
            message: message.into(),
            on_retry: None,
        }
    }

    /// Adds a Retry button handler.
    #[must_use]
    pub fn on_retry(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_retry = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ErrorPage {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let mut retry = Button::new("error-retry").label("Retry");
        if let Some(handler) = self.on_retry {
            retry = retry.on_click(move |event, window, cx| handler(event, window, cx));
        }
        div()
            .id("error-page")
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .p_8()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(div().text_xl().child("Could not load notes"))
            .child(
                div()
                    .max_w(px(520.))
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(self.message),
            )
            .child(retry)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn builder_stores_message_and_handler() {
        let page = ErrorPage::new("boom").on_retry(|_, _, _| {});
        assert_eq!(page.message, "boom");
        assert!(page.on_retry.is_some());
        assert!(ErrorPage::new("x").on_retry.is_none());
    }
}

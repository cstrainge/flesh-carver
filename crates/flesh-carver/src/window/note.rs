//! One line about why a marked moment sucks, for a recording.

use flesh_viewport::{
    colors::{EDGE, PANEL},
    desk::Action,
};
use gpui::{AnyElement, Context, Entity, Subscription, Window, div, prelude::*, px};
use gpui_component::input::{Escape, Input, InputEvent, InputState};

use super::Shell;
use crate::{look::DEEP, paint::color as tint};

/// It is there as long as the app wants to know.
pub struct Note {
    /// The mark that it is about.
    mark: usize,
    pub field: Entity<InputState>,
    _heard: Subscription,
}

impl Shell {
    /// Opens or closes it if the app wants that.
    pub fn follow_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mark = self.app.desk().asks_why;
        if self.note.as_ref().map(|note| note.mark) == mark {
            return;
        }
        let was_open = self.note.take().is_some();
        if let Some(mark) = mark {
            let field = cx
                .new(|cx| InputState::new(window, cx).placeholder("What sucks? Enter to keep it"));
            field.update(cx, |field, cx| field.focus(window, cx));
            let heard = cx.subscribe_in(&field, window, |shell, _, event, window, cx| {
                // A click elsewhere keeps it too.
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    shell.keep_note(window, cx);
                }
            });
            self.note = Some(Note {
                mark,
                field,
                _heard: heard,
            });
        } else if was_open {
            window.focus(&self.focus, cx);
        }
        let is_open = self.note.is_some();
        self.app.set_panels(is_open, is_open);
        cx.notify();
    }

    /// Hands over what was typed, if there is a note.
    pub fn keep_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(note) = &self.note else {
            return;
        };
        let text = note.field.read(cx).value().to_string();
        self.end_note(text, window, cx);
    }

    fn end_note(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        // First, or losing the keyboard would end it once more.
        self.note = None;
        window.focus(&self.focus, cx);
        self.app.set_panels(false, false);
        self.app.answer(vec![Action::SayWhy(text)], None, false);
        self.follow(window, cx);
        cx.notify();
    }

    pub fn show_note(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let note = self.note.as_ref()?;
        let field = div()
            .w(px(420.0))
            .max_w_full()
            .p_3()
            .rounded_xl()
            .border_1()
            .border_color(tint(EDGE))
            .bg(tint(PANEL))
            // A click on it is not one beside it.
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // Before the field takes it for itself.
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                cx.stop_propagation();
                this.end_note(String::new(), window, cx);
            }))
            .child(
                div()
                    .rounded(px(7.0))
                    .bg(tint(DEEP))
                    .child(Input::new(&note.field).appearance(false)),
            );
        let all = div()
            .absolute()
            .inset_0()
            .p_4()
            .flex()
            .items_center()
            .justify_center()
            .child(field);
        Some(all.into_any_element())
    }
}

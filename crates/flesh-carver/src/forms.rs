//! What is typed in the panel before anything happens: the names of a new slider or a new
//! expression.

use flesh_viewport::{
    colors::DIM,
    desk::{Action, Desk},
    plain,
    settings::{Group, Own, Setting},
};
use gpui::{AnyElement, Context, Entity, Subscription, Window, div, prelude::*, px};
use gpui_component::input::{Escape, Input, InputEvent, InputState};

use crate::{
    look::{DEEP, button, dead_button, with_tip},
    paint::color as tint,
    window::Shell,
};

pub struct Form {
    kind: Kind,
    pub inputs: Vec<Entity<InputState>>,
    _heard: Vec<Subscription>,
}

/// Which form it is. Another one starts out empty.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// With the number that the app gave it.
    Slider(usize),
    Expression,
}

impl Shell {
    /// Has the form that one of these groups needs, if one does.
    pub fn fill_form(&mut self, groups: &[Group], window: &mut Window, cx: &mut Context<Self>) {
        let has = |own: Own| {
            let mut settings = groups.iter().flat_map(|group| &group.settings);
            settings.any(|setting| matches!(setting, Setting::Own(other) if *other == own))
        };
        let desk = self.app.desk();
        let kind = if has(Own::SliderForm) {
            Some(Kind::Slider(desk.form))
        } else if has(Own::NewExpression) && self.side.picks_expression {
            Some(Kind::Expression)
        } else {
            self.side.picks_expression = false;
            None
        };
        if self.side.form.as_ref().map(|form| form.kind) == kind {
            return;
        }
        self.side.form = None;
        let Some(kind) = kind else {
            return;
        };
        let (texts, is_first) = match kind {
            Kind::Slider(_) => {
                let slider = match &desk.shaping {
                    Some(slider) => slider.as_ref(),
                    None => {
                        let mut all = desk.sliders.iter();
                        all.find(|slider| desk.naming == Some(&slider.name))
                    }
                };
                let label = slider.map(|slider| slider.label.clone());
                let group = slider.and_then(|slider| slider.group.clone());
                let texts = vec![
                    ("Its name", label.unwrap_or_default()),
                    ("Title (if you like)", group.unwrap_or_default()),
                ];
                // Someone who reshapes needs the keys for the tools first.
                (texts, desk.shaping.is_none())
            }
            Kind::Expression => (vec![("A name of your own", String::new())], true),
        };
        let mut heard = Vec::new();
        let mut inputs = Vec::new();
        for (hint, text) in texts {
            let input = cx.new(|cx| {
                let mut input = InputState::new(window, cx).placeholder(hint);
                input.set_value(text, window, cx);
                input
            });
            heard.push(cx.subscribe_in(&input, window, Self::hear_form));
            inputs.push(input);
        }
        if is_first {
            inputs[0].update(cx, |input, cx| input.focus(window, cx));
        }
        self.side.form = Some(Form {
            kind,
            inputs,
            _heard: heard,
        });
    }

    fn hear_form(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Focus => self.app.set_panels(true, true),
            InputEvent::Blur => self.app.set_panels(false, false),
            InputEvent::PressEnter { .. } => self.finish_form(window, cx),
            // Whether it can be finished depends on it.
            InputEvent::Change => {}
        }
        cx.notify();
    }

    fn typed_names(&self, cx: &Context<Self>) -> Vec<String> {
        let inputs = self.side.form.iter().flat_map(|form| &form.inputs);
        inputs
            .map(|input| input.read(cx).value().to_string())
            .collect()
    }

    fn finish_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let names = self.typed_names(cx);
        if names.first().is_none_or(|name| name.trim().is_empty()) {
            return;
        }
        let action = match &names[..] {
            [label, group] => {
                let [label, group] = [label, group].map(String::clone);
                match self.app.desk().shaping.is_some() {
                    true => Action::FinishSlider(label, group),
                    false => Action::LabelSlider(label, group),
                }
            }
            [name, ..] => Action::NewExpression(name.clone()),
            [] => return,
        };
        self.side.picks_expression = false;
        // It takes the keyboard from the form too.
        self.act(action, window, cx);
    }

    fn form_fields(&self, cx: &mut Context<Self>) -> Vec<impl IntoElement + use<>> {
        let inputs = self.side.form.iter().flat_map(|form| &form.inputs);
        let fields = inputs.map(|input| {
            div()
                .rounded(px(7.0))
                .bg(tint(DEEP))
                .child(Input::new(input).appearance(false))
                // Before the field takes it for itself.
                .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                    cx.stop_propagation();
                    this.leave_field(window, cx);
                }))
        });
        fields.collect()
    }

    /// The name of a slider and the title that it goes under.
    pub fn slider_form(&self, desk: &Desk<'_>, cx: &mut Context<Self>) -> AnyElement {
        let names = self.typed_names(cx);
        let has_name = names.first().is_some_and(|name| !name.trim().is_empty());
        let done = if has_name {
            button("finish the slider", true)
                .on_click(cx.listener(|this, _, window, cx| this.finish_form(window, cx)))
        } else {
            dead_button("finish the slider", "Give it a name first")
        };
        let cancel = match desk.shaping.is_some() {
            true => Action::CancelSlider,
            false => Action::KeepName,
        };
        let cancel = button("drop the slider", false)
            .child("Cancel")
            .on_click(cx.listener(move |this, _, window, cx| {
                this.act(cancel.clone(), window, cx);
            }));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .children(self.form_fields(cx))
            .child(div().flex().gap_2().child(done.child("Done")).child(cancel))
            .into_any_element()
    }

    /// A button that lists what a face can do, for the next expression.
    pub fn expression_form(&self, desk: &Desk<'_>, cx: &mut Context<Self>) -> AnyElement {
        let is_open = self.side.picks_expression;
        let opener = button("new expression", is_open)
            .child("+ New expression")
            .on_click(cx.listener(move |this, _, _, cx| {
                this.side.picks_expression = !is_open;
                cx.notify();
            }));
        let opener = with_tip(
            opener,
            "Pick what to call it, then drag the face into it. A slider plays it from then on.",
        );
        let all = div().flex().flex_col().gap_2().child(opener);
        if !is_open {
            return all.into_any_element();
        }
        all.children(self.form_fields(cx))
            .child(
                div()
                    .text_color(tint(DIM))
                    .child("Or one that face capture knows:"),
            )
            .child(self.presses("known", &plain::known_expressions(desk), cx))
            .into_any_element()
    }
}

//! Step indicator (`design/system/components/StepIndicator`): progress through
//! a multi-step flow — the installer, first-run setup. At most seven steps,
//! one- or two-word labels.
//!
//! ```text
//! use ewe::widget::{step, step_indicator, StepState::*};
//! step_indicator([
//!     step("Language", Done), step("Keyboard", Done), step("Disk", Current),
//!     step("Account", Upcoming), step("Install", Upcoming),
//! ])
//! .on_select(Msg::GoToStep)                  // done steps are clickable
//! step_indicator([step("Choose a disk", Done).description("Samsung 990 Pro · 1 TB"), …]).vertical()
//! ```

use iced::widget::{Column, Row, button as iced_button, column, container, row, space, text};
use iced::{Alignment, Length, Padding, Pixels};

use crate::focus::{Ring, focusable};
use crate::icon::icon;
use crate::theme::{self, Button as BtnClass, Container, Text as TextClass, Theme, bg, outline};
use crate::typography::{Type, apply};
use crate::{Element, font};

/// Where a step is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StepState {
    /// A `border-strong` ring with the number; `text-muted` label.
    #[default]
    Upcoming,
    /// `accent` fill, number in `on-accent`; `text-primary` 500 label.
    Current,
    /// `accent-subtle` fill with a `check`; `text-secondary` label.
    Done,
    /// A `danger` ring with an `x`; `text-muted` label.
    Error,
}

/// One step. Build with [`step`].
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    label: String,
    description: Option<String>,
    state: StepState,
}

/// A step with a label and a state.
pub fn step(label: impl Into<String>, state: StepState) -> Step {
    Step { label: label.into(), description: None, state }
}

impl Step {
    /// A caption under the label (the vertical form).
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
}

/// A step indicator. Build with [`step_indicator`].
pub struct StepIndicator<'a, Message> {
    steps: Vec<Step>,
    vertical: bool,
    on_select: Option<Box<dyn Fn(usize) -> Message + 'a>>,
}

/// The steps, in order.
pub fn step_indicator<'a, Message>(steps: impl IntoIterator<Item = Step>) -> StepIndicator<'a, Message> {
    StepIndicator { steps: steps.into_iter().collect(), vertical: false, on_select: None }
}

impl<'a, Message: Clone + 'a> StepIndicator<'a, Message> {
    /// The vertical form, with descriptions.
    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self
    }
    /// Let people go back to a done step by clicking it.
    pub fn on_select(mut self, f: impl Fn(usize) -> Message + 'a) -> Self {
        self.on_select = Some(Box::new(f));
        self
    }
}

fn dot<'a, Message: 'a>(n: usize, state: StepState) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let content: Element<'a, Message> = match state {
        StepState::Done => icon("check").px(s.icon_sm).into(),
        StepState::Error => icon("x").px(s.icon_sm).into(),
        _ => text(n.to_string())
            .size(s.font_xs)
            .line_height(Pixels(s.line_xs))
            .font(font::mono(iced::font::Weight::Medium))
            .into(),
    };
    container(content)
        .center(s.control_sm)
        .class(Container::custom(move |th: &Theme| {
            let tk = th.tokens();
            let c = &tk.color;
            let (fill, line, fg) = match state {
                StepState::Upcoming => (None, Some(c.border_strong), c.text_secondary),
                StepState::Current => (Some(c.accent), Some(c.accent), c.on_accent),
                StepState::Done => (Some(c.accent_subtle), None, c.accent_text),
                StepState::Error => (None, Some(c.danger), c.danger),
            };
            container::Style {
                background: fill.map(bg),
                text_color: Some(theme::color(fg)),
                border: match line {
                    Some(l) => outline(l, tk.shape.border_1, tk.shape.full),
                    None => theme::rounded(tk.shape.full),
                },
                ..container::Style::default()
            }
        }))
        .into()
}

/// Whether the connector between two steps is drawn done (`accent-text`):
/// the step before it is done and the flow went on — not into an error.
pub fn connects(before: StepState, after: StepState) -> bool {
    before == StepState::Done && matches!(after, StepState::Done | StepState::Current)
}

fn line<'a, Message: 'a>(done: bool, vertical: bool) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let bw = t.shape.border_1;
    let paint = Container::custom(move |th: &Theme| {
        let c = th.colors();
        container::Style {
            background: Some(bg(if done { c.accent_text } else { c.border_subtle })),
            ..container::Style::default()
        }
    });
    if vertical {
        // centred under the 24px dot
        container(container(space()).width(bw).height(s.space_md).class(paint))
            .padding(Padding { left: (s.control_sm - bw) / 2.0, ..Padding::ZERO })
            .into()
    } else {
        container(space()).width(Length::Fill).height(bw).class(paint).into()
    }
}

impl<'a, Message: Clone + 'a> From<StepIndicator<'a, Message>> for Element<'a, Message> {
    fn from(si: StepIndicator<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let n = si.steps.len();
        let mut items: Vec<Element<'a, Message>> = Vec::new();
        for (i, st) in si.steps.iter().enumerate() {
            let label_class = match st.state {
                StepState::Upcoming | StepState::Error => TextClass::Muted,
                StepState::Current => TextClass::Primary,
                StepState::Done => TextClass::Secondary,
            };
            let ty = if st.state == StepState::Current { Type::BodyStrong } else { Type::Body };
            let mut label =
                column![apply(text(st.label.clone()), ty).class(label_class).wrapping(text::Wrapping::None)];
            if let (Some(d), true) = (&st.description, si.vertical) {
                label = label
                    .push(apply(text(d.clone()), Type::Caption).class(TextClass::Muted).wrapping(text::Wrapping::None));
            }
            let body = row![dot(i + 1, st.state), label].spacing(s.space_s).align_y(Alignment::Center);
            let item: Element<'a, Message> = match (&si.on_select, st.state) {
                (Some(f), StepState::Done) => {
                    let m = f(i);
                    focusable(iced_button(body).padding(0).class(BtnClass::Plain).on_press(m.clone()))
                        .on_activate(m)
                        .ring(Ring::Outside)
                        .radius(t.shape.full)
                        .into()
                }
                _ => body.into(),
            };
            items.push(item);
            if i + 1 < n {
                let next = si.steps[i + 1].state;
                items.push(line(connects(st.state, next), si.vertical));
            }
        }
        if si.vertical {
            Column::with_children(items).into()
        } else {
            // the lines share what is left
            Row::with_children(items).spacing(s.space_s).align_y(Alignment::Center).width(Length::Fill).into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connectors_light_up_behind_progress_only() {
        use StepState::*;
        assert!(connects(Done, Done));
        assert!(connects(Done, Current));
        assert!(!connects(Done, Error), "a failed step keeps its connector grey");
        assert!(!connects(Current, Upcoming));
        assert!(!connects(Upcoming, Upcoming));
    }
}

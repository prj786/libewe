//! Install wizard (`design/system/components/InstallWizard`): a multi-step
//! flow, such as installing ewe or first-run setup — one decision per step.
//!
//! ```ignore
//! use ewe::widget::{install_wizard, wizard_choice, checkbox, inline_alert};
//! install_wizard(["Language", "Keyboard", "Disk", "Account", "Install"], self.step)
//!     .title("Where should ewe go?")
//!     .description("Choose a disk and how to use it. You can change your mind until the last step.")
//!     .push(wizard_choice("Erase Samsung 990 Pro and install ewe", self.disk == Erase)
//!         .icon("hard-drive").description("1 TB · everything on this disk will be deleted")
//!         .on_press(Msg::Disk(Erase)))
//!     .push(checkbox("Encrypt the disk", self.encrypt).on_toggle(Msg::Encrypt))
//!     .can_continue(self.disk.is_some())
//!     .on_back(Msg::Back)
//!     .on_continue(Msg::Continue)
//! ```
//!
//! **Window:** `surface-base`, 1px `border-subtle`, `rounded`. **Top:** the
//! sheep mark and a horizontal Step indicator (`space-md` × `space-lg`
//! padding, a rule under it). **Body:** a 28px 600 title, a 15px
//! `text-secondary` description, then the step's choices and fields `space-md`
//! apart, with 48px side padding. **Footer:** on `surface-raised` under a
//! rule: "Step 3 of 5" on the left, then ghost Back and primary Continue as
//! xl buttons. Continue stays disabled until the step is complete
//! ([`InstallWizard::can_continue`]); Back keeps what was entered (the app
//! holds it) and is not shown on the first step.
//!
//! **Choices** ([`wizard_choice`]) are large selectable cards: a radio, a
//! 40px icon tile, a 15px title and a description. The picked card gets
//! `accent-subtle`, a 2px `accent-text` edge and an `accent` icon tile.

use iced::widget::{Column, button as iced_button, column, container, row, rule, space, text};
use iced::{Alignment, Length, Padding, Pixels};

use crate::focus::{Ring, focusable};
use crate::icon::icon;
use crate::theme::{self, Button as BtnClass, Container, Text as TextClass};
use crate::typography::{Type, styled};
use crate::widget::button::button;
use crate::widget::size::ControlSize;
use crate::widget::steps::{StepState, step, step_indicator};
use crate::{Element, font};

/// An install wizard. Build with [`install_wizard`].
pub struct InstallWizard<'a, Message> {
    steps: Vec<String>,
    current: usize,
    title: String,
    description: Option<String>,
    content: Vec<Element<'a, Message>>,
    can_continue: bool,
    continue_label: Option<String>,
    on_back: Option<Message>,
    on_continue: Option<Message>,
    on_select: Option<Box<dyn Fn(usize) -> Message + 'a>>,
    height: Length,
}

/// A wizard over `steps` (one- or two-word labels, seven at most), showing
/// step `current` (0-based).
pub fn install_wizard<'a, Message>(
    steps: impl IntoIterator<Item = impl Into<String>>,
    current: usize,
) -> InstallWizard<'a, Message> {
    InstallWizard {
        steps: steps.into_iter().map(Into::into).collect(),
        current,
        title: String::new(),
        description: None,
        content: Vec::new(),
        can_continue: false,
        continue_label: None,
        on_back: None,
        on_continue: None,
        on_select: None,
        height: Length::Fill,
    }
}

impl<'a, Message: Clone + 'a> InstallWizard<'a, Message> {
    /// The step's title: the decision, as a question or a plain statement.
    pub fn title(mut self, t: impl Into<String>) -> Self {
        self.title = t.into();
        self
    }
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    /// The step's choices and fields, 16px apart (a danger Inline alert for
    /// a destructive choice, here and again on the summary).
    pub fn push(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.content.push(e.into());
        self
    }
    /// Whether the step is complete; Continue is disabled until it is.
    pub fn can_continue(mut self, can: bool) -> Self {
        self.can_continue = can;
        self
    }
    /// Continue's label on this step ("Install" on the last one).
    pub fn continue_label(mut self, label: impl Into<String>) -> Self {
        self.continue_label = Some(label.into());
        self
    }
    /// Back to the previous step.
    pub fn on_back(mut self, m: Message) -> Self {
        self.on_back = Some(m);
        self
    }
    /// On to the next step (only sent while the step is complete).
    pub fn on_continue(mut self, m: Message) -> Self {
        self.on_continue = Some(m);
        self
    }
    /// Let people go back to a done step by clicking it in the indicator.
    pub fn on_select(mut self, f: impl Fn(usize) -> Message + 'a) -> Self {
        self.on_select = Some(Box::new(f));
        self
    }
    /// The window fills its parent; a fixed height for a preview.
    pub fn height(mut self, h: impl Into<Length>) -> Self {
        self.height = h.into();
        self
    }
}

impl<'a, Message: Clone + 'a> From<InstallWizard<'a, Message>> for Element<'a, Message> {
    fn from(w: InstallWizard<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let n = w.steps.len();
        let current = w.current.min(n.saturating_sub(1));
        let steps = w.steps.iter().enumerate().map(|(i, label)| {
            let state = match i.cmp(&current) {
                std::cmp::Ordering::Less => StepState::Done,
                std::cmp::Ordering::Equal => StepState::Current,
                std::cmp::Ordering::Greater => StepState::Upcoming,
            };
            step(label.clone(), state)
        });
        let mut indicator = step_indicator(steps);
        if let Some(f) = w.on_select {
            indicator = indicator.on_select(f);
        }
        let top = container(
            row![crate::widget::shell::mark(s.icon_xl, true, TextClass::Primary), indicator]
                .spacing(s.space_md)
                .align_y(Alignment::Center),
        )
        .padding(Padding::from([s.space_md, s.space_lg]))
        .width(Length::Fill);

        let mut head = column![styled(Type::H1, w.title).class(TextClass::Primary)].width(Length::Fill);
        if let Some(d) = w.description {
            // `max-width: 60ch`: sixty digit widths (0.6 em in Geist) at 15px
            head =
                head.push(container(styled(Type::BodyLg, d).class(TextClass::Secondary)).max_width(36.0 * s.font_lg));
        }
        let mut body = Column::new().spacing(s.space_md).width(Length::Fill).push(head);
        for e in w.content {
            body = body.push(e);
        }
        let body = container(body)
            .padding(Padding::from([s.space_lg, s.space_lg + s.space_md]))
            .width(Length::Fill)
            .height(Length::Fill);

        let meta = text(crate::tr!("libewe-wizard-step", current = (current + 1) as i64, total = n as i64))
            .size(s.font_s)
            .line_height(Pixels(s.line_s))
            .font(font::SANS)
            .class(TextClass::Muted);
        let mut foot = row![meta, space().width(Length::Fill)].spacing(s.space_s).align_y(Alignment::Center);
        if current > 0 {
            foot = foot.push(button(crate::tr!("libewe-back")).ghost().size(ControlSize::Xl).on_press_maybe(w.on_back));
        }
        let go = w.on_continue.filter(|_| w.can_continue);
        foot = foot.push(
            button(w.continue_label.unwrap_or_else(|| crate::tr!("libewe-continue")))
                .primary()
                .size(ControlSize::Xl)
                .trailing_icon("arrow-right")
                .on_press_maybe(go),
        );
        let bw = t.shape.border_1;
        let inner = t.shape.rounded - bw;
        let foot = container(foot).padding(Padding::from([s.space_md, s.space_lg])).width(Length::Fill).class(
            Container::fill_rounded(
                t.color.surface_raised,
                iced::border::Radius { top_left: 0.0, top_right: 0.0, bottom_right: inner, bottom_left: inner },
            ),
        );

        container(column![top, rule::horizontal(bw), body, rule::horizontal(bw), foot])
            .padding(bw)
            .width(Length::Fill)
            .height(w.height)
            .class(Container::Wizard)
            .into()
    }
}

/// A large selectable card for a wizard step. Build with [`wizard_choice`].
pub struct WizardChoice<'a, Message> {
    title: String,
    description: Option<String>,
    icon: Option<&'a str>,
    selected: bool,
    on_press: Option<Message>,
}

/// A choice titled `title`, picked when `selected`.
pub fn wizard_choice<'a, Message>(title: impl Into<String>, selected: bool) -> WizardChoice<'a, Message> {
    WizardChoice { title: title.into(), description: None, icon: None, selected, on_press: None }
}

impl<'a, Message: Clone + 'a> WizardChoice<'a, Message> {
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    /// The 40px icon tile's icon.
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    /// Pick it. Without it the card is disabled.
    pub fn on_press(mut self, m: Message) -> Self {
        self.on_press = Some(m);
        self
    }
    pub fn on_press_maybe(mut self, m: Option<Message>) -> Self {
        self.on_press = m;
        self
    }
}

impl<'a, Message: Clone + 'a> From<WizardChoice<'a, Message>> for Element<'a, Message> {
    fn from(c: WizardChoice<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        // the radio is a picture: the card is the control
        let dot = container(if c.selected {
            Element::from(
                container(space())
                    .width(s.space_xs + s.space_xxs)
                    .height(s.space_xs + s.space_xxs)
                    .class(Container::fill_rounded(t.color.on_accent, t.shape.full)),
            )
        } else {
            space().into()
        })
        .center(s.icon_md)
        .class(Container::RadioMark { on: c.selected });
        let mut line = row![dot].spacing(s.space_s + s.space_xs).align_y(Alignment::Center);
        if let Some(name) = c.icon {
            let tile = container(icon(name).px(s.icon_lg).class(if c.selected {
                TextClass::OnAccent
            } else {
                TextClass::Primary
            }))
            .center(s.control_xl)
            .class(if c.selected { Container::TileSolid } else { Container::Tile { accent: false } });
            line = line.push(tile);
        }
        let mut words = column![
            text(c.title)
                .size(s.font_lg)
                .line_height(Pixels(s.line_lg))
                .font(font::sans(iced::font::Weight::Medium))
                .class(TextClass::Primary)
        ]
        .spacing(s.space_xxs)
        .width(Length::Fill);
        if let Some(d) = c.description {
            words = words.push(styled(Type::Body, d).class(TextClass::Secondary));
        }
        line = line.push(words);
        let on_press = c.on_press;
        let b = iced_button(line)
            .padding(Padding::from([s.space_s + s.space_xs, s.space_md]))
            .width(Length::Fill)
            .on_press_maybe(on_press.clone())
            .class(BtnClass::Choice { selected: c.selected });
        focusable(b).on_activate_maybe(on_press).ring(Ring::Outside).radius(t.shape.rounded).into()
    }
}

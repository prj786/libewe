//! The workspace chip at the start of the bar (`Workspace indicator` card).
//!
//! A `control-lg` chip (`control-xl` in the large bar), `space-s` side
//! padding, `primary` radius: the focused workspace's number in 13px weight
//! 600 `text-primary` with tabular numbers, and a 16 × 2px `accent`
//! underline `space-xs` above the chip's bottom edge — always there, it marks
//! the chip as "where you are". Hovered `surface-hover`, `surface-pressed`
//! while the Overview is open, the focus ring on its edge. A click opens or
//! closes the Overview (`on_press`). Its accessible name is "Workspace 1,
//! open overview".

use iced::widget::{button as iced_button, column, container, text};
use iced::{Alignment, Length};

use crate::focus::{Ring, focusable};
use crate::theme::{self, Button as BtnClass, Container, Text as TextClass};
use crate::widget::bar::BarSize;
use crate::widget::tooltip::tooltip;
use crate::{Element, font, tr};

/// The chip. Build with [`workspace_chip`].
pub struct WorkspaceChip<Message> {
    number: u32,
    overview_open: bool,
    size: BarSize,
    on_press: Option<Message>,
}

/// The chip for workspace `number` (the number people see: 1, 2, 3 … on
/// every display, never a raw Hyprland id).
pub fn workspace_chip<Message>(number: u32) -> WorkspaceChip<Message> {
    WorkspaceChip { number, overview_open: false, size: BarSize::Normal, on_press: None }
}

impl<Message> WorkspaceChip<Message> {
    /// The Overview is open (`surface-pressed`).
    pub fn overview_open(mut self, open: bool) -> Self {
        self.overview_open = open;
        self
    }

    /// The bar's size (the large bar's chip is 40px, its number 15px).
    pub fn size(mut self, size: impl Into<BarSize>) -> Self {
        self.size = size.into();
        self
    }

    /// What a click sends (toggle the Overview).
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }
}

impl<'a, Message: Clone + 'a> From<WorkspaceChip<Message>> for Element<'a, Message> {
    fn from(w: WorkspaceChip<Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let h = w.size.module();
        let (font_size, line) = if w.size == BarSize::Large { (s.font_lg, s.line_lg) } else { (s.font_md, s.line_md) };
        let number = text(w.number.to_string())
            .size(font_size)
            .line_height(iced::widget::text::LineHeight::Absolute(line.into()))
            .font(font::sans(font::weight(600)))
            .class(TextClass::Primary);
        let underline = container(crate::widget::space().width(s.space_md).height(t.shape.border_2))
            .class(Container::fill_rounded(t.color.accent, t.shape.border_2));
        // the number centred in the chip, the underline `space-xs` above its
        // bottom edge
        let body = column![
            container(number).center_y(Length::Fill),
            container(underline).padding(iced::Padding { bottom: s.space_xs, ..iced::Padding::ZERO }),
        ]
        .align_x(Alignment::Center)
        .height(h);
        let btn = iced_button(container(body).center_x(Length::Shrink))
            .padding([0.0, s.space_s])
            .height(h)
            .width(Length::Shrink)
            .on_press_maybe(w.on_press.clone())
            .class(BtnClass::BarModule { open: w.overview_open });
        let chip = crate::widget::bounded(btn).min_width(h);
        let chip = focusable(chip).on_activate_maybe(w.on_press).ring(Ring::Inside).radius(t.shape.primary);
        tooltip(chip, tr!("libewe-workspace-chip", number = w.number)).into()
    }
}

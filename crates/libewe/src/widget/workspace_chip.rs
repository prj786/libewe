//! The workspace chip at the start of the bar (`Workspace indicator` card).
//!
//! A `control-lg` chip (`control-xl` in the large bar), `space-s` side
//! padding (`space-s` + `space-xs` in the large bar), `primary` radius: the
//! focused workspace's number in 13px (15px) weight 600 `text-primary` with
//! tabular numbers, centred in the chip, and a 16 × 2px `accent`
//! underline `space-xs` above the chip's bottom edge — always there, it marks
//! the chip as "where you are". Hovered `surface-hover`, `surface-pressed`
//! while the Overview is open, the focus ring on its edge. A click opens or
//! closes the Overview (`on_press`). Its accessible name is "Workspace 1,
//! open overview".

use iced::Size;
use iced::widget::button as iced_button;

use crate::focus::{Ring, focusable};
use crate::theme::{self, Button as BtnClass, Text as TextClass};
use crate::widget::bar::{BarSize, Cell, Mark};
use crate::widget::tooltip::tooltip;
use crate::widget::typeset::typeset;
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
        let number = typeset(w.number.to_string())
            .size(w.size.text())
            .font(font::sans(font::weight(600)))
            .tabular()
            .class(TextClass::Primary);
        // a bar module: the number centred in the whole chip, the underline
        // `space-xs` above its bottom edge, centred under it
        let cell = Cell {
            content: number.into(),
            min: Size::new(h, h),
            pad: Size::new(w.size.padding(), s.space_xxs),
            mark: Some(Mark {
                size: Size::new(s.space_md, t.shape.border_2),
                bottom: s.space_xs,
                radius: t.shape.border_2,
                color: t.color.accent,
            }),
            row: false,
        };
        let chip = iced_button(Element::from(cell))
            .padding(0)
            .on_press_maybe(w.on_press.clone())
            .class(BtnClass::BarModule { open: w.overview_open });
        let chip = focusable(chip).on_activate_maybe(w.on_press).ring(Ring::Inside).radius(t.shape.primary);
        tooltip(chip, tr!("libewe-workspace-chip", number = w.number)).into()
    }
}

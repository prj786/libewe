//! The design system's components, as iced widgets drawn with the ewe theme.
//!
//! Each module follows one card in `design/system/components/<Name>/README.md`
//! (anatomy, sizes, states) and its `ewe-*` rules in `bundle.css`. Layout values
//! come from [`crate::theme::tokens`], paint from the theme classes — no
//! component carries a raw colour, size or duration.
//!
//! The iced building blocks (`column`, `row`, `container`, `scrollable`, …) are
//! re-exported here so an app needs one import.

pub mod anchor;
pub mod button;
pub mod calendar;
pub mod datetime;
pub mod dialog;
pub mod drop_zone;
pub mod ellipsis;
mod fit;
mod keys;
pub mod list;
pub mod menu;
pub mod popover;
pub mod shell;
pub mod toast;
pub mod toggle;

pub use button::{ButtonMetrics, ControlSize, Variant, button, icon_button, with_tooltip};
pub use ellipsis::ellipsis;
pub use list::{list, list_row, section_header};
pub use shell::{
    NavGroup, NavItem, app_shell, header_bar, mark, nav_order, nav_shortcut, nav_shortcuts, page, side_nav, window,
};
pub use toggle::{check, radio_button, switch};

pub use anchor::{Placement, Trigger};
pub use calendar::{Calendar, Date, DateText, Time, Weekday, calendar};
pub use drop_zone::{
    DropState, FileDrop, FileDropEvent, FileDropZone, FileRow, file_drop_events, file_drop_zone, file_row,
};
pub use datetime::{DatePicker, HourCycle, TimeSegment, TimeField, date_picker, time_field};
pub use dialog::{Dialog, DialogSize, Sheet, SheetSide, alert_dialog, dialog, modal, sheet, with_sheet};
pub use menu::{ContextMenu, Menu, MenuButton, MenuItem, context_menu, menu, menu_button, menu_item};
pub use toast::{Toast, ToastEvent, ToastId, Toasts, toast, toaster};
pub use popover::{Popover, Tip, Tooltip, TooltipPosition, popover, popover_button, tip, tooltip, with_popover};

pub use iced::widget::{
    Column, Row, Space, Stack, checkbox, column, combo_box, container, keyed_column, lazy,
    mouse_area, opaque, pick_list, progress_bar, radio, responsive, row, rule, scrollable, slider,
    space, stack, text, text_editor, text_input, toggler,
};

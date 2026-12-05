//! The design system's components, as iced widgets drawn with the ewe theme.
//!
//! Each module follows one card in `design/system/components/<Name>/README.md`
//! (anatomy, sizes, states) and its `ewe-*` rules in `bundle.css`. Layout values
//! come from [`crate::theme::tokens`], paint from the theme classes — no
//! component carries a raw colour, size or duration.
//!
//! The iced building blocks (`column`, `row`, `container`, `scrollable`, …) are
//! re-exported here so an app needs one import.

pub mod accordion;
pub mod alert;
pub mod avatar;
pub mod badge;
pub mod breadcrumb;
pub mod button;
pub mod card;
pub mod divider;
pub mod ellipsis;
pub mod empty_state;
pub mod kbd;
pub mod key_value;
pub mod link;
pub mod list;
pub mod meter;
pub mod paint;
pub mod progress;
pub mod progress_ring;
pub mod shell;
pub mod skeleton;
pub mod spinner;
pub mod steps;
pub mod table;
pub mod tabs;
pub mod tag;
pub mod toggle;

pub use accordion::{Accordion, AccordionItem, accordion, accordion_item};
pub use alert::{InlineAlert, inline_alert};
pub use avatar::{Avatar, AvatarSize, Presence, avatar, avatar_stack, initials};
pub use badge::{Badge, badge, badge_count, badge_dot, format_count, with_badge};
pub use breadcrumb::{Breadcrumb, breadcrumb};
pub use card::{Card, card};
pub use divider::{Divider, divider, vertical_divider};
pub use empty_state::{EmptyState, empty_state};
pub use kbd::{Kbd, KbdSize, kbd};
pub use key_value::{KeyValueItem, key_value, kv, shorten_middle};
pub use link::{Link, link, link_span, quiet_link_span};
pub use button::{ButtonMetrics, ControlSize, Variant, button, icon_button, with_tooltip};
pub use ellipsis::ellipsis;
pub use list::{list, list_row, section_header};
pub use meter::{Level, Meter, Thresholds, meter};
pub use progress::{ProgressBar, ProgressTone, indeterminate, progress};
pub use progress_ring::{ProgressRing, RingSize, progress_ring};
pub use skeleton::{Skeleton, SkeletonShape, skeleton, skeleton_lines};
pub use spinner::{Spinner, SpinnerSize, SpinnerTone, spinner};
pub use steps::{Step, StepIndicator, StepState, step, step_indicator};
pub use table::{Cell, Sort, Table, TableColumn, TableRow, cell, table, table_column, table_row};
pub use tabs::{Tab, Tabs, TabsSize, tab, tabs};
pub use tag::{Tag, TagSize, tag};
pub use shell::{
    NavGroup, NavItem, app_shell, header_bar, mark, nav_order, nav_shortcut, nav_shortcuts, page, side_nav, window,
};
pub use toggle::{check, radio_button, switch};

pub use iced::widget::{
    Column, Row, Space, Stack, checkbox, column, combo_box, container, keyed_column, lazy,
    mouse_area, opaque, pick_list, progress_bar, radio, responsive, row, rule, scrollable, slider,
    rich_text, space, span, stack, text, text_editor, text_input, toggler,
};

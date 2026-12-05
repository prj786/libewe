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
pub mod anchor;
pub mod avatar;
pub mod badge;
pub mod breadcrumb;
pub mod button;
pub mod button_group;
pub mod calendar;
pub mod card;
pub mod datetime;
pub mod dialog;
pub mod divider;
pub mod drop_zone;
pub mod ellipsis;
pub mod empty_state;
mod fit;
pub mod kbd;
pub mod key_value;
pub mod link;
pub mod list;
pub mod menu;
pub mod meter;
pub mod paint;
pub mod popover;
pub mod progress;
pub mod progress_ring;
pub mod shell;
pub mod skeleton;
pub mod spinner;
pub mod steps;
pub mod table;
pub mod tabs;
pub mod tag;
pub mod toast;

// Form controls (feat/controls)
mod input;
pub mod accent_picker;
mod marks;
pub mod choice;
pub mod field;
pub mod segmented;
pub mod select;
pub mod shortcut;
pub mod slider;
pub mod stepper;
pub mod switch;
pub mod text_field;
pub mod textarea;

pub use accordion::{Accordion, AccordionItem, accordion, accordion_item};
pub use alert::{InlineAlert, inline_alert};
pub use avatar::{Avatar, AvatarSize, Presence, avatar, avatar_stack, initials};
pub use badge::{Badge, badge, badge_count, badge_dot, format_count, with_badge};
pub use breadcrumb::{Breadcrumb, breadcrumb};
pub use card::{Card, card};
pub use divider::{Divider, LabelAlign, divider, vertical_divider};
pub use empty_state::{EmptyState, empty_state};
pub use kbd::{Kbd, KbdSize, kbd};
pub use key_value::{KeyValueItem, key_value, kv, shorten_middle};
pub use link::{Link, link, link_span, quiet_link_span};
pub use button::{ButtonMetrics, ControlSize, Variant, button, icon_button, with_tooltip};
pub use ellipsis::{Ellipsis, ellipsis};
pub use list::{Density, Lead, ListRow, SectionHeader, Well, list, list_in, list_row, section_header};
pub use meter::{Level, Meter, Thresholds, meter};
pub use progress::{ProgressBar, ProgressTone, indeterminate, progress};
pub use progress_ring::{ProgressRing, RingSize, progress_ring};
pub use skeleton::{Skeleton, SkeletonShape, skeleton, skeleton_lines};
pub use spinner::{Spinner, SpinnerSize, SpinnerTone, spinner};
pub use steps::{Step, StepIndicator, StepState, step, step_indicator};
pub use table::{Cell, Mixed, Sort, Table, TableColumn, TableRow, cell, mixed, table, table_column, table_row};
pub use tabs::{Tab, Tabs, TabsSize, tab, tabs};
pub use tag::{Tag, TagSize, tag};
pub use shell::{
    HeaderBar, HeaderVariant, NavGroup, NavItem, Page, RAIL_COMPACT_BELOW, SideNav, app_shell, header_bar, mark,
    nav_order, nav_shortcut, nav_shortcuts, page, side_nav, window,
};

pub use accent_picker::{AccentPicker, accent_picker};
pub use button_group::{ButtonGroup, GroupItem, SplitButton, button_group, split_button};
pub use choice::{Checkbox, Radio, RadioGroup, RadioOption, check, checkbox, radio, radio_button, radio_group};
pub use field::{Field, field, helper_line};
pub use input::FieldMetrics;
pub use segmented::{Segment, SegmentedControl, segmented};
pub use select::{Combobox, Select, combobox, select};
pub use shortcut::{Shortcut, ShortcutRecorder, shortcut_recorder};
pub use slider::{Slider, SliderSize, slider};
pub use stepper::{NumberStepper, number_stepper};
pub use switch::{Switch, SwitchRow, SwitchSize, switch, switch_row};
pub use text_field::{SearchField, TextField, search_field, text_field};
pub use textarea::{Textarea, textarea};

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
    Column, Row, Space, Stack, column, combo_box, container, keyed_column, lazy, mouse_area, opaque,
    pick_list, progress_bar, responsive, rich_text, row, rule, scrollable, space, span, stack, text,
    text_editor, text_input, toggler,
};

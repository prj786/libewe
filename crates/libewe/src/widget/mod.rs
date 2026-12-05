//! The design system's components, as iced widgets drawn with the ewe theme.
//!
//! Each module follows one card in `design/system/components/<Name>/README.md`
//! (anatomy, sizes, states) and its `ewe-*` rules in `bundle.css`. Layout values
//! come from [`crate::theme::tokens`], paint from the theme classes — no
//! component carries a raw colour, size or duration.
//!
//! The iced building blocks (`column`, `row`, `container`, `scrollable`, …) are
//! re-exported here so an app needs one import.

pub mod button;
pub mod button_group;
pub mod ellipsis;
pub mod list;
pub mod shell;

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

pub use button::{ButtonMetrics, ControlSize, Variant, button, icon_button, with_tooltip};
pub use ellipsis::ellipsis;
pub use list::{list, list_row, section_header};
pub use shell::{
    NavGroup, NavItem, app_shell, header_bar, mark, nav_order, nav_shortcut, nav_shortcuts, page, side_nav, window,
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

pub use iced::widget::{
    Column, Row, Space, Stack, column, combo_box, container, keyed_column, lazy, mouse_area, opaque,
    pick_list, progress_bar, responsive, row, rule, scrollable, space, stack, text,
    text_editor, text_input, toggler,
};

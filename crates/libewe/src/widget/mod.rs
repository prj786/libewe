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
pub mod bounded;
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
pub mod launcher;
pub mod link;
pub mod list;
pub mod menu;
pub mod meter;
pub mod paint;
pub mod popover;
pub mod progress;
pub mod progress_ring;
pub mod rich;
pub mod shell;
pub mod size;
pub mod skeleton;
pub mod spinner;
pub mod steps;
pub mod table;
pub mod tabs;
pub mod tag;
pub mod toast;
pub mod tooltip;
pub mod tracked;
pub mod typeset;
pub mod virtual_list;

// App-side cards (feat/cards)
pub mod accessibility_modes;
pub mod app_card;
pub mod auth_prompt;
pub mod bluetooth_pairing;
pub mod date_time_picker;
pub mod look_presets;
pub mod media;
pub mod scheme_card;
pub mod settings;
pub mod wallpaper_picker;
pub mod wifi_picker;
pub mod wizard;

// Shell parts (RFC-016 §4.3): what the shell and its plugins draw on the
// bar, the dock, Quick settings, notifications, the OSD, the desktop
pub mod bar;
pub mod desktop_widget;
pub mod dock;
pub mod notification;
pub mod osd;
pub mod quick_tile;
pub mod status_glyph;
pub mod workspace_chip;

// Form controls (feat/controls)
pub mod accent_picker;
pub mod choice;
pub mod field;
mod input;
mod marks;
pub mod segmented;
pub mod select;
pub mod shortcut;
pub mod slider;
pub mod stepper;
pub mod switch;
pub mod text_field;
pub mod textarea;

// Content and layout (feat/content)
pub mod about;
pub mod app_icon;
pub mod drag;
pub mod icon_grid;
pub mod image;
pub mod markdown;
mod roving;
pub mod split;
pub mod status;
pub mod toolbar;
pub mod tree;

pub use accordion::{Accordion, AccordionItem, accordion, accordion_item};
pub use alert::{InlineAlert, inline_alert};
pub use avatar::{Avatar, AvatarSize, Presence, avatar, avatar_stack, initials};
pub use badge::{Badge, badge, badge_count, badge_dot, format_count, with_badge};
pub use bounded::{Bounded, bounded};
pub use breadcrumb::{Breadcrumb, breadcrumb};
pub use button::{ButtonMetrics, Variant, button, icon_button};
pub use card::{Card, card};
pub use divider::{Divider, LabelAlign, divider, vertical_divider};
pub use ellipsis::{Ellipsis, ellipsis};
pub use empty_state::{EmptyState, empty_state};
pub use kbd::{Kbd, kbd, keycap_label};
pub use key_value::{KeyValueItem, key_value, kv, shorten_middle};
pub use launcher::{LauncherResult, hidden, launcher, launcher_footer, launcher_result, launcher_search};
pub use link::{Link, link, link_span, quiet_link_span};
pub use list::{Density, Lead, ListRow, SectionHeader, Well, list, list_in, list_row, section_header};
pub use meter::{Level, Meter, Thresholds, meter};
pub use progress::{ProgressBar, ProgressTone, indeterminate, progress};
pub use progress_ring::{ProgressRing, progress_ring};
pub use shell::{
    HeaderBar, HeaderVariant, NARROW_BELOW, NavGroup, NavItem, Page, RAIL_COMPACT_BELOW, SideNav, app_shell,
    faded_mark, header_bar, mark, nav_order, nav_shortcut, nav_shortcuts, page, side_nav, window,
};
pub use size::{ControlSize, IconSize};
pub use skeleton::{Skeleton, SkeletonShape, skeleton, skeleton_lines};
pub use spinner::{Spinner, SpinnerTone, spinner};
pub use steps::{Step, StepIndicator, StepState, step, step_indicator};
pub use table::{Cell, Mixed, Sort, Table, TableColumn, TableRow, cell, mixed, table, table_column, table_row};
pub use tabs::{Tab, Tabs, tab, tabs};
pub use tag::{Tag, tag};
pub use tracked::{Tracked, tracked};

pub use accent_picker::{AccentPicker, accent_picker};
pub use button_group::{ButtonGroup, GroupItem, SplitButton, button_group, split_button};
pub use choice::{Checkbox, Radio, RadioGroup, RadioOption, check, checkbox, radio, radio_group};
pub use field::{Field, FieldProps, field, helper_line};
pub use input::FieldMetrics;
pub use segmented::{Segment, SegmentedControl, segmented};
pub use select::{Combobox, Select, combobox, select};
pub use shortcut::{Shortcut, ShortcutRecorder, shortcut_recorder};
pub use slider::{Slider, slider};
pub use stepper::{NumberStepper, number_stepper};
pub use switch::{Switch, SwitchRow, switch, switch_row};
pub use text_field::{SearchField, TextField, search_field, text_field};
pub use textarea::{Textarea, textarea};

pub use about::{About, about, debug_info};
pub use app_icon::{AppIcon, app_icon};
pub use drag::{
    DragArea, DragKey, DragSource, DropTarget, Dropped, FilesDropped, Reorderable, drag_area, drag_source, drop_target,
    move_item, reorderable,
};
pub use icon_grid::{GridTile, IconGrid, grid_tile, icon_grid};
pub use image::{
    Corner, Decoded, Fit, Handle, Image, ImageError, ImageLoaded, ImageSource, ImageState, Images, ThumbSize, image,
};
pub use markdown::{Markdown, markdown};
pub use split::{PaneSide, Split, split};
pub use status::{StatusKind, StatusPage, status_empty, status_error, status_loading, status_offline};
pub use toolbar::{Tool, ToolChoice, ToolElement, ToolItem, Toolbar, tool, tool_choice, tool_element, toolbar};
pub use tree::{TreeNode, TreeView, tree, tree_node};

pub use anchor::{MenuAt, Placement, Trigger};
pub use bar::{
    BarModule, BarSize, BarStrip, QuickSettingsButton, TrayItem, bar_icon_module, bar_module, bar_separator, bar_strip,
    quick_settings_button, tray, tray_item, tray_item_with,
};
pub use bar::{BarSeparator, bar_badge, bar_ground, center_offset, center_row, glyph_advance};
pub use calendar::{Calendar, Date, DateText, Time, Weekday, calendar};
pub use datetime::{DatePicker, HourCycle, TimeField, TimeSegment, date_picker, time_field};
pub use desktop_widget::{DesktopWidget, desktop_widget};
pub use dialog::{Dialog, DialogSize, Sheet, SheetSide, alert_dialog, dialog, modal, sheet, with_sheet};
pub use dock::{
    DockAppTile, DockBox, DockIcon, DockItem, DockSize, DockWindow, dock, dock_app, dock_app_tile,
    dock_app_tile_height, dock_box, dock_item, dock_separator, dock_window,
};
pub use drop_zone::{
    DropState, FileDrop, FileDropEvent, FileDropZone, FileRow, file_drop_events, file_drop_zone, file_row,
};
pub use menu::{
    ContextMenu, Menu, MenuButton, MenuItem, MenuLayer, context_menu, menu, menu_at, menu_button, menu_item,
};
pub use notification::{Notification, Urgency, notification};
pub use osd::{Osd, OsdKind, osd};
pub use popover::{Popover, popover, popover_button, with_popover};
pub use quick_tile::{
    QuickPageHead, QuickTile, QuickTileSmall, quick_page_head, quick_tile, quick_tile_small, quick_tiles,
};
pub use status_glyph::{Indicator, PowerProfile, SoundOutput, StatusGlyph, SyncState, status_glyph};
pub use toast::{Toast, ToastEvent, ToastId, Toasts, toast, toaster};
pub use tooltip::{Tip, Tooltip, TooltipPosition, tip, tooltip};
pub use typeset::{Typeset, typeset};
pub use workspace_chip::{WorkspaceChip, workspace_chip};
// `rich_text` (the function and the `rich_text!` macro) is libewe's: iced's
// `Rich` that reports its words to operations (`ewe::test::Ui::has_text`)
pub use crate::rich_text;
pub use rich::{Rich, rich_text};
pub use virtual_list::{VirtualList, virtual_grid, virtual_list};

pub use accessibility_modes::{AccessibilityModes, AccessibilitySettings, accessibility_modes};
pub use app_card::{AppAction, AppCard, AppCardVariant, AppInfo, AppSource, AppState, app_card};
pub use auth_prompt::{AuthPrompt, Requester, auth_prompt};
pub use bluetooth_pairing::{BluetoothDevice, BluetoothPairing, PairingRequest, bluetooth_pairing, passkey_ok};
pub use date_time_picker::{DateTime, DateTimePicker, Granularity, date_time_picker};
pub use look_presets::{CornerPreset, DensityPreset, Look, LookPresets, StrokePreset, look_presets, look_preview};
pub use media::{Artwork, Cover, MediaPlayer, Player, PlayerCommand, Repeat, cover, format_time, media_player};
pub use scheme_card::{ColorScheme, SchemeCard, SchemePalette, new_scheme_card, scheme_card};
pub use settings::{
    RevertCountdown, SettingsGroup, SettingsPage, ValueMenu, settings_group, settings_page, value_menu,
};
pub use wallpaper_picker::{
    ChangeInterval, Wallpaper, WallpaperFit, WallpaperPicker, WallpaperSettings, interval_label, wallpaper_picker,
};
pub use wifi_picker::{Network, WifiPicker, WifiState, wifi_password_id, wifi_picker};
pub use wizard::{InstallWizard, WizardChoice, install_wizard, wizard_choice};

pub use iced::widget::{
    Column, Row, Space, Stack, column, combo_box, container, keyed_column, lazy, mouse_area, opaque, pick_list,
    progress_bar, responsive, row, rule, scrollable, space, span, stack, text, text_editor, text_input, toggler,
};

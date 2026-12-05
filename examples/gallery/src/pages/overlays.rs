//! Menus and overlays: Menu, Menu button, Context menu, Tooltip, Popover,
//! Dialog, Sheet and Toast.
//!
//! Overlays need a pointer, so each one is also drawn inline as a card (the
//! static screenshot shows those), next to the controls that open the real
//! thing. `ewe-shot --click Options overlays` shoots the page with the menu
//! open.

use ewe::app::Core;
use ewe::prelude::*;
use ewe::theme::{Container, Text as TextClass};
use ewe::widget::{
    Dialog, Menu, MenuAt, Sheet, alert_dialog, button, column, container, context_menu, dialog, icon_button, menu,
    menu_at, menu_button, menu_item, page, popover, popover_button, row, section_header, sheet, text, text_input, tip,
    toast, tooltip, with_popover,
};

use crate::{Gallery, Message};

fn card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    container(content).padding(t.size.space_md).width(Length::Fill).class(Container::Card).into()
}

/// A labelled preview: the thing, then a caption under it.
fn shown<'a>(e: impl Into<Element<'a, Message>>, caption_text: &'a str) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    column![e.into(), caption(caption_text).class(TextClass::Muted)].spacing(t.size.space_s).into()
}

/// The file actions of the Menu card's first example.
fn file_menu<'a>() -> Menu<'a, Message> {
    menu()
        .item(menu_item("Open").icon("folder-open").shortcut(["Enter"]).on_press(Message::Press("Open")))
        .item(
            menu_item("Open with").icon("app-window").submenu(
                menu()
                    .item(menu_item("Text editor").icon("file-text").on_press(Message::Press("Text editor")))
                    .item(menu_item("Image viewer").icon("image").on_press(Message::Press("Image viewer")))
                    .divider()
                    .item(menu_item("Other app…").on_press(Message::Press("Other app"))),
            ),
        )
        .item(menu_item("Copy path").icon("copy").shortcut(["Ctrl", "C"]).on_press(Message::Press("Copy path")))
        .item(menu_item("Rename").icon("pencil").shortcut(["F2"]).on_press(Message::Press("Rename")))
        .divider()
        .item(menu_item("Compress").icon("archive").disabled(true).on_press(Message::Press("Compress")))
        .divider()
        .item(
            menu_item("Move to trash")
                .icon("trash-2")
                .shortcut(["Del"])
                .danger()
                .on_press(Message::Press("Move to trash")),
        )
}

fn user_menu<'a>() -> Menu<'a, Message> {
    menu()
        .group("Nino")
        .item(menu_item("Settings").icon("settings").on_press(Message::Press("Settings")))
        .item(menu_item("Lock").icon("lock").shortcut(["Super", "L"]).on_press(Message::Press("Lock")))
        .divider()
        .item(menu_item("Log out").icon("log-out").on_press(Message::Press("Log out")))
        .item(menu_item("Restart").icon("rotate-cw").on_press(Message::Press("Restart")))
        .item(menu_item("Shut down").icon("power").danger().on_press(Message::Press("Shut down")))
}

fn sort_menu<'a>(g: &Gallery) -> Menu<'a, Message> {
    let by = g.pick("sort").map(String::as_str).unwrap_or("Name");
    let order = g.pick("order").map(String::as_str).unwrap_or("Ascending");
    let mut m = menu().group("Sort by");
    for k in ["Name", "Date modified", "Size"] {
        m = m.item(menu_item(k).checked(by == k).on_press(Message::Pick("sort", k.to_string())));
    }
    m = m.divider().group("Order");
    for k in ["Ascending", "Descending"] {
        m = m.item(menu_item(k).checked(order == k).on_press(Message::Pick("order", k.to_string())));
    }
    m
}

/// The dialog the gallery shows, if one is open (`modal` in `Gallery::view`).
pub fn dialog_for(g: &Gallery) -> Option<Dialog<'_, Message>> {
    if g.toggle("dialog") {
        Some(restart())
    } else if g.toggle("alert") {
        Some(delete_files())
    } else if g.toggle("form") {
        Some(connect(g))
    } else {
        None
    }
}

/// The sheet the gallery shows, if open (`with_sheet` in `Gallery::view`).
pub fn sheet_for(g: &Gallery) -> Option<Sheet<'_, Message>> {
    g.toggle("sheet").then(|| import_sheet(g))
}

fn restart<'a>() -> Dialog<'a, Message> {
    dialog("Restart to finish updating?")
        .description("12 packages were updated, including the kernel. Save your work before restarting.")
        .icon("rotate-cw")
        .on_close(Message::Toggle("dialog", false))
        .close_button(true)
        .secondary_action("Later", Message::Toggle("dialog", false))
        .primary_action("Restart now", Message::Toggle("dialog", false))
}

fn delete_files<'a>() -> Dialog<'a, Message> {
    alert_dialog("Delete 3 files?")
        .description("report-final.pdf and 2 more are deleted right away. You can't undo this.")
        .icon("trash-2")
        .secondary_action("Cancel", Message::Toggle("alert", false))
        .primary_action("Delete", Message::Toggle("alert", false))
}

fn connect(g: &Gallery) -> Dialog<'_, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let password = g.text("password");
    dialog("Connect to “Home 5G”")
        .description("This network is protected with WPA3.")
        .icon("wifi")
        .lg()
        .on_close(Message::Toggle("form", false))
        .close_button(true)
        .push(
            column![
                label("Password"),
                text_input("Password", password)
                    .secure(true)
                    .size(s.font_md)
                    .line_height(ewe::iced::Pixels(s.line_md))
                    .padding(Padding::from([(s.control_md - s.line_md) / 2.0 - t.shape.field_border_width, s.space_s]))
                    .on_input(|v| Message::Text("password", v)),
                caption("At least 8 characters.").class(TextClass::Muted),
            ]
            .spacing(s.space_xs),
        )
        .extra_action(button("Share network").ghost().icon("qr-code").on_press(Message::Press("share")))
        .secondary_action("Cancel", Message::Toggle("form", false))
        .primary_action_maybe("Connect", (password.len() >= 8).then_some(Message::Toggle("form", false)))
}

fn import_sheet(g: &Gallery) -> Sheet<'_, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    sheet("Import scheme")
        .on_close(Message::Toggle("sheet", false))
        .push(
            column![
                label("File or URL"),
                text_input("~/Downloads/kanagawa.yaml", g.text("scheme-file"))
                    .size(s.font_md)
                    .line_height(ewe::iced::Pixels(s.line_md))
                    .padding(Padding::from([(s.control_md - s.line_md) / 2.0 - t.shape.field_border_width, s.space_s]))
                    .on_input(|v| Message::Text("scheme-file", v)),
                caption("Base16 or Base24 YAML, Omarchy colors.toml, Catppuccin palette.json, Gogh YAML.")
                    .class(TextClass::Muted),
            ]
            .spacing(s.space_xs),
        )
        .push(
            body("Colors that fall below 4.5:1 are adjusted, and the scheme card says which.")
                .class(TextClass::Secondary),
        )
        .footer(button("Cancel").ghost().on_press(Message::Toggle("sheet", false)))
        .footer(button("Import").primary().on_press(Message::Toggle("sheet", false)))
}

/// What `PushToast` keys show.
pub fn push_toast(g: &mut Gallery, key: &str) {
    let t = match key {
        "trash" => {
            toast("Moved **report-final.pdf** to Trash").icon("trash-2").action("Undo", Message::PushToast("restored"))
        }
        "restored" => toast("Restored").icon("rotate-ccw"),
        "copy" => toast("Copied to clipboard").icon("clipboard-check"),
        "saved" => toast("Wallpaper saved to Pictures").success().action("Show", Message::Press("show")),
        "busy" => toast("Moving 3 files…").busy().action("Cancel", Message::Press("cancel move")),
        _ => toast(key.to_string()),
    };
    g.toasts.push(t);
}

pub fn view<'a>(g: &'a Gallery, _core: &'a Core) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;

    // Menus: the three cards of the Menu view, then the real thing
    let menus = row![
        shown(file_menu().width(240.0), "Context menu"),
        shown(user_menu().width(220.0), "User menu · groups"),
        shown(sort_menu(g).width(200.0).focused(4), "Options · checks · keyboard focus"),
    ]
    .spacing(s.space_lg)
    .align_y(Alignment::Start);
    let area = container(
        column![
            icon("mouse-pointer-click").class(TextClass::Muted),
            body("Right-click anywhere in here").class(TextClass::Secondary),
        ]
        .spacing(s.space_xs)
        .align_x(Alignment::Center),
    )
    .center_x(Length::Fill)
    .padding(s.space_md)
    .class(Container::Sunken);
    let last = caption(match g.last_press {
        Some(k) => format!("Last chosen: {k}"),
        None => "Choose something".to_string(),
    })
    .class(TextClass::Muted);
    // a menu the app opens: under the button that asked for it (`menu_at`)
    let at_id = ewe::iced::widget::Id::new("menu-at");
    let openers = column![
        row![
            menu_button(button("Options").trailing_icon("chevron-down"), file_menu()),
            menu_button(icon_button("ellipsis", "More"), user_menu()),
            menu_button(button("Sort").icon("arrow-up-down").ghost(), sort_menu(g)),
            container(button("Opened by the app").ghost().on_press(Message::Toggle("menu-at", true))).id(at_id.clone()),
        ]
        .spacing(s.space_s)
        .align_y(Alignment::Center),
        context_menu(area, file_menu()),
        last,
    ]
    .spacing(s.space_s);
    let openers = menu_at(openers, g.toggle("menu-at").then(|| (MenuAt::Widget(at_id), file_menu())))
        .on_close(Message::Toggle("menu-at", false));

    // Tooltips
    let tips = row![
        shown(tip("Settings"), "Label"),
        shown(tip("Open launcher").shortcut(["Super", "Space"]), "With shortcut"),
        shown(
            tip("Battery · 72%").description("About 3 h 40 min left. Power saver turns on at 20%."),
            "Title and description",
        ),
    ]
    .spacing(s.space_md)
    .align_y(Alignment::End);
    let tip_targets = row![
        tooltip(icon_button("wifi", "Wi-Fi").no_tooltip().on_press(Message::Press("wifi")), "Wi-Fi: home"),
        tooltip(icon_button("volume-2", "Volume").no_tooltip().on_press(Message::Press("volume")), "Volume 64%"),
        tooltip(
            icon_button("bell", "Notifications").no_tooltip().on_press(Message::Press("bell")),
            tip("Notifications").shortcut(["Super", "N"]),
        ),
        tooltip(
            icon_button("battery-full", "Battery").no_tooltip().on_press(Message::Press("battery")),
            tip("Battery · 72%").description("About 3 h 40 min left."),
        ),
        caption("Hover these").class(TextClass::Muted),
    ]
    .spacing(s.space_s)
    .align_y(Alignment::Center);

    // Popovers
    let kv = |k: &'a str, v: Element<'a, Message>| {
        row![body(k).class(TextClass::Muted).width(Length::Fixed(6.0 * s.control_sm)), v]
            .spacing(s.space_md)
            .align_y(Alignment::Center)
    };
    let details = || {
        popover()
            .title("home-5G")
            .width(300.0)
            .on_close(Message::Toggle("popover", false))
            .push(kv("IP address", mono("192.168.1.24").class(TextClass::Primary).into()))
            .push(kv("Signal", body("Excellent").class(TextClass::Primary).into()))
            .push(kv("Security", body("WPA3").class(TextClass::Primary).into()))
            .action(button("Forget").ghost().on_press(Message::Toggle("popover", false)))
            .action(button("Settings").on_press(Message::Toggle("popover", false)))
    };
    let rename = popover()
        .title("Rename machine")
        .width(260.0)
        .push(
            column![
                text_input("Name", g.text("name"))
                    .size(s.font_md)
                    .line_height(ewe::iced::Pixels(s.line_md))
                    .padding(Padding::from([(s.control_md - s.line_md) / 2.0 - t.shape.field_border_width, s.space_s]))
                    .on_input(|v| Message::Text("name", v)),
                caption("Shown to your other machines.").class(TextClass::Muted),
            ]
            .spacing(s.space_xs),
        )
        .action(button("Cancel").ghost().on_press(Message::Press("cancel rename")))
        .action(button("Rename").primary().on_press(Message::Press("rename")));
    let explain = || {
        popover().width(260.0).push(
            row![
                icon("info").class(TextClass::Accent),
                text("Semantic colors take success, warning and danger from the scheme’s palette instead of Ewe’s.")
                    .size(s.font_md)
                    .line_height(ewe::iced::Pixels(s.line_md))
                    .width(Length::Fill),
            ]
            .spacing(s.space_s),
        )
    };
    let popovers =
        row![shown(details(), "Details"), shown(rename, "With a small form"), shown(explain(), "Explanation"),]
            .spacing(s.space_md)
            .align_y(Alignment::Start);
    let open = g.toggle("popover");
    let popover_openers = row![
        with_popover(button("Network").icon("wifi").on_press(Message::Toggle("popover", !open)), open.then(details),),
        popover_button(icon_button("info", "About semantic colors"), explain()),
        caption("The app opens the first, the second opens itself").class(TextClass::Muted),
    ]
    .spacing(s.space_s)
    .align_y(Alignment::Center);

    // Dialogs
    let scrim = container(
        dialog("Log out?")
            .description("Open apps will be closed.")
            .secondary_action("Cancel", Message::Press("cancel"))
            .primary_action("Log out", Message::Press("log out")),
    )
    .padding(s.space_lg)
    .center_x(Length::Fill)
    .class(Container::custom(|theme: &ewe::Theme| {
        let tk = theme.tokens();
        ewe::iced::widget::container::Style {
            background: Some(ewe::theme::bg(tk.color.scrim)),
            border: ewe::theme::rounded(tk.shape.rounded),
            ..Default::default()
        }
    }));
    let dialogs = column![
        row![shown(restart(), "Confirm"), shown(delete_files(), "Destructive · alert dialog")]
            .spacing(s.space_md)
            .align_y(Alignment::Start),
        shown(connect(g), "With a form · large (560px)"),
        shown(scrim, "On the scrim"),
        row![
            button("Restart…").on_press(Message::Toggle("dialog", true)),
            button("Delete 3 files…").danger().on_press(Message::Toggle("alert", true)),
            button("Connect…").icon("wifi").on_press(Message::Toggle("form", true)),
            caption("Open a real modal: Esc closes, Tab stays inside").class(TextClass::Muted),
        ]
        .spacing(s.space_s)
        .align_y(Alignment::Center),
    ]
    .spacing(s.space_md);

    // Sheet
    let stage = container(Element::from(import_sheet(g)))
        .height(Length::Fixed(440.0))
        .width(Length::Fill)
        .align_right(Length::Fill)
        .padding(s.space_md)
        .class(Container::Sunken);
    let sheets = column![
        stage,
        row![
            button("Open the sheet").icon("panel-right").on_press(Message::Toggle("sheet", true)),
            caption("It slides in from the right and doesn't dim the window").class(TextClass::Muted),
        ]
        .spacing(s.space_s)
        .align_y(Alignment::Center),
    ]
    .spacing(s.space_md);

    // Toasts
    let close = || Message::Press("close");
    let variants = [
        toast("Moved **report-final.pdf** to Trash")
            .icon("trash-2")
            .action("Undo", Message::Press("undo"))
            .on_close(close())
            .progress(0.62),
        toast("Notification dismissed").action("Undo", Message::Press("undo")).on_close(close()).progress(0.3),
        toast("Copied to clipboard").icon("clipboard-check"),
        toast("Wallpaper saved to Pictures").success().action("Show", Message::Press("show")).on_close(close()),
        toast("Couldn't reach the update server").danger().action("Retry", Message::Press("retry")).on_close(close()),
        toast("Moving 3 files…").busy().action("Cancel", Message::Press("cancel move")),
    ];
    let toasts = column(variants.into_iter().map(Element::from))
        .push(
            row![
                button("Trash a file").icon("trash-2").on_press(Message::PushToast("trash")),
                button("Copy").icon("copy").on_press(Message::PushToast("copy")),
                button("Save wallpaper").on_press(Message::PushToast("saved")),
                button("Move files").on_press(Message::PushToast("busy")),
            ]
            .spacing(s.space_s),
        )
        .spacing(s.space_s + s.space_xs)
        .align_x(Alignment::Start);

    page()
        .title("Menus and overlays")
        .description("Menu, Tooltip, Popover, Dialog, Sheet and Toast")
        .push(section_header("Menus").overline())
        .push(card(menus))
        .push(card(openers))
        .push(section_header("Tooltips").overline())
        .push(card(column![tips, tip_targets].spacing(s.space_md)))
        .push(section_header("Popovers").overline())
        .push(card(column![popovers, popover_openers].spacing(s.space_md)))
        .push(section_header("Dialogs").overline())
        .push(card(dialogs))
        .push(section_header("Sheet").overline())
        .push(card(sheets))
        .push(section_header("Toasts").overline())
        .push(card(toasts))
        .max_width(1100.0)
        .into()
}

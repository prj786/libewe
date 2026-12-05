//! Form controls: every control of the forms group in every state and size —
//! Text field, Search field, Textarea, Select, Combobox, Number stepper,
//! Switch, Checkbox, Radio, Slider, Segmented control, Button group, Shortcut
//! recorder and Accent picker.

use ewe::app::Core;
use ewe::iced::widget::{combo_box, text_editor};
use ewe::prelude::*;
use ewe::theme::{Container, Text as TextClass};
use ewe::widget::{
    ControlSize, GroupItem, RadioOption, Segment, Shortcut, Variant, accent_picker, button_group, checkbox, column,
    combobox, container, field, list, list_row, number_stepper, page, radio, radio_group, row, search_field,
    section_header, segmented, select, shortcut_recorder, slider, split_button, switch, switch_row, text_field,
    textarea,
};

use crate::{Gallery, Message};

const LAYOUTS: [&str; 5] = ["English (US)", "Georgian", "Russian", "German", "Ukrainian"];
const RESOLUTIONS: [&str; 3] = ["1920 × 1080", "2560 × 1440", "3840 × 2160"];
const SIZES: [(ControlSize, &str); 5] = [
    (ControlSize::Sm, "sm · 24px"),
    (ControlSize::Md, "md · 28px"),
    (ControlSize::Lg, "lg · 32px"),
    (ControlSize::Xl, "xl · 40px"),
    (ControlSize::Xxl, "2xl · 48px"),
];

/// The demo state the screenshots show.
pub fn demo(g: &mut Gallery) {
    for (k, v) in [
        ("tf-filled", "Ewe desktop"),
        ("tf-error", "ewe desktop!"),
        ("tf-ro", "ewe-laptop"),
        ("device", "ewe-laptop"),
        ("username", "Nino"),
        ("password", "correct horse"),
        ("cache", "512"),
        ("url", "https://ewe.dev"),
        ("search-typing", "blue"),
        ("launcher", "fire"),
        ("sc-screenshot", "Super+Shift+S"),
        ("sc-conflict", "Super+L"),
        ("sc-launcher", "Super+Space"),
        ("held", "Super+Shift"),
    ] {
        g.texts.insert(k, v.to_string());
    }
    for (k, v) in [
        ("layout", "Georgian"),
        ("resolution", "1920 × 1080"),
        ("seg-mode", "Dark"),
        ("seg-period", "Week"),
        ("seg-net", "Wi-Fi"),
        ("seg-filter", "All"),
        ("seg-view", "Panel"),
        ("seg-src", "Files"),
        ("seg-size", "One"),
        ("seg-io", "Output"),
        ("tg-period", "Week"),
        ("tg-align", "left"),
        ("accent", "Ewellow"),
        ("lid", "Suspend"),
        ("zone", "Asia/Tbilisi"),
    ] {
        g.picks.insert(k, v.to_string());
    }
    for (k, v) in [
        ("brightness", 30.0),
        ("scale", 150.0),
        ("popup", 72.0),
        ("gaps", 8.0),
        ("workspaces", 6.0),
        ("screen-off", 5.0),
        ("stepper", 4.0),
        ("stepper-12", 12.0),
    ] {
        g.slides.insert(k, v);
    }
    for k in
        ["sw-on", "sw-lg-on", "night", "battery", "updates-linux", "updates-mesa", "check-checked", "rec-conflict-demo"]
    {
        g.toggles.insert(k, true);
    }
    g.editors.insert("report-empty", text_editor::Content::new());
    g.editors.insert(
        "report",
        text_editor::Content::with_text(
            "The bar disappears after waking from sleep on my second monitor. It comes back when I restart the shell.",
        ),
    );
    g.editors.insert("short", text_editor::Content::with_text("Too short"));
    g.editors.insert("report-ro", text_editor::Content::with_text("Installed from the ewe repository on 5 December."));
    g.editors.insert("notes", text_editor::Content::new());
    g.zones = combo_box::State::new(
        ["Asia/Tbilisi", "Europe/Tbilisi (legacy)", "Europe/Berlin", "Europe/Kyiv", "America/New_York", "Asia/Tokyo"]
            .map(String::from)
            .to_vec(),
    );
    g.apps =
        combo_box::State::new(["Firefox", "Firewall settings", "Files", "Komble", "Safe"].map(String::from).to_vec());
    g.texts.insert("pinned", "nemo,zed,kitty".into());
}

/// After a text message: a recorded shortcut ends the recording; the parent
/// checkbox sets its children; a picked app joins the pinned tags.
pub fn after_text(g: &mut Gallery, key: &'static str) {
    match key {
        "sc-launcher" => {
            g.toggles.insert("rec-launcher", false);
            g.texts.remove("held");
        }
        "updates-all" => {
            let on = g.text("updates-all") == "on";
            for k in ["updates-linux", "updates-mesa", "updates-firefox"] {
                g.toggles.insert(k, on);
            }
        }
        "pinned-add" => {
            let add = g.text("pinned-add").to_lowercase();
            let mut pinned: Vec<String> =
                g.text("pinned").split(',').filter(|s| !s.is_empty()).map(String::from).collect();
            if !pinned.contains(&add) {
                pinned.push(add);
            }
            g.texts.insert("pinned", pinned.join(","));
        }
        _ => {}
    }
}

fn card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    container(content).padding(t.size.space_md).width(Length::Fill).class(Container::Card).into()
}

/// A demo cell: the control above a muted caption.
fn cell<'a>(caption_text: &'a str, content: impl Into<Element<'a, Message>>, width: f32) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    column![content.into(), caption(caption_text).class(TextClass::Muted)].spacing(t.size.space_xs).width(width).into()
}

fn wrap<'a>(items: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    row(items).spacing(t.size.space_md).wrap().vertical_spacing(t.size.space_md).into()
}

fn text_fields(g: &Gallery) -> Element<'_, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let w = s.control_2xl * 3.25;
    let input = move |key: &'static str| move |v| Message::Text(key, v);
    let states = wrap(vec![
        cell("Default", text_field("Placeholder", g.text("tf-default")).on_input(input("tf-default")), w),
        cell("Filled", text_field("Placeholder", g.text("tf-filled")).on_input(input("tf-filled")), w),
        cell("Error", text_field("Placeholder", g.text("tf-error")).invalid(true).on_input(input("tf-error")), w),
        cell("Disabled", text_field::<Message>("Placeholder", "").disabled(true), w),
        cell("Read-only", text_field("", g.text("tf-ro")).read_only(true).on_input(input("tf-ro")), w),
        cell("Borderless", text_field("Placeholder", g.text("tf-bare")).borderless(true).on_input(input("tf-bare")), w),
    ]);
    let labelled = row![
        text_field("ewe-laptop", g.text("device"))
            .label("Device name")
            .helper("Shown to other devices on your network.")
            .on_input(input("device")),
        text_field("username", g.text("username"))
            .label("Username")
            .error("Use lowercase letters, numbers and dashes only.")
            .on_input(input("username")),
        text_field("How others see you", g.text("display"))
            .label("Display name")
            .optional(true)
            .on_input(input("display")),
    ]
    .spacing(s.space_md)
    .align_y(Alignment::Start);
    let content = wrap(vec![
        cell("Leading icon", text_field("Search settings", g.text("lead")).icon("search").on_input(input("lead")), w),
        cell(
            "Trailing action",
            text_field("Password", g.text("password"))
                .secure(!g.toggle("show-pw"))
                .trailing_action(
                    if g.toggle("show-pw") { "eye-off" } else { "eye" },
                    "Show password",
                    Message::Toggle("show-pw", !g.toggle("show-pw")),
                )
                .on_input(input("password")),
            w,
        ),
        cell("Suffix", text_field("0", g.text("cache")).suffix("MB").on_input(input("cache")), w),
        cell(
            "Clearable",
            text_field("https://", g.text("url"))
                .icon("link")
                .on_clear(Message::Text("url", String::new()))
                .on_input(input("url")),
            w,
        ),
    ]);
    let sizes = wrap(
        SIZES
            .iter()
            .map(|(size, name)| {
                cell(
                    name,
                    text_field("Placeholder", g.text("sizes")).icon("user").size(*size).on_input(input("sizes")),
                    w,
                )
            })
            .collect(),
    );
    column![states, labelled, content, sizes].spacing(s.space_lg).into()
}

fn search_fields(g: &Gallery) -> Element<'_, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let w = s.control_2xl * 4.5;
    let input = move |key: &'static str| move |v| Message::Text(key, v);
    let clear = |key: &'static str| Message::Text(key, String::new());
    column![
        wrap(vec![
            cell(
                "Empty, with shortcut",
                search_field("Search", g.text("search-empty"))
                    .shortcut(["Ctrl", "K"])
                    .on_input(input("search-empty"))
                    .on_clear(clear("search-empty")),
                w,
            ),
            cell(
                "Typing, clearable",
                search_field("Search", g.text("search-typing"))
                    .shortcut(["Ctrl", "K"])
                    .on_input(input("search-typing"))
                    .on_clear(clear("search-typing")),
                w,
            ),
            cell("Disabled", search_field::<Message>("Search", "").disabled(true), w),
            cell(
                "Borderless · lg, a filter in a toolbar",
                search_field("Filter", g.text("search-bare"))
                    .size(ControlSize::Lg)
                    .borderless(true)
                    .on_input(input("search-bare"))
                    .on_clear(clear("search-bare")),
                w,
            ),
        ]),
        cell(
            "Launcher · xl · 40px",
            search_field("Search apps and files", g.text("launcher"))
                .size(ControlSize::Xl)
                .shortcut_always(["Esc"])
                .on_input(input("launcher"))
                .on_clear(clear("launcher")),
            s.control_2xl * 10.0,
        ),
        cell(
            "Installer · 2xl · 48px",
            search_field("Search for a city or time zone", g.text("city"))
                .size(ControlSize::Xxl)
                .on_input(input("city")),
            s.control_2xl * 10.0,
        ),
        row![
            ewe::typography::h4("Packages").width(Length::Fill),
            search_field("Filter", g.text("filter"))
                .size(ControlSize::Sm)
                .width(s.control_2xl * 4.0)
                .on_input(input("filter")),
        ]
        .spacing(s.space_s)
        .align_y(Alignment::Center),
    ]
    .spacing(s.space_lg)
    .into()
}

fn textareas(g: &Gallery) -> Element<'_, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let ed = |key: &'static str| &g.editors[key];
    column![
        row![
            textarea(ed("report-empty"))
                .label("Description")
                .placeholder("Describe what went wrong…")
                .max_length(500)
                .on_action(|a| Message::Edit("report-empty", a)),
            textarea(ed("report")).label("Description").max_length(500).on_action(|a| Message::Edit("report", a)),
            textarea(ed("short"))
                .label("Description")
                .error("Write at least 20 characters.")
                .on_action(|a| Message::Edit("short", a)),
        ]
        .spacing(s.space_md),
        row![
            textarea::<Message>(ed("notes"))
                .label("Notes")
                .placeholder("Syncing is off, so notes can't be edited.")
                .disabled(true),
            textarea(ed("report-ro")).label("Read-only").read_only(true).on_action(|a| Message::Edit("report-ro", a)),
        ]
        .spacing(s.space_md),
    ]
    .spacing(s.space_lg)
    .into()
}

fn selects(g: &Gallery) -> Element<'_, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let w = s.control_2xl * 3.25;
    let pick = |key: &'static str| move |v: &str| Message::Pick(key, v.to_string());
    let chosen = |key: &str, list: &'static [&'static str]| {
        g.pick(key).and_then(|p| list.iter().copied().find(|o| *o == p.as_str()))
    };
    let states = wrap(vec![
        cell("Default", select(&LAYOUTS[..], None::<&str>).on_change(pick("sel-empty")).placeholder("Choose…"), w),
        cell("Filled", select(&LAYOUTS[..], Some("English (US)")).on_change(pick("sel-filled")), w),
        cell(
            "Error",
            select(&LAYOUTS[..], None::<&str>).on_change(pick("sel-err")).placeholder("Choose…").invalid(true),
            w,
        ),
        cell("Disabled", select(&LAYOUTS[..], Some("English (US)")).on_change(pick("sel-dis")).disabled(true), w),
    ]);
    let labelled = row![
        select(&LAYOUTS[..], chosen("layout", &LAYOUTS))
            .on_change(pick("layout"))
            .label("Keyboard layout")
            .icon("keyboard"),
        select(&LAYOUTS[..], None::<&str>)
            .on_change(pick("sel-req"))
            .label("Language")
            .placeholder("Choose…")
            .error("Choose the language of the installed system."),
    ]
    .spacing(s.space_md);
    let sizes = wrap(
        SIZES[..4]
            .iter()
            .map(|(size, name)| {
                cell(
                    name,
                    select(&RESOLUTIONS[..], chosen("resolution", &RESOLUTIONS))
                        .on_change(pick("resolution"))
                        .size(*size),
                    w,
                )
            })
            .collect(),
    );
    let pinned: Vec<String> = g.text("pinned").split(',').filter(|s| !s.is_empty()).map(String::from).collect();
    let zone = g.pick("zone").cloned();
    let combos = row![
        combobox(&g.zones, zone.as_ref())
            .placeholder("Search for a city")
            .on_change(|z| Message::Pick("zone", z))
            .label("Time zone")
            .icon("globe"),
        combobox(&g.apps, None)
            .placeholder("Add an app")
            .on_change(|a: String| Message::Text("pinned-add", a))
            .label("Pinned apps")
            .chosen(pinned.clone(), move |i| {
                let mut rest = pinned.clone();
                rest.remove(i);
                Message::Text("pinned", rest.join(","))
            }),
    ]
    .spacing(s.space_md);
    column![states, labelled, sizes, combos].spacing(s.space_lg).into()
}

fn steppers(g: &Gallery) -> Element<'_, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let n = |key: &str, d: f32| g.slide(key, d) as i64;
    let set = |key: &'static str| move |v: i64| Message::Slide(key, v as f32);
    column![
        wrap(vec![
            cell(
                "Default",
                number_stepper(n("stepper", 4.0)).on_change(set("stepper")).range(0..=32),
                s.control_2xl * 2.5
            ),
            cell(
                "Two digits",
                number_stepper(n("stepper-12", 12.0)).on_change(set("stepper-12")).range(0..=32),
                s.control_2xl * 2.5
            ),
            cell("At minimum", number_stepper(1).on_change(set("min")).range(1..=10), s.control_2xl * 2.5),
            cell("Error", number_stepper(99).on_change(set("err")).range(0..=999).invalid(true), s.control_2xl * 2.5),
            cell("Disabled", number_stepper(4).on_change(set("dis")).disabled(true), s.control_2xl * 2.5),
        ]),
        row![
            number_stepper(n("gaps", 8.0))
                .on_change(set("gaps"))
                .range(0..=32)
                .unit("px")
                .name("gaps")
                .label("Gaps between windows")
                .helper("0 to 32 px"),
            number_stepper(n("workspaces", 6.0))
                .on_change(set("workspaces"))
                .range(1..=10)
                .name("workspaces")
                .label("Workspaces"),
            number_stepper(n("screen-off", 5.0))
                .on_change(set("screen-off"))
                .range(1..=60)
                .unit("min")
                .name("minutes")
                .label("Screen off after")
                .error("Use 1 to 60 minutes."),
        ]
        .spacing(s.space_lg),
    ]
    .spacing(s.space_lg)
    .into()
}

fn switches(g: &Gallery) -> Element<'_, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let tog = |key: &'static str| move |v| Message::Toggle(key, v);
    let grid = |size: ControlSize, on_key: &'static str, off_key: &'static str| {
        row![
            switch(g.toggle(off_key)).size(size).on_toggle(tog(off_key)),
            switch(g.toggle(on_key)).size(size).on_toggle(tog(on_key)),
            switch::<Message>(false).size(size),
            switch::<Message>(true).size(size),
        ]
        .spacing(s.space_md)
        .align_y(Alignment::Center)
    };
    column![
        row![
            cell(
                "md · 32 × 18 · thumb 12 (off, on, disabled)",
                grid(ControlSize::Md, "sw-on", "sw-off"),
                s.control_2xl * 6.0
            ),
            cell("lg · 40 × 24 · thumb 18", grid(ControlSize::Lg, "sw-lg-on", "sw-lg-off"), s.control_2xl * 6.0),
        ]
        .spacing(s.space_md),
        switch(g.toggle("labelled")).label("With a label").on_toggle(tog("labelled")),
        list([
            container(
                switch_row("Night light", g.toggle("night"))
                    .description("Warmer colors after sunset")
                    .on_toggle(tog("night")),
            )
            .padding(s.space_s)
            .into(),
            container(
                switch_row("Do not disturb", g.toggle("dnd"))
                    .description("Hide notification banners")
                    .on_toggle(tog("dnd")),
            )
            .padding(s.space_s)
            .into(),
            container(switch_row::<Message>("Bluetooth", false).description("Turn on to find nearby devices"))
                .padding(s.space_s)
                .into(),
            container(switch_row("Wi-Fi", true).description("Turning on…").busy(true).on_toggle(tog("wifi")))
                .padding(s.space_s)
                .into(),
        ]),
        list([list_row("Show battery percentage")
            .tile("battery-full")
            .trailing(switch(g.toggle("battery")).on_toggle(tog("battery")))
            .on_press(Message::Toggle("battery", !g.toggle("battery")))
            .into()]),
    ]
    .spacing(s.space_md)
    .into()
}

fn checks(g: &Gallery) -> Element<'_, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let tog = |key: &'static str| move |v| Message::Toggle(key, v);
    let matrix = column![
        row![
            caption("Unchecked").class(TextClass::Muted).width(s.control_2xl * 1.5),
            checkbox("Default", g.toggle("check-un")).on_toggle(tog("check-un")),
            checkbox("Error", false).invalid(true).on_toggle(tog("check-x")),
            checkbox::<Message>("Disabled", false),
        ]
        .spacing(s.space_md),
        row![
            caption("Checked").class(TextClass::Muted).width(s.control_2xl * 1.5),
            checkbox("Default", g.toggle("check-checked")).on_toggle(tog("check-checked")),
            checkbox("Error", true).invalid(true).on_toggle(tog("check-x")),
            checkbox::<Message>("Disabled", true),
        ]
        .spacing(s.space_md),
        row![
            caption("Mixed").class(TextClass::Muted).width(s.control_2xl * 1.5),
            checkbox("Default", false).indeterminate(true).on_toggle(tog("check-x")),
            checkbox("Error", false).indeterminate(true).invalid(true).on_toggle(tog("check-x")),
            checkbox::<Message>("Disabled", false).indeterminate(true),
        ]
        .spacing(s.space_md),
    ]
    .spacing(s.space_s);
    let labelled = column![
        checkbox("Show battery percentage", g.toggle("battery")).on_toggle(tog("battery")),
        checkbox("Start ewe Files on login", g.toggle("files-login")).on_toggle(tog("files-login")),
        checkbox("Send anonymous usage data", g.toggle("usage"))
            .description("Helps improve ewe. Nothing personal is collected.")
            .on_toggle(tog("usage")),
        checkbox::<Message>("Use proprietary drivers", false).description("Not available for this graphics card."),
    ]
    .spacing(s.space_s);
    let kids =
        [("linux-zen 6.10.3", "updates-linux"), ("mesa 24.2.1", "updates-mesa"), ("firefox 130.0", "updates-firefox")];
    let all = kids.iter().all(|(_, k)| g.toggle(k));
    let some = kids.iter().any(|(_, k)| g.toggle(k));
    let set_all = |v: bool| Message::Text("updates-all", if v { "on".into() } else { "off".into() });
    let mut group =
        column![checkbox("All updates", all).indeterminate(some && !all).on_toggle(set_all)].spacing(s.space_s);
    for (label, key) in kids {
        group = group.push(
            container(checkbox(label, g.toggle(key)).on_toggle(tog(key)))
                .padding(ewe::iced::Padding { left: s.icon_md + s.space_s, ..ewe::iced::Padding::ZERO }),
        );
    }
    row![column![matrix, labelled].spacing(s.space_lg).width(Length::Fill), group.width(Length::Fill)]
        .spacing(s.space_lg)
        .into()
}

fn radios(g: &Gallery) -> Element<'_, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let pick = |key: &'static str| move |v: &'static str| Message::Pick(key, v.to_string());
    let lid = g.pick("lid").map(String::as_str);
    let lid = ["Suspend", "Hibernate", "Do nothing", "Shut down"].into_iter().find(|o| Some(*o) == lid);
    let matrix = column![
        row![
            caption("Unselected").class(TextClass::Muted).width(s.control_2xl * 1.5),
            radio("Default", "a", None).on_change(pick("r")),
            radio("Error", "a", None).on_change(pick("r")).invalid(true),
            radio("Disabled", "a", None).on_change(pick("r")).disabled(true),
        ]
        .spacing(s.space_md),
        row![
            caption("Selected").class(TextClass::Muted).width(s.control_2xl * 1.5),
            radio("Default", "a", Some("a")).on_change(pick("r")),
            radio("Error", "a", Some("a")).on_change(pick("r")).invalid(true),
            radio("Disabled", "a", Some("a")).on_change(pick("r")).disabled(true),
        ]
        .spacing(s.space_md),
    ]
    .spacing(s.space_s);
    let group = radio_group(
        [
            RadioOption::new("Suspend", "Suspend").description("Uses a little power and resumes instantly."),
            RadioOption::new("Hibernate", "Hibernate").description("Uses no power; resuming takes longer."),
            RadioOption::new("Do nothing", "Do nothing"),
            RadioOption::new("Shut down", "Shut down")
                .description("Disabled while an external monitor is connected.")
                .disabled(true),
        ],
        lid,
    )
    .on_change(pick("lid"))
    .label("When the lid is closed");
    let invalid = radio_group(
        [RadioOption::new("Erase", "Erase the disk"), RadioOption::new("Alongside", "Install alongside")],
        None,
    )
    .on_change(pick("install"))
    .label("Installation type")
    .error("Choose how to install ewe.");
    row![matrix.width(Length::Fill), column![group, invalid].spacing(s.space_lg).width(Length::Fill)]
        .spacing(s.space_lg)
        .into()
}

fn sliders(g: &Gallery) -> Element<'_, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let set = |key: &'static str| move |v| Message::Slide(key, v);
    let volume = g.slide("volume", 64.0);
    let brightness = g.slide("brightness", 30.0);
    let scale = g.slide("scale", 150.0);
    let popup = g.slide("popup", 72.0);
    let w = s.control_2xl * 6.0;
    column![
        row![
            cell("Default", slider(0.0..=100.0, 40.0).on_change(set("s-default")), w),
            cell("Disabled", slider(0.0..=100.0, 40.0).on_change(set("s-dis")).disabled(true), w),
        ]
        .spacing(s.space_lg),
        slider(0.0..=100.0, volume)
            .on_change(set("volume"))
            .icons("volume-1", "volume-2")
            .value_label(format!("{volume:.0}%")),
        slider(0.0..=100.0, brightness)
            .on_change(set("brightness"))
            .icons("sun-dim", "sun")
            .value_label(format!("{brightness:.0}%")),
        field(
            container(slider(100.0..=200.0, scale).on_change(set("scale")).step(25.0).tick_labels([
                (100.0, "100%"),
                (125.0, "125%"),
                (150.0, "150%"),
                (175.0, "175%"),
                (200.0, "200%")
            ]),)
            .width(w),
        )
        .label("Scale")
        .width(Length::Shrink),
        container(
            slider(0.0..=100.0, popup)
                .on_change(set("popup"))
                .size(ControlSize::Lg)
                .start_icon("volume-2")
                .value_label(format!("{popup:.0}%")),
        )
        .padding(ewe::iced::Padding::from([s.space_s, s.space_md]))
        .width(s.control_2xl * 7.5)
        .class(Container::Popover),
    ]
    .spacing(s.space_lg)
    .into()
}

fn segments(g: &Gallery) -> Element<'_, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let pick = |key: &'static str| move |v: &'static str| Message::Pick(key, v.to_string());
    let cur = |key: &str, d: &'static str| -> &'static str {
        let v = g.pick(key).map(String::as_str).unwrap_or(d);
        [
            "Dark",
            "Light",
            "Day",
            "Week",
            "Month",
            "Wi-Fi",
            "Ethernet",
            "VPN",
            "All",
            "Installed",
            "Updates",
            "Panel",
            "Bottom",
            "Grid",
            "Files",
            "Packages",
            "One",
            "Two",
            "Three",
            "Output",
            "Input",
            "Apps",
        ]
        .into_iter()
        .find(|o| *o == v)
        .unwrap_or(d)
    };
    let labels = |opts: &'static [&'static str]| opts.iter().map(|o| Segment::new(*o, *o)).collect::<Vec<_>>();
    column![
        wrap(vec![
            cell(
                "Selected: first",
                segmented(labels(&["Dark", "Light"]), cur("seg-mode", "Dark")).on_change(pick("seg-mode")),
                s.control_2xl * 3.0
            ),
            cell(
                "Three options",
                segmented(labels(&["Day", "Week", "Month"]), cur("seg-period", "Week")).on_change(pick("seg-period")),
                s.control_2xl * 4.0
            ),
            cell(
                "One disabled",
                segmented(
                    [
                        Segment::new("Wi-Fi", "Wi-Fi"),
                        Segment::new("Ethernet", "Ethernet"),
                        Segment::new("VPN", "VPN").disabled(true)
                    ],
                    cur("seg-net", "Wi-Fi"),
                )
                .on_change(pick("seg-net")),
                s.control_2xl * 4.5,
            ),
        ]),
        cell(
            "Accent: the one primary filter of a view",
            segmented(labels(&["All", "Installed", "Updates"]), cur("seg-filter", "All"))
                .on_change(pick("seg-filter"))
                .accent(true),
            s.control_2xl * 5.0,
        ),
        wrap(vec![
            cell(
                "Icon only",
                segmented(
                    [
                        Segment::icon_only("Panel", "panel-top", "Panel"),
                        Segment::icon_only("Bottom", "panel-bottom", "Bottom"),
                        Segment::icon_only("Grid", "layout-grid", "Grid"),
                    ],
                    cur("seg-view", "Panel"),
                )
                .on_change(pick("seg-view")),
                s.control_2xl * 2.5,
            ),
            cell(
                "Icon and label",
                segmented(
                    [
                        Segment::new("Files", "Files").icon("folder"),
                        Segment::new("Packages", "Packages").icon("package")
                    ],
                    cur("seg-src", "Files"),
                )
                .on_change(pick("seg-src")),
                s.control_2xl * 4.0,
            ),
        ]),
        wrap(
            [(ControlSize::Sm, "sm · 24px"), (ControlSize::Md, "md · 28px"), (ControlSize::Lg, "lg · 32px")]
                .into_iter()
                .map(|(size, name)| {
                    cell(
                        name,
                        segmented(labels(&["One", "Two", "Three"]), cur("seg-size", "One"))
                            .on_change(pick("seg-size"))
                            .size(size),
                        s.control_2xl * 4.0,
                    )
                })
                .collect(),
        ),
        cell(
            "Full width",
            segmented(labels(&["Output", "Input", "Apps"]), cur("seg-io", "Output"))
                .on_change(pick("seg-io"))
                .block(true),
            s.control_2xl * 7.0
        ),
    ]
    .spacing(s.space_lg)
    .into()
}

fn groups(g: &Gallery) -> Element<'_, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let period = g.pick("tg-period").map(String::as_str).unwrap_or("Week");
    let align = g.pick("tg-align").map(String::as_str).unwrap_or("left");
    column![
        wrap(vec![
            cell(
                "Toggle group",
                button_group(["Day", "Week", "Month"].map(|p| {
                    GroupItem::new(p).selected(p == period).on_press(Message::Pick("tg-period", p.to_string()))
                })),
                s.control_2xl * 4.0,
            ),
            cell(
                "Icon group",
                button_group(
                    [
                        ("left", "align-left", "Align left"),
                        ("center", "align-center", "Center"),
                        ("right", "align-right", "Align right")
                    ]
                    .map(|(v, i, n)| GroupItem::icon_only(i, n)
                        .selected(v == align)
                        .on_press(Message::Pick("tg-align", v.to_string())),)
                ),
                s.control_2xl * 2.5,
            ),
            cell(
                "Actions",
                button_group([
                    GroupItem::new("Zoom out").icon("zoom-out").on_press(Message::Press("zoom-out")),
                    GroupItem::new("100%").on_press(Message::Press("zoom-reset")),
                    GroupItem::new("Zoom in").icon("zoom-in").on_press(Message::Press("zoom-in")),
                ]),
                s.control_2xl * 6.0,
            ),
        ]),
        wrap(vec![
            cell(
                "Split button",
                split_button("Install")
                    .on_press(Message::Press("install"))
                    .on_menu(Message::Press("install-menu"))
                    .icon("download"),
                s.control_2xl * 3.0,
            ),
            cell(
                "Secondary",
                split_button("Back up now")
                    .on_press(Message::Press("backup"))
                    .on_menu(Message::Press("backup-menu"))
                    .variant(Variant::Secondary)
                    .icon("cloud-upload"),
                s.control_2xl * 3.5,
            ),
            cell(
                "Disabled",
                split_button("Install")
                    .on_press(Message::Press("x"))
                    .on_menu(Message::Press("x"))
                    .icon("download")
                    .disabled(true),
                s.control_2xl * 3.0,
            ),
        ]),
    ]
    .spacing(s.space_lg)
    .into()
}

fn shortcuts(g: &Gallery) -> Element<'_, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let sc = |key: &str| Shortcut::parse(g.text(key));
    let launcher = sc("sc-launcher");
    let recording = g.toggle("rec-launcher");
    let held = sc("held");
    let states = column![
        cell(
            "Set — click to record (Esc cancels, Backspace clears)",
            shortcut_recorder(launcher.as_ref())
                .default_value(Shortcut::parse("Super+Space"))
                .recording(recording)
                .held(if recording { held.clone() } else { None })
                .on_start(Message::Toggle("rec-launcher", true))
                .on_change(|k| Message::Text("sc-launcher", k.to_string()))
                .on_held(|k| Message::Text("held", k.to_string()))
                .on_cancel(Message::Toggle("rec-launcher", false))
                .on_clear(Message::Text("sc-launcher", String::new()))
                .on_reset(Message::Text("sc-launcher", "Super+Space".into())),
            s.control_2xl * 6.0,
        ),
        cell(
            "Not set",
            shortcut_recorder(None)
                .default_value(Shortcut::parse("Super+N"))
                .on_start(Message::Press("rec"))
                .on_reset(Message::Press("reset")),
            s.control_2xl * 6.0,
        ),
        cell(
            "Recording",
            shortcut_recorder(None).recording(true).on_start(Message::Press("rec")).on_reset(Message::Press("reset")),
            s.control_2xl * 6.0,
        ),
        cell(
            "Recording · keys held",
            shortcut_recorder(None).recording(true).held(held.clone()).on_start(Message::Press("rec")),
            s.control_2xl * 6.0,
        ),
        shortcut_recorder(sc("sc-conflict").as_ref())
            .conflict("Lock screen")
            .width(s.control_2xl * 5.5)
            .on_start(Message::Press("rec"))
            .on_clear(Message::Press("clear")),
        cell("Disabled", shortcut_recorder::<Message>(sc("sc-launcher").as_ref()).disabled(true), s.control_2xl * 6.0),
    ]
    .spacing(s.space_md);
    let row_of = |icon_name: &'static str, title: &'static str, key: &'static str| {
        list_row(title)
            .icon(icon_name)
            .trailing(
                shortcut_recorder(sc(key).as_ref())
                    .on_start(Message::Press("rec"))
                    .on_clear(Message::Text(key, String::new()))
                    .on_reset(Message::Press("reset"))
                    .default_value(Shortcut::parse("Super+Shift+N")),
            )
            .into()
    };
    let page_list = list([
        row_of("search", "Open launcher", "sc-launcher"),
        row_of("camera", "Take screenshot", "sc-screenshot"),
        row_of("moon", "Toggle night light", "sc-night"),
    ]);
    column![states, page_list].spacing(s.space_lg).into()
}

fn accents(g: &Gallery) -> Element<'_, Message> {
    let t = ewe::theme::tokens();
    let presets = &ewe::tokens::Tokens::ewe_dark().accent_presets;
    let name = g.pick("accent").cloned().unwrap_or_default();
    let value = presets.iter().find(|p| p.name == name).map(|p| p.color).unwrap_or(t.color.accent);
    field(
        accent_picker(presets, value)
            .on_change(|p| Message::Pick("accent", p.name))
            .on_custom(Message::Press("custom-accent")),
    )
    .label("Accent color")
    .helper("Ewellow is the default. Buttons, switches, the focus ring and window borders follow it.")
    .into()
}

pub fn view<'a>(g: &'a Gallery, _core: &'a Core) -> Element<'a, Message> {
    page()
        .title("Form controls")
        .description("Fields, choices, sliders, segmented controls, button groups, shortcuts and accents")
        .push(section_header("Text field").overline())
        .push(card(text_fields(g)))
        .push(section_header("Search field").overline())
        .push(card(search_fields(g)))
        .push(section_header("Textarea").overline())
        .push(card(textareas(g)))
        .push(section_header("Select and combobox").overline())
        .push(card(selects(g)))
        .push(section_header("Number stepper").overline())
        .push(card(steppers(g)))
        .push(section_header("Switch").overline())
        .push(card(switches(g)))
        .push(section_header("Checkbox").overline())
        .push(card(checks(g)))
        .push(section_header("Radio").overline())
        .push(card(radios(g)))
        .push(section_header("Slider").overline())
        .push(card(sliders(g)))
        .push(section_header("Segmented control").overline())
        .push(card(segments(g)))
        .push(section_header("Button group").overline())
        .push(card(groups(g)))
        .push(section_header("Shortcut recorder").overline())
        .push(card(shortcuts(g)))
        .push(section_header("Accent picker").overline())
        .push(card(accents(g)))
        .into()
}

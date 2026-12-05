//! Content and layout: a toolbar at two widths, a split view holding a tree
//! and an icon grid (a small Files), image and thumbnail states, app icons,
//! Markdown, an About page and the status pages.

use std::cell::RefCell;

use ewe::app::Core;
use ewe::prelude::*;
use ewe::theme::{Container, Text as TextClass};
use ewe::widget::image::{Corner, Fit, Handle, ImageState};
use ewe::widget::markdown::{self, Item};
use ewe::widget::{
    Segment, about, app_icon, column, container, grid_tile, icon_grid, image, page, row, search_field, section_header,
    split, status_empty, status_error, status_loading, status_offline, tool, tool_choice, tool_element, toolbar, tree,
    tree_node,
};

use crate::{Gallery, Message};

fn cap<'a>(text: &'a str) -> Element<'a, Message> {
    caption(text).class(TextClass::Muted).into()
}

// ---------------------------------------------------------------------------
// Toolbar
// ---------------------------------------------------------------------------

fn files_toolbar<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let hidden = g.toggle("tb-hidden");
    let view: &'static str = if g.pick("tb-view").map(String::as_str) == Some("list") { "list" } else { "grid" };
    let crumbs = row![body("Home").class(TextClass::Secondary), body("›").class(TextClass::Muted), body("Documents")]
        .spacing(ewe::theme::tokens().size.space_xs)
        .align_y(Alignment::Center);
    toolbar()
        .push(tool("arrow-left", "Back").on_press(Message::Press("back")).keep())
        .push(tool("arrow-right", "Forward").keep())
        .push(tool("arrow-up", "Up").on_press(Message::Press("up")).keep())
        .separator()
        .push(tool_element(crumbs).grow())
        .push(
            tool_element(
                search_field("Search", g.text("tb-search")).on_input(|v| Message::Text("tb-search", v)).width(180),
            )
            .overflow(tool("search", "Search").on_press(Message::Press("search"))),
        )
        .separator()
        .push(tool("folder-plus", "New folder").labelled().on_press(Message::Press("new-folder")))
        .push(
            tool("eye", "Show hidden files")
                .selected(hidden)
                .shortcut(["Ctrl", "H"])
                .on_press(Message::Toggle("tb-hidden", !hidden)),
        )
        .push(
            tool_choice(
                [Segment::icon_only("list", "list", "List"), Segment::icon_only("grid", "layout-grid", "Grid")],
                view,
            )
            .label("View")
            .on_change(|v: &'static str| Message::Pick("tb-view", v.to_string())),
        )
        .into()
}

fn toolbars<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let framed = |w: f32, e: Element<'a, Message>| {
        container(e).padding([s.space_xs, s.space_s]).width(w).class(Container::ListRaised)
    };
    column![
        cap("Wide: every tool inline; the breadcrumb takes the room left"),
        framed(760.0, files_toolbar(g)),
        cap("Narrow: the last tools fold into More, in order; Back, Forward and Up are kept"),
        framed(300.0, files_toolbar(g)),
    ]
    .spacing(s.space_s)
    .into()
}

// ---------------------------------------------------------------------------
// Split view: a tree beside an icon grid
// ---------------------------------------------------------------------------

const FILES: [(&str, &str, bool); 9] = [
    ("Projects", "folder", true),
    ("Invoices", "folder", true),
    ("Release notes for ewe 0.55 and the plans after it.md", "file-text", false),
    ("budget-2026.ods", "sheet", false),
    ("Flock.png", "", false),
    ("Dawn.jpg", "", false),
    ("talk.mp4", "video", false),
    ("backup.tar.zst", "archive", false),
    ("broken.png", "", false),
];

fn sidebar<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let open = |k: &'static str, default: bool| g.toggles.get(k).copied().unwrap_or(default);
    let selected = g.pick("tree").map(String::as_str).unwrap_or("documents");
    let key = |k: &str| -> &'static str {
        ["home", "documents", "projects", "invoices", "music", "pictures", "account", "trash"]
            .into_iter()
            .find(|c| *c == k)
            .unwrap_or("home")
    };
    container(
        tree([
            tree_node("home", "Home").icon("house").expanded(open("home", true)).children([
                tree_node("documents", "Documents").icon("folder").expanded(open("documents", true)).children([
                    tree_node("projects", "Projects").icon("folder").lazy().expanded(open("projects", true)),
                    tree_node("invoices", "Invoices").icon("folder").lazy().expanded(open("invoices", false)),
                ]),
                tree_node("music", "Music").icon("folder").lazy().expanded(open("music", false)),
                tree_node("pictures", "Pictures").icon("folder").trailing_value("214"),
            ]),
            tree_node("account", "Your account").icon("cloud").lazy().expanded(open("account", false)),
            tree_node("trash", "Trash").icon("trash-2").disabled(true),
        ])
        .selected(Some(key(selected)))
        .on_select(|k| Message::Pick("tree", k.to_string()))
        .on_toggle(Message::Toggle),
    )
    .padding(ewe::theme::tokens().size.space_xs)
    .into()
}

thread_local! {
    /// Generated pictures (the gallery ships none), one per scheme.
    static PICTURES: RefCell<Vec<(String, [Handle; 2])>> = const { RefCell::new(Vec::new()) };
}

/// Two small pictures painted from the scheme's own colours: a dawn sky
/// (accent into the sunken surface, a sun) and a flock-grey band.
fn pictures() -> [Handle; 2] {
    let t = ewe::theme::tokens();
    let key = t.scheme.slug.clone();
    PICTURES.with(|p| {
        if let Some((_, h)) = p.borrow().iter().find(|(k, _)| *k == key) {
            return h.clone();
        }
        let c = &t.color;
        let paint = |w: u32, h: u32, top: ewe::theme::Rgba, bottom: ewe::theme::Rgba, sun: Option<ewe::theme::Rgba>| {
            let mut px = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h {
                for x in 0..w {
                    let mut col = top.mix(bottom, y as f32 / h as f32);
                    if let Some(s) = sun {
                        let (dx, dy) = (x as f32 - w as f32 * 0.7, y as f32 - h as f32 * 0.62);
                        if dx * dx + dy * dy < (h as f32 * 0.16).powi(2) {
                            col = s;
                        }
                    }
                    px.extend([col.r, col.g, col.b, 1.0].map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8));
                }
            }
            Handle::from_rgba(w, h, px)
        };
        let made = [
            paint(160, 100, c.accent_subtle, c.surface_sunken, Some(c.accent)),
            paint(100, 160, c.surface_hover, c.border_strong, None),
        ];
        p.borrow_mut().push((key, made.clone()));
        made
    })
}

fn folder<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let [dawn, flock] = pictures();
    let picked: Option<usize> = g.pick("grid").and_then(|v| v.parse().ok());
    let grid = icon_grid(FILES.iter().enumerate().map(|(i, (name, glyph, is_dir))| {
        let tile = grid_tile(*name).selected(picked == Some(i));
        match *name {
            "Flock.png" => tile.thumbnail(flock.clone()),
            "Dawn.jpg" => tile.thumbnail(dawn.clone()),
            "broken.png" => tile.thumbnail(ImageState::Failed),
            _ if *is_dir => tile.icon(glyph).accent(true),
            _ => tile.icon(glyph),
        }
    }))
    .on_select(|i, _| Message::Pick("grid", i.to_string()))
    .on_activate(|_| Message::Press("open"));
    container(grid).padding(ewe::theme::tokens().size.space_s).into()
}

fn files<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    container(
        split(sidebar(g), folder(g))
            .size(g.slide("split", 200.0))
            .min(160.0)
            .max(320.0)
            .default_size(200.0)
            .on_change(|px| Message::Slide("split", px)),
    )
    .height(3.0 * t.size.panel_sm / 2.0 + t.size.control_2xl)
    .width(Length::Fill)
    .class(Container::ListRaised)
    .into()
}

// ---------------------------------------------------------------------------
// Images and app icons
// ---------------------------------------------------------------------------

fn images<'a>() -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let [dawn, flock] = pictures();
    let labelled = |e: Element<'a, Message>, label: &'a str| column![e, cap(label)].spacing(s.space_xs);
    row![
        labelled(image(ImageState::Loading).square(s.icon_4xl).into(), "Loading"),
        labelled(image(dawn.clone()).square(s.icon_4xl).fit(Fit::Cover).into(), "Cover"),
        labelled(image(flock).square(s.icon_4xl).into(), "Contain"),
        labelled(image(ImageState::Failed).square(s.icon_4xl).into(), "Failed"),
        labelled(image(ImageState::Loading).width(240).height(144).corner(Corner::Rounded).into(), "Loading, rounded"),
        labelled(image(dawn).width(240).height(144).fit(Fit::Cover).corner(Corner::Rounded).into(), "A card's media"),
    ]
    .spacing(s.space_md)
    .align_y(Alignment::Start)
    .into()
}

fn app_icons<'a>() -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let labelled =
        |e: Element<'a, Message>, label: &'a str| column![e, cap(label)].spacing(s.space_xs).align_x(Alignment::Center);
    row![
        labelled(app_icon("ewe-files-app").size(IconSize::Xxl).fallback("folder").into(), "icon-2xl"),
        labelled(app_icon("ewe-files-app").size(IconSize::Xxxl).fallback("folder").into(), "icon-3xl"),
        labelled(app_icon("ewe-files-app").size(IconSize::Huge).fallback("folder").into(), "icon-4xl"),
        labelled(app_icon("org.example.NotInstalled").size(IconSize::Xxxl).into(), "Not installed"),
    ]
    .spacing(s.space_lg)
    .align_y(Alignment::End)
    .into()
}

// ---------------------------------------------------------------------------
// Markdown, About, status pages
// ---------------------------------------------------------------------------

const NOTES: &str = "## ewe 0.55

Files now opens **folders of photos** without stalling: thumbnails come from the
[thumbnail cache](https://specifications.freedesktop.org/thumbnail-spec/) or are decoded small, off the UI thread.

- A sidebar you can resize, with `Ctrl` `B` to hide it
- Drag files onto a folder to move them, hold `Ctrl` to copy
- Pins can be reordered

> Your settings move with you: nothing to set up again.

| Change | Where |
|---|---|
| Faster thumbnails | Files, Viewer |
| Reorderable pins | Places |

```
ewe-conf set desktop.files.sidebar 220
```
";

thread_local! {
    static PARSED: &'static [Item] = Box::leak(markdown::parse(NOTES).collect::<Vec<_>>().into_boxed_slice());
}

fn notes<'a>() -> Element<'a, Message> {
    let items: &'static [Item] = PARSED.with(|p| *p);
    container(ewe::widget::markdown(items).on_link(|_| Message::Press("link")))
        .padding(ewe::theme::tokens().size.space_md)
        .max_width(560)
        .class(Container::Card)
        .into()
}

fn about_page<'a>() -> Element<'a, Message> {
    container(
        about("ewe Gallery", env!("CARGO_PKG_VERSION"))
            .icon("ewe-gallery")
            .description("Every libewe component, in your scheme.")
            .link("Website", Message::Press("website"))
            .link("Report an issue", Message::Press("issues"))
            .credit("Design and code", ["The ewe contributors"])
            .license("GPL-3.0-or-later", Message::Press("license"))
            .on_copy(|_| Message::Press("copy-debug")),
    )
    .width(400)
    .class(Container::Card)
    .into()
}

fn statuses<'a>() -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let pane = |e: Element<'a, Message>| container(e).width(Length::Fill).height(240).class(Container::ListRaised);
    column![
        row![
            pane(status_loading().into()),
            pane(
                status_empty("folder-open", "This folder is empty")
                    .description("Drop files here, or create a folder.")
                    .into()
            ),
        ]
        .spacing(s.space_md),
        row![
            pane(
                status_error("Couldn’t open “Projects”")
                    .description("You don’t have permission to read it.")
                    .on_retry(Message::Press("retry"))
                    .into()
            ),
            pane(
                status_offline()
                    .description("Showing files from the last sync.")
                    .on_retry(Message::Press("retry"))
                    .into()
            ),
        ]
        .spacing(s.space_md),
    ]
    .spacing(s.space_md)
    .into()
}

pub fn view<'a>(g: &'a Gallery, _core: &'a Core) -> Element<'a, Message> {
    page()
        .title("Content")
        .description("Toolbars, split views, trees, icon grids, images and Markdown")
        .push(section_header("Toolbar").overline())
        .push(toolbars(g))
        .push(section_header("Split view, tree and icon grid").overline())
        .push(files(g))
        .push(section_header("Images and thumbnails").overline())
        .push(images())
        .push(section_header("App icons").overline())
        .push(app_icons())
        .push(section_header("Markdown").overline())
        .push(notes())
        .push(section_header("About").overline())
        .push(about_page())
        .push(section_header("Status pages").overline())
        .push(statuses())
        .max_width(960.0)
        .into()
}

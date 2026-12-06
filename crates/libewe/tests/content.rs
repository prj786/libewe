//! Content and layout widgets under `iced_test::Simulator`: the tree's keys,
//! the split divider (drag, double-click, keys, collapse), the toolbar's
//! overflow, the icon grid's cursor, drag and drop (sources onto targets,
//! rows reordered), an image moving from loading to ready or failed,
//! `bounded`'s CSS min-width / max-width, and the narrow tier (a row folding
//! its trailing part, a page's sides, an alert's actions wrapping).

use std::borrow::Cow;
use std::sync::Once;

use ewe::iced::keyboard::{self, Key, Modifiers, key::Named};
use ewe::iced::{Event, Length, Point, Settings, Size, mouse};
use ewe::widget::image::{ImageLoaded, ImageSource, Images, decode};
use ewe::widget::{
    Dropped, bounded, button, column, container, drag_area, drag_source, drop_target, ellipsis, grid_tile, icon_grid,
    image, reorderable, row, split, text, tool, toolbar, tree, tree_node,
};
use ewe::{Element, Renderer, Theme};
use iced_test::Simulator;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Select(&'static str),
    Toggle(&'static str, bool),
    Size(f32),
    Press(&'static str),
    Pick(usize, Modifiers),
    Open(usize),
    Reorder(usize, usize),
    Drop(Dropped<&'static str>),
}

type Sim<'a> = Simulator<'a, Msg, Theme, Renderer>;

fn sim_sized<'a>(size: Size, el: impl Into<Element<'a, Msg>>) -> Sim<'a> {
    static BACKEND: Once = Once::new();
    // SAFETY: set once, before any simulator (and so any renderer) exists.
    BACKEND.call_once(|| unsafe { std::env::set_var("ICED_TEST_BACKEND", "tiny-skia") });
    let settings = Settings {
        fonts: ewe::font::FILES.iter().map(|f| Cow::Borrowed(*f)).collect(),
        default_font: ewe::font::SANS,
        ..Settings::default()
    };
    // what the runtime wraps every view in: Tab, Shift+Tab, Escape
    Simulator::with_size(settings, size, ewe::focus::scope(el.into()))
}

fn sim<'a>(el: impl Into<Element<'a, Msg>>) -> Sim<'a> {
    sim_sized(Size::new(800.0, 600.0), el)
}

fn key(s: &mut Sim<'_>, named: Named) {
    let _ = s.tap_key(Key::Named(named));
}

fn press_with(s: &mut Sim<'_>, named: Named, modifiers: Modifiers) {
    let k = Key::Named(named);
    let _ = s.simulate([
        Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)),
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: k.clone(),
            modified_key: k,
            physical_key: keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        }),
        Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::empty())),
    ]);
}

/// Press at `from`, move through `via` to `to`, release there.
fn drag(s: &mut Sim<'_>, from: Point, to: Point) {
    s.point_at(from);
    let _ = s.simulate([Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))]);
    let mid = Point::new((from.x + to.x) / 2.0, (from.y + to.y) / 2.0);
    for p in [mid, to] {
        s.point_at(p);
        let _ = s.simulate([Event::Mouse(mouse::Event::CursorMoved { position: p })]);
    }
    let _ = s.simulate([Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))]);
}

fn center(s: &mut Sim<'_>, label: &str) -> Point {
    s.find(label).unwrap_or_else(|_| panic!("{label:?} on screen")).bounds().center()
}

fn glyph(name: &str) -> String {
    ewe::icon::codepoint(name).expect("a Lucide icon").to_string()
}

// ---------------------------------------------------------------------------
// Tree
// ---------------------------------------------------------------------------

fn places<'a>(docs_open: bool) -> Element<'a, Msg> {
    tree([
        tree_node("home", "Home").icon("house").expanded(true).children([
            tree_node("docs", "Documents").icon("folder").lazy().expanded(docs_open),
            tree_node("music", "Music").icon("folder"),
        ]),
        tree_node("trash", "Trash").icon("trash-2"),
    ])
    .selected(Some("home"))
    .on_select(Msg::Select)
    .on_toggle(Msg::Toggle)
    .into()
}

#[test]
fn tree_keys_open_close_and_move() {
    let mut s = sim(places(false));
    key(&mut s, Named::Tab); // Home
    key(&mut s, Named::ArrowRight); // open already: to its first child
    key(&mut s, Named::Enter); // select Documents
    key(&mut s, Named::ArrowRight); // Documents is closed (lazy): open it
    key(&mut s, Named::ArrowLeft); // closed: to the parent
    key(&mut s, Named::ArrowLeft); // Home is open: close it
    key(&mut s, Named::ArrowDown); // Documents
    key(&mut s, Named::ArrowDown); // Music
    key(&mut s, Named::Space);
    key(&mut s, Named::ArrowDown); // Trash
    key(&mut s, Named::ArrowLeft); // a root leaf: nothing
    key(&mut s, Named::Enter);
    assert_eq!(
        s.into_messages().collect::<Vec<_>>(),
        vec![
            Msg::Select("docs"),
            Msg::Toggle("docs", true),
            Msg::Toggle("home", false),
            Msg::Select("music"),
            Msg::Select("trash"),
        ]
    );
}

#[test]
fn tree_chevrons_toggle_and_lazy_nodes_show_loading() {
    let mut s = sim(places(true));
    assert!(s.find("Loading…").is_ok(), "an open lazy node without children is loading");
    // the chevron of Documents sits before its icon: click left of the label
    let label = s.find("Documents").unwrap().bounds();
    let t = ewe::theme::tokens();
    let chevron = Point::new(
        label.x - t.size.space_s - t.size.icon_md - t.size.space_xs - t.size.icon_md / 2.0,
        label.center_y(),
    );
    s.point_at(chevron);
    let _ = s.simulate(iced_test::simulator::click());
    s.click("Music").unwrap();
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Toggle("docs", false), Msg::Select("music")]);
}

// ---------------------------------------------------------------------------
// Split view
// ---------------------------------------------------------------------------

fn split_view<'a>() -> Element<'a, Msg> {
    split(text("Side pane"), text("Main pane"))
        .size(200.0)
        .min(120.0)
        .max(400.0)
        .default_size(180.0)
        .on_change(Msg::Size)
        .into()
}

#[test]
fn the_divider_drags_and_double_click_resets() {
    let mut s = sim(split_view());
    drag(&mut s, Point::new(200.0, 300.0), Point::new(260.0, 300.0));
    // dragging past the maximum stops there
    drag(&mut s, Point::new(200.0, 300.0), Point::new(700.0, 300.0));
    s.point_at(Point::new(200.0, 300.0));
    let _ = s.simulate(iced_test::simulator::click());
    let _ = s.simulate(iced_test::simulator::click());
    let sizes: Vec<Msg> = s.into_messages().collect();
    assert_eq!(sizes[..2], [Msg::Size(230.0), Msg::Size(260.0)], "{sizes:?}");
    assert_eq!(sizes.last(), Some(&Msg::Size(180.0)), "double-click: the default");
    assert!(sizes.contains(&Msg::Size(400.0)) && !sizes.iter().any(|m| matches!(m, Msg::Size(v) if *v > 400.0)));
}

#[test]
fn the_divider_is_a_tab_stop_moved_by_keys() {
    let mut s = sim(split_view());
    key(&mut s, Named::Tab); // nothing focusable in the side pane: the divider
    key(&mut s, Named::ArrowLeft);
    press_with(&mut s, Named::ArrowRight, Modifiers::SHIFT);
    key(&mut s, Named::Home);
    key(&mut s, Named::End);
    key(&mut s, Named::Enter);
    let t = ewe::theme::tokens();
    assert_eq!(
        s.into_messages().collect::<Vec<_>>(),
        vec![
            Msg::Size(200.0 - t.size.space_s),
            Msg::Size(200.0 + t.size.control_2xl),
            Msg::Size(120.0),
            Msg::Size(400.0),
            Msg::Size(180.0),
        ]
    );
}

#[test]
fn a_narrow_split_hides_its_side_pane() {
    let narrow = split(text("Side pane"), text("Main pane")).collapse_below(900.0).on_change(Msg::Size);
    let mut s = sim(narrow);
    assert!(s.find("Side pane").is_err(), "collapsed below 900px");
    assert_eq!(s.find("Main pane").unwrap().bounds().x, 0.0, "the main pane takes the width");
    key(&mut s, Named::Tab);
    key(&mut s, Named::ArrowLeft);
    assert!(s.into_messages().next().is_none(), "no divider while collapsed");
}

// ---------------------------------------------------------------------------
// Toolbar
// ---------------------------------------------------------------------------

fn files_toolbar<'a>(width: f32) -> Element<'a, Msg> {
    container(
        toolbar()
            .push(tool("arrow-left", "Back").on_press(Msg::Press("back")).keep())
            .push(tool("arrow-up", "Up").on_press(Msg::Press("up")).keep())
            .separator()
            .push(tool("folder-plus", "New folder").labelled().on_press(Msg::Press("new")))
            .push(tool("pencil", "Rename").labelled().on_press(Msg::Press("rename")))
            .separator()
            .push(tool("trash-2", "Delete").labelled().on_press(Msg::Press("delete"))),
    )
    .width(width)
    .into()
}

#[test]
fn a_wide_toolbar_shows_every_tool() {
    let mut s = sim(files_toolbar(700.0));
    for label in ["New folder", "Rename", "Delete"] {
        assert!(s.find(label).is_ok(), "{label} inline");
    }
    assert!(s.find(glyph("ellipsis").as_str()).is_err(), "no More button");
    s.click("Delete").unwrap();
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Press("delete")]);
}

#[test]
fn a_narrow_toolbar_folds_the_last_tools_into_more() {
    let mut s = sim(files_toolbar(240.0));
    assert!(s.find("New folder").is_ok(), "the first group still fits");
    assert!(s.find("Delete").is_err(), "the last tools fold");
    s.click(glyph("ellipsis").as_str()).expect("the More button");
    assert!(s.find("Delete").is_ok(), "folded tools are in the menu");
    s.click("Delete").unwrap();
    assert!(s.find("Delete").is_err(), "choosing closes the menu");
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Press("delete")]);
}

#[test]
fn kept_tools_never_fold() {
    let mut s = sim(files_toolbar(90.0));
    // Back and Up stay; everything else is in More
    for name in ["arrow-left", "arrow-up", "ellipsis"] {
        assert!(s.find(glyph(name).as_str()).is_ok(), "{name}");
    }
    assert!(s.find("New folder").is_err());
}

// ---------------------------------------------------------------------------
// Icon grid
// ---------------------------------------------------------------------------

const NAMES: [&str; 6] = ["Alpha", "Beta", "Gamma", "Delta", "Epsilon", "Zeta"];

fn grid<'a>() -> Element<'a, Msg> {
    container(
        icon_grid(NAMES.iter().enumerate().map(|(i, n)| grid_tile(*n).icon("folder").accent(true).selected(i == 0)))
            .on_select(Msg::Pick)
            .on_activate(Msg::Open),
    )
    .width(360.0) // three columns of 112px + 4px gaps
    .into()
}

#[test]
fn the_grid_cursor_moves_by_rows_and_reports_picks() {
    let mut s = sim(grid());
    key(&mut s, Named::Tab); // the grid is one stop: its cursor, the selected tile
    key(&mut s, Named::ArrowRight);
    key(&mut s, Named::ArrowDown);
    press_with(&mut s, Named::ArrowLeft, Modifiers::CTRL); // moves the cursor only
    press_with(&mut s, Named::Space, Modifiers::CTRL);
    key(&mut s, Named::Enter);
    let none = Modifiers::empty();
    assert_eq!(
        s.into_messages().collect::<Vec<_>>(),
        vec![Msg::Pick(1, none), Msg::Pick(4, none), Msg::Pick(3, Modifiers::CTRL), Msg::Open(3)]
    );
}

#[test]
fn clicks_pick_and_double_clicks_open() {
    let mut s = sim(grid());
    let gamma = center(&mut s, "Gamma");
    s.point_at(gamma);
    let _ = s.simulate(iced_test::simulator::click());
    let _ = s.simulate(iced_test::simulator::click());
    // Shift held while clicking another tile
    let zeta = center(&mut s, "Zeta");
    s.point_at(zeta);
    let _ = s.simulate([Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::SHIFT))]);
    let _ = s.simulate(iced_test::simulator::click());
    assert_eq!(
        s.into_messages().collect::<Vec<_>>(),
        vec![Msg::Pick(2, Modifiers::empty()), Msg::Open(2), Msg::Pick(5, Modifiers::SHIFT)]
    );
}

// ---------------------------------------------------------------------------
// Drag and drop
// ---------------------------------------------------------------------------

fn files_and_folders<'a>() -> Element<'a, Msg> {
    drag_area(
        column![
            drag_source(button("report.pdf").on_press(Msg::Press("report")), "report")
                .preview("file-text", "report.pdf"),
            drop_target(container(text("Projects")).padding(24.0), "projects"),
            drop_target(container(text("Read-only")).padding(24.0), "locked").accept(false),
        ]
        .spacing(40.0),
    )
    .on_drop(Msg::Drop)
    .into()
}

#[test]
fn sources_drop_onto_targets_that_accept() {
    let mut s = sim(files_and_folders());
    let (file, projects, locked) =
        (center(&mut s, "report.pdf"), center(&mut s, "Projects"), center(&mut s, "Read-only"));
    drag(&mut s, file, projects);
    drag(&mut s, file, locked); // refused: nothing
    // a click is still a click
    s.click("report.pdf").unwrap();
    // Esc cancels a drag in flight
    s.point_at(file);
    let _ = s.simulate([Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))]);
    s.point_at(projects);
    let _ = s.simulate([Event::Mouse(mouse::Event::CursorMoved { position: projects })]);
    key(&mut s, Named::Escape);
    let _ = s.simulate([Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))]);
    assert_eq!(
        s.into_messages().collect::<Vec<_>>(),
        vec![Msg::Drop(Dropped { source: "report", target: "projects", copy: false }), Msg::Press("report")]
    );
}

fn rows<'a>() -> Element<'a, Msg> {
    reorderable(
        ["Alpha", "Beta", "Gamma", "Delta"].into_iter().map(|n| button(n).on_press(Msg::Press(n)).width(200.0).into()),
    )
    .spacing(4.0)
    .on_reorder(Msg::Reorder)
    .into()
}

#[test]
fn rows_reorder_by_dragging() {
    let mut s = sim(rows());
    let alpha = center(&mut s, "Alpha");
    let gamma = s.find("Gamma").unwrap().bounds();
    // below Gamma's middle: Alpha lands third
    drag(&mut s, alpha, Point::new(alpha.x, gamma.y + gamma.height * 0.75));
    // a row dropped where it was: nothing
    let beta = center(&mut s, "Beta");
    drag(&mut s, beta, Point::new(beta.x + 40.0, beta.y + 2.0));
    let delta = center(&mut s, "Delta");
    drag(&mut s, delta, Point::new(delta.x, 0.0));
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Reorder(0, 2), Msg::Reorder(3, 0)]);
}

#[test]
fn rows_reorder_with_alt_and_the_arrows() {
    let mut s = sim(rows());
    key(&mut s, Named::Tab); // Alpha's button
    press_with(&mut s, Named::ArrowDown, Modifiers::ALT);
    // focus moved with the row: the next Alt+Down moves it on
    press_with(&mut s, Named::ArrowDown, Modifiers::ALT);
    press_with(&mut s, Named::ArrowUp, Modifiers::ALT);
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Reorder(0, 1), Msg::Reorder(1, 2), Msg::Reorder(2, 1)]);
}

// ---------------------------------------------------------------------------
// Image states
// ---------------------------------------------------------------------------

#[test]
fn an_image_goes_from_loading_to_ready_or_failed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dawn.png");
    ::image::RgbaImage::from_pixel(32, 20, ::image::Rgba([200, 120, 40, 255])).save(&path).unwrap();
    let missing = ImageSource::file(dir.path().join("gone.png"));
    let src = ImageSource::thumbnail(&path, ewe::widget::ThumbSize::Normal);
    let mut images = Images::new();
    let off = glyph("image-off");

    // asked for: loading (a skeleton, no error glyph)
    assert!(images.begin(&src) && images.begin(&missing));
    assert!(images.get(&src).is_loading());
    let mut s = sim(image(images.get(&src)).square(64.0));
    assert!(s.find(off.as_str()).is_err());
    assert!(s.snapshot(&ewe::theme::current()).is_ok());

    // decoded (what the worker does): ready
    images.update(ImageLoaded { source: src.clone(), result: decode(&src) });
    assert!(images.get(&src).is_ready());
    let mut s = sim(image(images.get(&src)).square(64.0));
    assert!(s.find(off.as_str()).is_err());
    assert!(s.snapshot(&ewe::theme::current()).is_ok());

    // a file that is not there: the error state
    images.update(ImageLoaded { source: missing.clone(), result: decode(&missing) });
    assert!(images.get(&missing).is_failed());
    let mut s = sim(image(images.get(&missing)).square(64.0));
    assert!(s.find(off.as_str()).is_ok(), "the image-off glyph");
}

/// A tab chip as `bounded`'s docs build it: `Fill` on the way down to the
/// label, a marker on each side of it ("<" an icon, ">" the close button).
fn chip_strip(label: &str) -> Element<'_, Msg> {
    let chip =
        ewe::iced::widget::button(row![text("<"), ellipsis(label).width(Length::Fill), text(">")].width(Length::Fill))
            .padding(0)
            .width(Length::Fill)
            .on_press(Msg::Press("chip"));
    row![bounded(chip).min_width(96.0).max_width(200.0), text("after")].into()
}

#[test]
fn bounded_is_as_wide_as_its_content_between_min_and_max() {
    // short: the minimum, the close marker right after the label (as CSS packs it)
    let mut s = sim(chip_strip("ab"));
    let after = s.find("after").unwrap().bounds().x;
    assert!((after - 96.0).abs() < 0.5, "at least 96: {after}");
    let close = s.find(">").unwrap().bounds();
    assert!(close.x + close.width < 48.0, "beside the label, not at the end: {close:?}");
    // in between: as wide as the content, the close marker at its end
    let mut s = sim(chip_strip("a label of some length"));
    let after = s.find("after").unwrap().bounds().x;
    assert!(after > 120.0 && after < 200.0, "its own width: {after}");
    let close = s.find(">").unwrap().bounds();
    assert!((close.x + close.width - after).abs() < 1.0, "{close:?} ends at {after}");
    // long: the maximum; the label truncates and the close marker keeps its room
    let mut s = sim(chip_strip("a label far too long to fit in two hundred pixels of a tab chip"));
    let after = s.find("after").unwrap().bounds().x;
    assert!((after - 200.0).abs() < 0.5, "at most 200: {after}");
    let close = s.find(">").unwrap().bounds();
    assert!(close.width > 1.0 && (close.x + close.width - 200.0).abs() < 1.0, "{close:?}");
    // and it is still the button it wraps
    let at = s.find("<").unwrap().bounds().center();
    let _ = s.click(at);
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Press("chip")]);
}

#[test]
fn bounded_heights_work_the_same_way() {
    let tall = |lines: usize| -> Element<'static, Msg> {
        let col = column((0..lines).map(|i| text(format!("Line {i}")).into()));
        column![bounded(col).min_height(60.0).max_height(120.0), text("below")].into()
    };
    let mut s = sim(tall(1));
    assert!((s.find("below").unwrap().bounds().y - 60.0).abs() < 0.5, "a strut: at least 60");
    let mut s = sim(tall(30));
    assert!((s.find("below").unwrap().bounds().y - 120.0).abs() < 0.5, "at most 120");
}

/// Draws `el` alone in a `w` × `h` frame and reads the pixels back.
fn pixels<'a>(w: u32, h: u32, el: impl Into<Element<'a, Msg>>) -> ::image::RgbaImage {
    let mut s = sim_sized(Size::new(w as f32, h as f32), el);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shot");
    // a missing file is written, not compared
    assert!(s.snapshot(&ewe::theme::current()).unwrap().matches_image(&path).unwrap());
    let png = std::fs::read_dir(dir.path()).unwrap().find_map(|e| e.ok()).expect("written").path();
    ::image::open(png).unwrap().to_rgba8()
}

#[test]
fn a_vector_icon_draws_its_paths_with_the_stroke_and_fill_asked_for() {
    use ewe::icon::vector_icon;
    use ewe::theme::{Text as TextClass, Tone};
    // the folder on Lucide's grid: x 2‥22, y 3‥20; at 48px a unit is 2px
    let folder = |fill: bool| -> Element<'static, Msg> {
        let v = vector_icon("folder").px(48.0).class(TextClass::Accent);
        if fill { v.fill(Tone::Accent, 0.22).into() } else { v.into() }
    };
    let plain = pixels(48, 48, folder(false));
    let filled = pixels(48, 48, folder(true));
    // the simulator draws at its scale factor: logical px → pixels
    let k = plain.width() / 48;
    let at = |img: &::image::RgbaImage, x: f32, y: f32| *img.get_pixel((x * k as f32) as u32, (y * k as f32) as u32);
    let background = at(&plain, 0.5, 0.5);
    // inside: the background, or the 22 % accent wash
    assert_eq!(at(&plain, 24.0, 28.0), background, "no fill unless asked");
    assert_ne!(at(&filled, 24.0, 28.0), background, "filled");
    // the bottom edge (y 20 → 40px) is drawn, 2px thick by the Icon card
    let accent = ewe::theme::color(ewe::theme::tokens().color.accent_text);
    let near = |p: ::image::Rgba<u8>| {
        let [r, g, b, _] = p.0;
        let want = [accent.r, accent.g, accent.b].map(|c| (c * 255.0).round() as i32);
        (r as i32 - want[0]).abs() + (g as i32 - want[1]).abs() + (b as i32 - want[2]).abs() < 40
    };
    assert!(near(at(&plain, 24.0, 40.0)), "the stroke: {:?}", at(&plain, 24.0, 40.0));
    assert!(!near(at(&plain, 24.0, 41.5)), "and not 4px of it, as the font draws at 48px");
}

/// A settings row whose trailing part is wide: "Open ewe Safe" and a chevron.
fn safe_row<'a>(fold: bool) -> Element<'a, Msg> {
    ewe::widget::list([ewe::widget::list_row("Passwords")
        .description("Kept by ewe Safe")
        .tile("lock")
        .trailing(text("Open ewe Safe"))
        .chevron()
        .wrap(true)
        .wrap_trailing(fold)
        .on_press(Msg::Press("safe"))
        .into()])
}

#[test]
fn a_folding_row_drops_its_trailing_part_under_the_text_only_when_it_must() {
    let basis = ewe::widget::list::text_basis();
    // wide: one line, the trailing part at the end, as without folding
    for fold in [false, true] {
        let mut s = sim_sized(Size::new(600.0, 200.0), safe_row(fold));
        let title = s.find("Passwords").unwrap().bounds();
        let open = s.find("Open ewe Safe").unwrap().bounds();
        assert!(open.x > title.x + basis, "beside the text: {open:?}");
        assert!(open.y < title.y + title.height, "on the title's line: {open:?} vs {title:?}");
    }
    // narrow: the text keeps its basis, so the trailing part takes a line of
    // its own under it, at the row's start (under the tile)
    let mut s = sim_sized(Size::new(300.0, 200.0), safe_row(true));
    let title = s.find("Passwords").unwrap().bounds();
    let desc = s.find("Kept by ewe Safe").unwrap().bounds();
    let open = s.find("Open ewe Safe").unwrap().bounds();
    assert!(open.y > desc.y + desc.height, "under the text: {open:?} vs {desc:?}");
    assert!(open.x < title.x, "at the start of the row, not under the text: {open:?}");
    assert!(title.width + 1.0 >= basis.min(300.0 - title.x), "the text takes the line: {title:?}");
    // and the whole row is still the one button
    s.click("Open ewe Safe").unwrap();
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Press("safe")]);
    // not folding, the same width keeps one line (and squeezes the text)
    let mut s = sim_sized(Size::new(300.0, 200.0), safe_row(false));
    let title = s.find("Passwords").unwrap().bounds();
    let open = s.find("Open ewe Safe").unwrap().bounds();
    assert!(open.y < title.y + title.height, "{open:?} vs {title:?}");
}

/// A folding row laid out with no width bound (a horizontal scrollable gives
/// its content an infinite one) keeps one line at its natural width — the
/// text at its basis — instead of a row infinitely wide with its trailing
/// part out at infinity.
#[test]
fn a_folding_row_in_an_unbounded_parent_stays_finite() {
    use ewe::iced::widget::scrollable::{Direction, Scrollbar};
    let basis = ewe::widget::list::text_basis();
    let row: Element<'_, Msg> = ewe::widget::list_row("Passwords")
        .description("Kept by ewe Safe")
        .tile("lock")
        .trailing(text("Open ewe Safe"))
        .chevron()
        .wrap(true)
        .wrap_trailing(true)
        .on_press(Msg::Press("safe"))
        .into();
    let unbounded = ewe::iced::widget::scrollable(row).direction(Direction::Horizontal(Scrollbar::default()));
    let mut s = sim_sized(Size::new(900.0, 200.0), unbounded);
    let title = s.find("Passwords").unwrap().bounds();
    let open = s.find("Open ewe Safe").unwrap().bounds();
    assert!(open.x.is_finite() && open.width.is_finite(), "{open:?}");
    assert!(open.x > title.x, "beside the text: {open:?} vs {title:?}");
    assert!(open.x < title.x + basis + 200.0, "right after the text's basis: {open:?}");
    assert!(open.y < title.y + title.height, "on the title's line: {open:?} vs {title:?}");
}

#[test]
fn a_narrow_page_gives_back_its_sides() {
    use ewe::widget::page;
    let t = ewe::theme::tokens();
    for (narrow, side) in [(false, t.size.space_md + t.size.space_s), (true, t.size.space_md)] {
        let mut s = sim_sized(Size::new(400.0, 300.0), page().title("Overview").narrow(narrow).push(text("Body")));
        let x = s.find("Body").unwrap().bounds().x;
        assert!((x - side).abs() < 0.5, "narrow {narrow}: {x} ≠ {side}");
        assert!(s.find("Overview").is_ok());
    }
    // a narrow page's title wraps rather than ending in an ellipsis
    let long = "Settings and apps on this computer";
    let mut s = sim_sized(Size::new(200.0, 300.0), page().title(long).narrow(true));
    let title = s.find(long).unwrap().bounds();
    assert!(title.height > t.size.line_2xl, "two lines or more: {title:?}");
}

#[test]
fn an_alerts_actions_wrap_when_they_do_not_fit() {
    use ewe::theme::Tone;
    use ewe::widget::inline_alert;
    let alert = || -> Element<'static, Msg> {
        inline_alert(Tone::Danger, "Couldn’t sync Documents")
            .action(button("Try again").on_press(Msg::Press("retry")))
            .action(button("See details").ghost().on_press(Msg::Press("details")))
            .into()
    };
    let mut s = sim_sized(Size::new(600.0, 200.0), alert());
    let (a, b) = (s.find("Try again").unwrap().bounds(), s.find("See details").unwrap().bounds());
    assert!((a.y - b.y).abs() < 0.5 && b.x > a.x, "one line: {a:?} {b:?}");
    let mut s = sim_sized(Size::new(200.0, 300.0), alert());
    let (a, b) = (s.find("Try again").unwrap().bounds(), s.find("See details").unwrap().bounds());
    assert!(b.y > a.y + a.height && (b.x - a.x).abs() < 0.5, "the second under the first: {a:?} {b:?}");
    s.click("See details").unwrap();
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Press("details")]);
}

#[test]
fn an_icon_avatar_takes_the_accent_wash_when_asked() {
    use ewe::widget::avatar;
    let face = |accent: bool| -> Element<'static, Msg> {
        let a = avatar("").icon("user");
        if accent { a.accent().into() } else { a.into() }
    };
    let side = ewe::theme::tokens().size.control_lg as u32;
    let plain = pixels(side, side, face(false));
    let washed = pixels(side, side, face(true));
    let k = plain.width() / side;
    // inside the circle, left of the icon (55 % of the side, centred)
    let at = |img: &::image::RgbaImage| *img.get_pixel(5 * k, side / 2 * k);
    let theme = ewe::theme::current();
    let c = theme.colors();
    let rgb = |c: ewe::theme::Rgba| {
        let c = ewe::theme::color(c);
        [c.r, c.g, c.b].map(|v| (v * 255.0).round() as i32)
    };
    let near = |p: ::image::Rgba<u8>, want: [i32; 3]| {
        let [r, g, b, _] = p.0;
        (r as i32 - want[0]).abs() + (g as i32 - want[1]).abs() + (b as i32 - want[2]).abs() < 6
    };
    assert!(near(at(&plain), rgb(c.surface_hover)), "neutral by default: {:?}", at(&plain));
    assert!(near(at(&washed), rgb(c.accent_subtle)), "the accent wash: {:?}", at(&washed));
}

#[test]
fn a_card_in_a_pane_sits_on_the_overlay_surface() {
    use ewe::widget::card;
    let face = |pane: bool| -> Element<'static, Msg> { card().title("Welcome back").in_pane(pane).into() };
    let (w, h) = (200, 80);
    let raised = pixels(w, h, face(false));
    let overlay = pixels(w, h, face(true));
    let k = raised.width() / w;
    // inside the card, right of its title
    let at = |img: &::image::RgbaImage| *img.get_pixel((w - 20) * k, (h / 2) * k);
    let theme = ewe::theme::current();
    let c = theme.colors();
    let rgb = |c: ewe::theme::Rgba| {
        let c = ewe::theme::color(c);
        [c.r, c.g, c.b].map(|v| (v * 255.0).round() as i32)
    };
    let near = |p: ::image::Rgba<u8>, want: [i32; 3]| {
        let [r, g, b, _] = p.0;
        (r as i32 - want[0]).abs() + (g as i32 - want[1]).abs() + (b as i32 - want[2]).abs() < 6
    };
    assert!(near(at(&raised), rgb(c.surface_raised)), "raised by default: {:?}", at(&raised));
    assert!(near(at(&overlay), rgb(c.surface_overlay)), "in a pane: {:?}", at(&overlay));
}

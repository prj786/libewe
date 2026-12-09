//! The Lucide icons libewe can draw as vector paths ([`super::vector_icon`]):
//! the file kinds a file manager shows big (Files' grid, the FilePicker's).
//!
//! Lucide is ISC-licensed (`assets/fonts/LUCIDE-LICENSE`). These are the
//! path data ewe's web kit (`ewe-apps`, `packages/ui`, `Icon.tsx`) drew ewe
//! Files 0.7 with, copied as they are, on Lucide's 24-unit grid. The film
//! strip is `film` here as in the font: the kit also drew it under the name
//! `video`, which Lucide (and the font) keep for the video camera. Names are
//! the font's, so one name is one picture: the kit's `file-question` is
//! `file-question-mark`, Lucide's current name.
//!
//! `loader-circle` and `refresh-cw` are here for [`super::turning`]: the
//! bar's "working" glyphs turn, and the software renderer cannot rotate a
//! font glyph, so they are drawn as the same paths, at the glyph's size.
//!
//! Add an icon by copying its shapes from Lucide's SVG (one entry per
//! element), keeping the table sorted by name.

use super::vector::Shape::{self, Circle, Path, Rect};

/// (name, shapes), sorted by name.
pub(crate) static TABLE: &[(&str, &[Shape])] = &[
    (
        "app-window",
        &[
            Rect { x: 2.0, y: 4.0, width: 20.0, height: 16.0, rx: 2.0 },
            Path("M10 4v4"),
            Path("M2 8h20"),
            Path("M6 4v4"),
        ],
    ),
    (
        "archive",
        &[
            Rect { x: 2.0, y: 3.0, width: 20.0, height: 5.0, rx: 1.0 },
            Path("M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8"),
            Path("M10 12h4"),
        ],
    ),
    ("code", &[Path("m16 18 6-6-6-6"), Path("m8 6-6 6 6 6")]),
    ("disc", &[Circle { cx: 12.0, cy: 12.0, r: 10.0 }, Circle { cx: 12.0, cy: 12.0, r: 2.0 }]),
    ("file", &[Path("M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"), Path("M14 2v4a2 2 0 0 0 2 2h4")]),
    (
        "file-code",
        &[
            Path(
                "M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z",
            ),
            Path("M14 2v5a1 1 0 0 0 1 1h5"),
            Path("M10 12.5 8 15l2 2.5"),
            Path("m14 12.5 2 2.5-2 2.5"),
        ],
    ),
    (
        "file-question-mark",
        &[
            Path(
                "M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z",
            ),
            Path("M12 17h.01"),
            Path("M9.1 9a3 3 0 0 1 5.82 1c0 2-3 3-3 3"),
        ],
    ),
    (
        "file-spreadsheet",
        &[
            Path(
                "M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z",
            ),
            Path("M14 2v5a1 1 0 0 0 1 1h5"),
            Path("M8 13h2"),
            Path("M14 13h2"),
            Path("M8 17h2"),
            Path("M14 17h2"),
        ],
    ),
    (
        "file-text",
        &[
            Path("M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"),
            Path("M14 2v4a2 2 0 0 0 2 2h4"),
            Path("M10 9H8"),
            Path("M16 13H8"),
            Path("M16 17H8"),
        ],
    ),
    (
        "film",
        &[
            Rect { x: 3.0, y: 3.0, width: 18.0, height: 18.0, rx: 2.0 },
            Path("M7 3v18"),
            Path("M3 7.5h4"),
            Path("M3 12h18"),
            Path("M3 16.5h4"),
            Path("M17 3v18"),
            Path("M17 7.5h4"),
            Path("M17 16.5h4"),
        ],
    ),
    (
        "folder",
        &[Path(
            "M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z",
        )],
    ),
    (
        "folder-open",
        &[Path(
            "m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2",
        )],
    ),
    (
        "image",
        &[
            Rect { x: 3.0, y: 3.0, width: 18.0, height: 18.0, rx: 2.0 },
            Circle { cx: 9.0, cy: 9.0, r: 2.0 },
            Path("m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21"),
        ],
    ),
    ("loader-circle", &[Path("M21 12a9 9 0 1 1-6.219-8.56")]),
    ("music", &[Path("M9 18V5l12-2v13"), Circle { cx: 6.0, cy: 18.0, r: 3.0 }, Circle { cx: 18.0, cy: 16.0, r: 3.0 }]),
    (
        "package",
        &[
            Path(
                "M11 21.73a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73z",
            ),
            Path("M12 22V12"),
            Path("m3.3 7 7.703 4.734a2 2 0 0 0 1.994 0L20.7 7"),
            Path("m7.5 4.27 9 5.15"),
        ],
    ),
    ("presentation", &[Path("M2 3h20"), Path("M21 3v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V3"), Path("m7 21 5-5 5 5")]),
    (
        "refresh-cw",
        &[
            Path("M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"),
            Path("M21 3v5h-5"),
            Path("M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"),
            Path("M8 16H3v5"),
        ],
    ),
    (
        "table",
        &[
            Rect { x: 3.0, y: 3.0, width: 18.0, height: 18.0, rx: 2.0 },
            Path("M3 9h18"),
            Path("M3 15h18"),
            Path("M9 3v18"),
        ],
    ),
    ("terminal", &[Path("M12 19h8"), Path("m4 17 6-6-6-6")]),
    ("type", &[Path("M12 4v16"), Path("M4 7V5a1 1 0 0 1 1-1h14a1 1 0 0 1 1 1v2"), Path("M9 20h6")]),
];

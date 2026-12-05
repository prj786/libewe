# iced_tiny_skia 0.14.1, patched for ewe

The crates.io release of iced's software renderer with one fix: a quad's
**shadow** is part of the damage (`layer.rs`) and is clipped to the damage when
it is drawn (`engine.rs`). Unpatched, every partial redraw painted a shadow
again over the pixels around the damage — toasts, menus and dialogs went darker
frame by frame, and a quad just outside the damage lost its shadow inside it.

Search for `ewe:` to see the changes. libewe's workspace and the apps built on
it patch crates.io with this copy (`[patch.crates-io]`) until iced ships the
fix. Licence: MIT, iced's (`LICENSE`).

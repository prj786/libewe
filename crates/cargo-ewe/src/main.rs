//! `cargo ewe` — start, check and screenshot ewe apps built on libewe.
//!
//! ```text
//! cargo ewe new <app-id> [--name "ewe Foo"] [--shell | --single] [--path LIBEWE] [--dir PARENT]
//! cargo ewe check [--fix] [--no-fmt] [--no-clippy] [--no-test] [--no-lint]
//! cargo ewe shot [--check [DIR]] [--update] [--scheme dark|light|both] [STATE…]
//! cargo ewe lint [PATH…]
//! cargo ewe --version
//! ```
//!
//! - **new** writes a complete app: an `App` with an app shell (a rail and
//!   two pages) or a single window, a settings page that keeps one value in
//!   app state and one in `ewe.conf`, English and Georgian catalogues, a
//!   desktop entry and icon, an Arch `PKGBUILD`, CI, Simulator tests and the
//!   screenshot list. libewe comes from git (github.com/prj786/libewe), or
//!   from a local checkout with `--path`.
//! - **check** runs `cargo fmt --check`, `cargo clippy -D warnings`,
//!   `cargo test` and the token lint, all of them, and says what failed.
//! - **shot** draws the app's view states (`examples/shots.rs`) in Ewe Dark
//!   and Ewe Light into `target/shots`, and checks or updates the golden
//!   hashes in `tests/golden`.
//! - **lint** is the token lint alone: raw colours, raw sizes and raw
//!   durations in app code, where the design system's tokens belong.
//!
//! Like every ewe tool it prints one JSON object and exits 0 (house rule 5);
//! read `ok` to know whether it went well.

use serde_json::{Value, json};

mod check;
mod lint;
mod new;
mod project;

const USAGE: &str = "cargo ewe new <app-id> [--name NAME] [--shell|--single] [--path LIBEWE] [--dir PARENT]\n\
                     cargo ewe check [--fix] [--no-fmt] [--no-clippy] [--no-test] [--no-lint]\n\
                     cargo ewe shot [--check [DIR]] [--update] [--scheme dark|light|both] [STATE…]\n\
                     cargo ewe lint [PATH…]";

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // `cargo ewe x` runs `cargo-ewe ewe x`
    if args.first().map(String::as_str) == Some("ewe") {
        args.remove(0);
    }
    let report = std::panic::catch_unwind(|| run(args)).unwrap_or_else(|e| {
        let why = e
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_else(|| "panic".into());
        json!({"ok": false, "error": why})
    });
    println!("{report}");
}

fn run(args: Vec<String>) -> Value {
    let Some((command, rest)) = args.split_first() else {
        return json!({"ok": false, "error": "say what to do", "usage": USAGE});
    };
    let rest = rest.to_vec();
    match command.as_str() {
        "new" => new::run(rest),
        "check" => check::check(rest),
        "shot" => check::shot(rest),
        "lint" => lint::run(rest),
        "--version" | "-V" | "version" => json!({
            "ok": true,
            "name": "cargo-ewe",
            "version": env!("CARGO_PKG_VERSION"),
            "toolkit": format!("libewe {}", env!("CARGO_PKG_VERSION")),
        }),
        "--help" | "-h" | "help" => json!({"ok": true, "usage": USAGE}),
        other => json!({"ok": false, "error": format!("unknown command {other:?}"), "usage": USAGE}),
    }
}

/// The last `n` lines of a command's output, for a report.
pub(crate) fn tail(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

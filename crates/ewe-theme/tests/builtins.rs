//! Ewe Dark and Ewe Light, as the engine embeds them, are the design system's
//! shipped scheme files (`design/system/assets/Schemes/*.json` in the ewe
//! checkout beside libewe, AGENTS.md), and are data only: palette, accent,
//! variant, semantic — no overrides. ewe's `tests/ewe-theme-test.sh` checked
//! this by exec'ing the Python source; this is the same check on the Rust
//! records. Skipped when `../ewe` is not there.

use std::path::PathBuf;

use ewe_theme::engine::builtin_records;
use ewe_theme::py::{self, Value};

fn schemes_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../ewe/design/system/assets/Schemes");
    dir.is_dir().then_some(dir)
}

#[test]
fn builtins_are_the_shipped_asset_files() {
    let Some(dir) = schemes_dir() else {
        eprintln!("skip: no ../ewe checkout");
        return;
    };
    for rec in builtin_records() {
        let slug = rec["slug"].as_str().unwrap().to_string();
        let text = std::fs::read_to_string(dir.join(format!("{slug}.json"))).unwrap();
        let Value::Dict(asset) = py::loads(&text).unwrap() else { panic!("{slug}.json is not an object") };
        for (k, v) in &asset {
            assert_eq!(Some(v), rec.get(k), "{slug}: {k}");
        }
    }
}

#[test]
fn builtins_are_data_only() {
    let allowed = ["slug", "name", "author", "variant", "builtin", "accent", "semantic", "palette"];
    for rec in builtin_records() {
        assert!(!rec.contains_key("overrides"));
        assert!(rec.keys().all(|k| allowed.contains(&k.as_str())), "{:?}", rec.keys());
    }
}

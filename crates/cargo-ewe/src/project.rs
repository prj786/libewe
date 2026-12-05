//! The app project `cargo ewe` works on, and running cargo in it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

/// The nearest folder with a `Cargo.toml`, from `dir` (or the working
/// directory) upwards.
pub fn root(dir: Option<&str>) -> Result<PathBuf, String> {
    let start = match dir {
        Some(d) => PathBuf::from(d),
        None => std::env::current_dir().map_err(|e| format!("no working directory: {e}"))?,
    };
    let start = start.canonicalize().map_err(|e| format!("{}: {e}", start.display()))?;
    start
        .ancestors()
        .find(|d| d.join("Cargo.toml").is_file())
        .map(Path::to_path_buf)
        .ok_or_else(|| format!("no Cargo.toml in {} or above", start.display()))
}

/// What a command did.
pub struct Ran {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
    pub seconds: f64,
}

/// The cargo that started us (`$CARGO`), else `cargo` on `PATH`.
pub fn cargo_bin() -> String {
    std::env::var("CARGO").unwrap_or_else(|_| "cargo".into())
}

/// Run `cargo <args>` in `root` with extra environment.
pub fn cargo(root: &Path, args: &[&str], env: &[(&str, &str)]) -> Ran {
    let started = Instant::now();
    let mut cmd = Command::new(cargo_bin());
    cmd.args(args).current_dir(root);
    for (k, v) in env {
        cmd.env(k, v);
    }
    match cmd.output() {
        Ok(out) => Ran {
            ok: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            seconds: round(started.elapsed().as_secs_f64()),
        },
        Err(e) => Ran { ok: false, stdout: String::new(), stderr: format!("could not run cargo: {e}"), seconds: 0.0 },
    }
}

/// Seconds to one decimal.
pub fn round(s: f64) -> f64 {
    (s * 10.0).round() / 10.0
}

/// `ICED_TEST_BACKEND` as the caller set it, else the software renderer
/// (screenshots and goldens are made with it).
pub fn backend() -> String {
    std::env::var("ICED_TEST_BACKEND").unwrap_or_else(|_| "tiny-skia".into())
}

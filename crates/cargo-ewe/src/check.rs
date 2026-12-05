//! `cargo ewe check` (fmt, clippy, test, token lint in one) and `cargo ewe
//! shot` (the app's screenshots and goldens).

use serde_json::{Value, json};

use crate::project::{self, Ran};
use crate::{lint, tail};

/// `cargo ewe check [--fix] [--no-fmt] [--no-clippy] [--no-test] [--no-lint] [--dir DIR]`
pub fn check(args: Vec<String>) -> Value {
    let mut fix = false;
    let (mut fmt, mut clippy, mut test, mut tokens) = (true, true, true, true);
    let mut dir = None;
    let mut args = args.into_iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--fix" => fix = true,
            "--no-fmt" => fmt = false,
            "--no-clippy" => clippy = false,
            "--no-test" => test = false,
            "--no-lint" => tokens = false,
            "--dir" => dir = args.next(),
            other => return json!({"ok": false, "error": format!("unknown option {other:?}")}),
        }
    }
    let root = match project::root(dir.as_deref()) {
        Ok(r) => r,
        Err(e) => return json!({"ok": false, "error": e}),
    };

    let mut steps = Vec::new();
    if fmt {
        let ran = if fix {
            project::cargo(&root, &["fmt", "--all"], &[])
        } else {
            project::cargo(&root, &["fmt", "--all", "--check"], &[])
        };
        steps.push(step("fmt", &ran, if fix { "" } else { "run `cargo fmt --all` (or `cargo ewe check --fix`)" }));
    }
    if clippy {
        let ran = project::cargo(&root, &["clippy", "--all-targets", "--quiet", "--", "-D", "warnings"], &[]);
        steps.push(step("clippy", &ran, ""));
    }
    if test {
        let backend = project::backend();
        let ran = project::cargo(&root, &["test", "--quiet"], &[("ICED_TEST_BACKEND", backend.as_str())]);
        let mut s = step("test", &ran, "");
        let (passed, failed) = count_tests(&ran.stdout);
        s["passed"] = json!(passed);
        s["failed"] = json!(failed);
        steps.push(s);
    }
    let mut report = json!({"dir": root.display().to_string()});
    let mut ok = steps.iter().all(|s| s["ok"] == true);
    if tokens {
        let found = lint::scan_paths(&[root.join("src")], &root);
        ok &= found["ok"] == true;
        let mut s = json!({"name": "lint", "ok": found["ok"], "files": found["files"]});
        if found["ok"] != true {
            s["hint"] = json!(
                "use theme tokens (theme::tokens(), ControlSize, IconSize, theme classes) or mark a deliberate exception with `// ewe-lint: allow`"
            );
        }
        steps.push(s);
        report["findings"] = found["findings"].clone();
    }
    report["ok"] = json!(ok);
    report["steps"] = json!(steps);
    report
}

fn step(name: &str, ran: &Ran, hint: &str) -> Value {
    let mut s = json!({"name": name, "ok": ran.ok, "seconds": ran.seconds});
    if !ran.ok {
        let text =
            if ran.stdout.trim().is_empty() { ran.stderr.clone() } else { format!("{}\n{}", ran.stdout, ran.stderr) };
        s["output"] = json!(tail(text.trim(), 60));
        if !hint.is_empty() {
            s["hint"] = json!(hint);
        }
    }
    s
}

/// Sum the `test result: … N passed; M failed` lines.
fn count_tests(stdout: &str) -> (u64, u64) {
    let mut passed = 0;
    let mut failed = 0;
    for line in stdout.lines().filter(|l| l.starts_with("test result:")) {
        for part in line.split([';', '.']) {
            let mut words = part.split_whitespace();
            if let (Some(n), Some(what)) = (words.next(), words.next()) {
                match (n.parse::<u64>(), what) {
                    (Ok(n), "passed") => passed += n,
                    (Ok(n), "failed") => failed += n,
                    _ => {}
                }
            }
        }
    }
    (passed, failed)
}

/// `cargo ewe shot [--dir DIR] [--check [DIR]] [--update] [ewe-shot options…] [STATE…]`:
/// run the app's `examples/shots.rs` and hand back its report.
pub fn shot(args: Vec<String>) -> Value {
    let mut dir = None;
    let mut pass = Vec::new();
    let mut args = args.into_iter().peekable();
    let mut want_default_golden = false;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--dir" => dir = args.next(),
            // `--check` alone means the app's own tests/golden
            "--check" => match args.peek() {
                Some(next)
                    if !next.starts_with("--") && (next.contains('/') || std::path::Path::new(next).is_dir()) =>
                {
                    pass.push(a);
                    pass.extend(args.next());
                }
                _ => want_default_golden = true,
            },
            _ => pass.push(a),
        }
    }
    let root = match project::root(dir.as_deref()) {
        Ok(r) => r,
        Err(e) => return json!({"ok": false, "error": e}),
    };
    if !root.join("examples/shots.rs").is_file() {
        return json!({
            "ok": false,
            "error": format!("{} has no examples/shots.rs: list the app's view states there (see ewe::test::shot)", root.display()),
        });
    }
    if want_default_golden {
        pass.push("--check".into());
        pass.push(root.join("tests/golden").display().to_string());
    }
    // the project's own target/shots, as full paths in the report
    if !pass.iter().any(|a| a == "--out") {
        pass.push("--out".into());
        pass.push(root.join("target/shots").display().to_string());
    }
    let mut cargo_args = vec!["run", "--quiet", "--example", "shots", "--"];
    cargo_args.extend(pass.iter().map(String::as_str));
    let backend = project::backend();
    let ran = project::cargo(&root, &cargo_args, &[("ICED_TEST_BACKEND", backend.as_str())]);
    let last = ran.stdout.lines().rev().find(|l| l.trim_start().starts_with('{'));
    match last.and_then(|l| serde_json::from_str::<Value>(l).ok()) {
        Some(mut report) => {
            report["seconds"] = json!(ran.seconds);
            report
        }
        None => json!({
            "ok": false,
            "error": "the shots example did not run",
            "output": tail(ran.stderr.trim(), 60),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_counts_add_up_over_binaries() {
        let out = "running 3 tests\n...\ntest result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n\
                   test result: FAILED. 4 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out\n";
        assert_eq!(count_tests(out), (7, 2));
        assert_eq!(count_tests(""), (0, 0));
    }
}

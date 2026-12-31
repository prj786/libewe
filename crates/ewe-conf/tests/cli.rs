//! The `ewe-conf` program in a sandbox: HOME and every XDG dir are temp
//! dirs, PATH holds only no-op stand-ins for the hooks, nothing real is
//! touched. The byte-for-byte comparison with the Python tool is
//! `tools/diff-ewe-conf.sh`; ewe's own suites run through
//! `tools/parity-ewe-conf.sh`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Sandbox {
    dir: tempfile::TempDir,
}

impl Sandbox {
    fn new() -> Sandbox {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        for t in ["qs", "hyprctl", "systemctl", "nmcli", "pacman", "notify-send"] {
            let p = bin.join(t);
            std::fs::write(&p, "#!/bin/sh\nexit 0\n").unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::fs::write(dir.path().join("machine-id"), "machine-cli-test-0123\n").unwrap();
        Sandbox { dir }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }

    fn conf(&self) -> PathBuf {
        self.path("cfg/ewe/ewe.conf")
    }

    fn run(&self, args: &[&str]) -> Output {
        let d = self.dir.path();
        Command::new(env!("CARGO_BIN_EXE_ewe-conf"))
            .args(args)
            .env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", d.join("bin").display()))
            .env("HOME", d.join("home"))
            .env("XDG_CONFIG_HOME", d.join("cfg"))
            .env("XDG_STATE_HOME", d.join("state"))
            .env("XDG_RUNTIME_DIR", d.join("run"))
            .env("EWE_CONF_MACHINE_ID_FILE", d.join("machine-id"))
            .env("EWE_CONF_SSH_CONFIG", d.join("ssh-config"))
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let o = self.run(args);
        assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8(o.stdout).unwrap()
    }
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap_or(-1)
}

#[test]
fn set_get_unset_round_trip() {
    let s = Sandbox::new();
    s.ok(&["set", "--no-hooks", "desktop.theme.accent", "#ABC"]);
    assert_eq!(s.ok(&["get", "desktop.theme.accent"]), "#aabbcc\n");
    s.ok(&[
        "set",
        "--no-hooks",
        "plugins.settings.\"ewe.passwords\"",
        r#"{"provider": "1password", "press_enter": true}"#,
    ]);
    assert_eq!(s.ok(&["get", "plugins.settings.'ewe.passwords'.press_enter"]), "true\n");
    assert_eq!(
        s.ok(&["get", "plugins.settings.\"ewe.passwords\""]),
        "{\"provider\": \"1password\", \"press_enter\": true}\n"
    );
    // a value that is not JSON is a string; a float prints the way Python prints it
    s.ok(&["set", "--no-hooks", "brook.points", "1e16"]);
    assert_eq!(s.ok(&["get", "brook.points"]), "1e+16\n");
    s.ok(&["unset", "--no-hooks", "brook.points"]);
    let o = s.run(&["get", "brook.points"]);
    assert_eq!(code(&o), 1);
    assert_eq!(String::from_utf8_lossy(&o.stderr), "{\"error\": \"no-key\", \"key\": \"brook.points\"}\n");
    // defaults the tool answers while unset
    assert_eq!(s.ok(&["get", "desktop.bar.layout"]), "split\n");
    assert_eq!(
        s.ok(&["get", "desktop.power.saver"]),
        "{\"enabled\": true, \"lock\": false, \"lockAfterMin\": 5, \"min\": 5, \"style\": \"clock\"}\n"
    );
    let o = s.run(&["get", "apps.installed"]);
    assert_eq!(String::from_utf8_lossy(&o.stderr), "{\"error\": \"no-manifest\", \"key\": \"apps.installed\"}\n");
}

#[test]
fn refusals_answer_and_change_nothing() {
    let s = Sandbox::new();
    s.ok(&["set", "--no-hooks", "desktop.layout.gaps_in", "7"]);
    let before = std::fs::read(s.conf()).unwrap();
    for (args, word) in [
        (vec!["set", "plugins..settings", "1"], "bad-key"),
        (vec!["set", "--no-hooks", "desktop.theme.corner", "huge"], "bad-value"),
        (vec!["set", "--no-hooks", "apps.startup", "null"], "bad-value"),
        (vec!["set", "--no-hooks", "apps.startup", r#""\ud83d""#], "bad-value"),
        (vec!["absorb", "--no-hooks", "user-theme", r#"{"accent": null}"#], "bad-value"),
    ] {
        let o = s.run(&args);
        assert_eq!(code(&o), 1, "{args:?}");
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(err.starts_with(&format!("{{\"error\": \"{word}\"")), "{args:?}: {err}");
    }
    assert_eq!(std::fs::read(s.conf()).unwrap(), before);
    let o = s.run(&["set", "--no-hooks", "desktop.theme.corner", "huge"]);
    assert_eq!(
        String::from_utf8_lossy(&o.stderr),
        "{\"error\": \"bad-value\", \"key\": \"desktop.theme.corner\", \"message\": \"desktop.theme.corner must be one of none, small, medium, large, round\"}\n"
    );
    // usage
    assert_eq!(code(&s.run(&["frobnicate"])), 2);
    assert_eq!(code(&s.run(&["get"])), 2);
}

/// A command from the account: held, asked about once in a process of its own,
/// and running after the notification's Allow.
#[test]
fn a_command_from_the_account_waits_for_a_yes() {
    let s = Sandbox::new();
    let log = s.path("notes");
    let answer = |word: &str| {
        let sh = format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\necho {word}\n", log.display());
        std::fs::write(s.path("bin/notify-send"), sh).unwrap();
    };
    let asked = || std::fs::read_to_string(&log).unwrap_or_default();
    let until = |what: &str, done: &dyn Fn() -> bool| {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !done() {
            assert!(std::time::Instant::now() < end, "never: {what}; asked: {}", asked());
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };
    let shown = || std::fs::read_to_string(s.path("cfg/quickshell/startup-apps.json")).unwrap();
    let here = std::cell::RefCell::new(vec!["mine"]);
    let bring = |execs: &[&'static str]| {
        here.borrow_mut().extend(execs);
        let one = |e: &&str| format!("[[apps.startup]]\nname = \"New\"\nexec = \"{e}\"\n");
        std::fs::write(s.conf(), here.borrow().iter().map(one).collect::<String>()).unwrap();
        s.ok(&["apply", "--no-hooks"]);
    };
    s.ok(&["set", "--no-hooks", "apps.startup", r#"[{"name": "Mine", "exec": "mine"}]"#]);
    assert_eq!(s.ok(&["held"]), "{\"ok\": true, \"held\": []}\n");

    answer("no");
    bring(&["ewe-test-one --now"]);
    assert_eq!(
        s.ok(&["held"]),
        "{\"ok\": true, \"held\": [{\"kind\": \"startup\", \"name\": \"New\", \"command\": \"ewe-test-one --now\"}]}\n"
    );
    until("the question", &|| asked().contains("It runs: ewe-test-one --now"));
    assert!(asked().contains("--action=allow=Allow --action=no=Keep off Start “New” when you sign in?"), "{}", asked());
    // told once; Keep off keeps it off
    s.ok(&["apply", "--no-hooks"]);
    assert!(s.ok(&["held"]).contains("ewe-test-one") && shown().contains("\"held\": true"));
    assert_eq!(asked().lines().count(), 1, "{}", asked());

    answer("allow");
    bring(&["ewe-test-two"]);
    until("the yes", &|| s.ok(&["held"]) == "{\"ok\": true, \"held\": []}\n" && !shown().contains("held"));

    // more than three make one notification; the yes by hand
    std::fs::remove_file(&log).unwrap();
    bring(&["four", "five", "six", "seven"]);
    until("the summary", &|| asked().contains("4 commands came from another computer"));
    assert_eq!(asked().lines().count(), 1, "{}", asked());
    assert!(s.ok(&["allow"]).starts_with("{\"ok\": false, \"error\": \"usage\""));
    assert_eq!(
        s.ok(&["allow", "six"]),
        "{\"ok\": true, \"allowed\": [{\"kind\": \"startup\", \"command\": \"six\"}]}\n"
    );
    s.ok(&["allow", "--all"]);
    assert_eq!(s.ok(&["held"]), "{\"ok\": true, \"held\": []}\n");
}

#[test]
fn a_hand_made_file_keeps_its_order_and_reads_back() {
    let s = Sandbox::new();
    std::fs::create_dir_all(s.path("cfg/ewe")).unwrap();
    std::fs::write(
        s.conf(),
        "# mine\nzz = 1\n[[apps.startup]]\nname = \"x\"\nexec = \"y\"\n[plugins.settings.\"ewe.dock\"]\nautohide = true\n[apps]\npinned = [\"a\"]\n[handmade]\nnote = \"🐑\"\n",
    )
    .unwrap();
    s.ok(&["set", "--no-hooks", "desktop.layout.gaps_in", "7"]);
    let text = std::fs::read_to_string(s.conf()).unwrap();
    // the header, then schema/desktop/apps/plugins/… in the file's own order after them
    // the Python tool's bytes for this file (0.56): root scalars first, then
    // the tables in their order, each section's note above it
    let want = "# ewe.conf — the machine as one file (RFC-001).
# Owned by `ewe-conf`; edit by hand if you like, but every Settings change
# rewrites it wholesale and comments do not survive. `ewe-conf apply` turns
# this document into the runtime files Hyprland and the shell read.

schema = 1
zz = 1

# gaps/border/corner radius — user.lua is generated from these + theme
[desktop.layout]
gaps_in = 7

# pins, startup entries, places, and Komble's installed manifest
[apps]
startup = [{name = \"x\", exec = \"y\"}]
pinned = [\"a\"]

[plugins.settings]
\"ewe.dock\" = {autohide = true}

[handmade]
note = \"\\U0001F411\"
";
    assert_eq!(text, want);
    assert_eq!(s.ok(&["get", "handmade.note"]), "🐑\n");
}

#[test]
fn apply_writes_the_generated_files() {
    let s = Sandbox::new();
    s.ok(&["set", "--no-hooks", "desktop.keybinds", r#"[{"combo": "SUPER + T", "exec": "kitty"}]"#]);
    s.ok(&["set", "--no-hooks", "desktop.window_rules", r#"[{"class": "steam", "workspace": 4}]"#]);
    s.ok(&["set", "--no-hooks", "desktop.layout.mode", "scrolling"]);
    let read = |p: &str| std::fs::read_to_string(s.path(p)).unwrap();
    assert!(
        read("cfg/hypr/generated/keybinds.lua")
            .ends_with("hl.bind(\"SUPER + T\", (ewe_launch or hl.dsp.exec_cmd)(\"kitty\"))\n\n")
    );
    assert!(read("cfg/hypr/generated/windowrules.lua").contains("    tag   = \"+ewe-ws-4\",\n"));
    let user = read("cfg/hypr/generated/user.lua");
    assert!(user.contains("hl.config({ general = { layout = \"scrolling\" } })\n"), "{user}");
    assert!(user.contains("column_width = 0.5,"), "{user}");
    assert!(user.contains("active_border = \"rgba(eeb407ff)\""), "{user}");
    // a store-only table regenerates nothing
    let gen_dir = s.path("cfg/hypr/generated");
    let before: Vec<_> = std::fs::read_dir(&gen_dir).unwrap().map(|e| e.unwrap().file_name()).collect();
    std::fs::remove_dir_all(s.path("cfg/quickshell")).ok();
    s.ok(&["set", "--no-hooks", "apps.komble.notify_updates", "true"]);
    assert!(!Path::new(&s.path("cfg/quickshell")).exists());
    let after: Vec<_> = std::fs::read_dir(&gen_dir).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(before.len(), after.len());
}

#[test]
fn the_schema_verb_prints_a_json_schema() {
    let s = Sandbox::new();
    let out = s.ok(&["schema"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["$schema"], "https://json-schema.org/draft/2020-12/schema");
    let theme = &v["properties"]["desktop"]["properties"]["theme"];
    assert_eq!(theme["x-ewe-domain"], "theme");
    assert_eq!(theme["properties"]["accent"]["default"], "#eeb407");
    assert_eq!(theme["properties"]["bar_opacity"]["maximum"], 100);
    assert_eq!(v["properties"]["sync"]["properties"]["enabled"]["x-ewe-local"], true);
    assert_eq!(v["properties"]["apps"]["properties"]["pinned"]["x-ewe-list-key"], "item");
    // documented choices `set` does not enforce are examples, never an enum
    assert!(v["properties"]["desktop"]["properties"]["layout"]["properties"]["mode"].get("enum").is_none());
}

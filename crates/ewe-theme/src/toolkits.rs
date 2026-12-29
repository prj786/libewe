//! `ewe-theme toolkits` — every toolkit ewe does not draw, from the tokens.
//!
//! The port of ewe's `colorscheme.sh` (and the two scripts it calls,
//! `helium-theme.sh` and `fcitx5-theme.sh`), held byte-identical to them:
//! the same files with the same bytes, and the same external commands, in
//! the same order, with the same arguments.
//!
//! ```text
//! ewe-theme toolkits [MODE] [ACCENT] [--tokens FILE] [--only fcitx5]
//! ```
//!
//! - `MODE` is accepted and ignored, as `colorscheme.sh <mode> [accent]`
//!   does: light or dark comes from the scheme's `variant`.
//! - `ACCENT` is the accent hex (anything around it is dropped); none =
//!   ewellow, as the script.
//! - The tokens come from the engine (ewe.conf, `--conf` honoured): the
//!   same text `ewe-theme build` writes, so nothing has to be built first.
//!   `--tokens FILE` reads a token file instead, exactly as the scripts read
//!   `theme-tokens.json` (a missing file or role takes the script's fallback).
//! - `--only fcitx5` is `fcitx5-theme.sh` on its own (what `ewe-ime` runs).
//!
//! Writes GTK 3/4 (`settings.ini`, `gtk.css`), qt6ct/qt5ct, `kdeglobals`,
//! kitty (`flock.conf`), zathura, Zed, asyar (when its data dir exists),
//! mpv and uosc, `~/.icons/default` (the cursor), Helium (when installed)
//! and fcitx5 (when installed). Runs `pkill -USR1 kitty`, `gsettings`,
//! `hyprctl setcursor` + the session env push (inside Hyprland), the KDE
//! `dbus-send`, `hyprctl eval` (group theme), `ewe-conf get` + `pgrep`
//! (Helium) and `fcitx5-remote` + `busctl` (fcitx5). Hyprland's `colors.lua`
//! is not written: it is a dotfile that reads `theme-tokens.json` itself.
//!
//! Prints one JSON object (`{"ok": true, "written": [...], "ran": [...]}`)
//! and exits 0.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::artefacts::gen_json;
use crate::cli::{Env, Exit, cfg_dir, home};
use crate::engine::{read_conf_checked, tokens};
use crate::py::{self, Dict, Value};
use crate::{dict, paths};

/// The text of a token file, or none (every lookup takes its fallback).
struct Tok {
    text: Option<String>,
}

impl Tok {
    fn lines(&self) -> impl Iterator<Item = &str> {
        self.text.as_deref().unwrap_or("").split('\n')
    }

    /// `sed -n 's/.*"ROLE": *"#\([0-9a-fA-F]*\)".*/\1/p' | head -n1`, then
    /// 8 digits drop their alpha, 6 stay, anything else is the fallback.
    fn tok(&self, role: &str, fallback: &str) -> String {
        let v = self.lines().find_map(|l| last_match(l, role, quoted_hex)).unwrap_or_default();
        match v.len() {
            8 => v[2..].to_string(),
            6 => v,
            _ => fallback.to_string(),
        }
    }

    /// `tok` as `r,g,b` (kdeglobals' spelling).
    fn tokrgb(&self, role: &str, fallback: &str) -> String {
        let (r, g, b) = rgb(&self.tok(role, fallback));
        format!("{r},{g},{b}")
    }

    /// `sed -n 's/.*"KEY": *\([0-9][0-9]*\).*/\1/p' | head -n1`, else the fallback.
    fn num(&self, key: &str, fallback: &str) -> String {
        self.lines().find_map(|l| last_match(l, key, digits)).unwrap_or_else(|| fallback.to_string())
    }

    /// `sed -n 's/.*"variant": *"\([a-z]*\)".*/\1/p' | head -n1`.
    fn variant(&self) -> String {
        self.lines().find_map(|l| last_match(l, "variant", quoted_lower)).unwrap_or_default()
    }

    /// `sed -n '/"sans": *\[/{n;s/.*"\([^"]*\)".*/\1/p;q}'`.
    fn sans_family(&self) -> String {
        let Some(text) = self.text.as_deref() else { return String::new() };
        let lines: Vec<&str> = text.split('\n').collect();
        // sed's lines: a final "\n" does not make one more
        let n = if text.ends_with('\n') { lines.len() - 1 } else { lines.len() };
        for i in 0..n {
            if opens_list(lines[i], "sans") {
                if i + 1 >= n {
                    return String::new();
                }
                let next = lines[i + 1];
                let q: Vec<usize> = next.match_indices('"').map(|(j, _)| j).collect();
                if q.len() >= 2 {
                    return next[q[q.len() - 2] + 1..q[q.len() - 1]].to_string();
                }
                return String::new();
            }
        }
        String::new()
    }
}

/// The last place on `line` where `"KEY":` + spaces is followed by what
/// `value` accepts — sed's greedy `.*` before the key.
fn last_match(line: &str, key: &str, value: impl Fn(&str) -> Option<String>) -> Option<String> {
    let pat = format!("\"{key}\":");
    let starts: Vec<usize> = line.match_indices(&pat).map(|(i, _)| i).collect();
    for &i in starts.iter().rev() {
        if let Some(v) = value(line[i + pat.len()..].trim_start_matches(' ')) {
            return Some(v);
        }
    }
    None
}

fn quoted_hex(rest: &str) -> Option<String> {
    let r = rest.strip_prefix("\"#")?;
    let end = r.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(r.len());
    r[end..].starts_with('"').then(|| r[..end].to_string())
}

fn quoted_lower(rest: &str) -> Option<String> {
    let r = rest.strip_prefix('"')?;
    let end = r.find(|c: char| !c.is_ascii_lowercase()).unwrap_or(r.len());
    r[end..].starts_with('"').then(|| r[..end].to_string())
}

fn digits(rest: &str) -> Option<String> {
    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    (end > 0).then(|| rest[..end].to_string())
}

fn opens_list(line: &str, key: &str) -> bool {
    let pat = format!("\"{key}\":");
    line.match_indices(&pat).any(|(i, _)| line[i + pat.len()..].trim_start_matches(' ').starts_with('['))
}

fn rgb(h: &str) -> (i64, i64, i64) {
    let p = |i: usize| h.get(i..i + 2).and_then(|s| i64::from_str_radix(s, 16).ok()).unwrap_or(0);
    (p(0), p(2), p(4))
}

/// The files written and the commands run, in order.
#[derive(Default)]
struct Run {
    written: Vec<String>,
    ran: Vec<Vec<String>>,
}

impl Run {
    fn write(&mut self, path: &str, text: &str) {
        if let Some(d) = Path::new(path).parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if std::fs::write(path, text).is_ok() {
            self.written.push(path.to_string());
        }
    }

    /// Run a command found on PATH, its output discarded; its exit status.
    fn exec(&mut self, args: &[&str]) -> Option<i32> {
        let exe = paths::which(args[0])?;
        self.ran.push(args.iter().map(|s| s.to_string()).collect());
        Command::new(exe)
            .args(&args[1..])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .ok()
            .and_then(|s| s.code())
    }

    /// Run a program and keep its stdout (trailing newlines dropped, as `$(…)`).
    fn capture(&mut self, exe: &str, args: &[&str]) -> String {
        self.ran.push(std::iter::once(exe).chain(args.iter().copied()).map(str::to_string).collect());
        match Command::new(exe).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output() {
            Ok(o) => String::from_utf8_lossy(&o.stdout).trim_end_matches('\n').to_string(),
            Err(_) => String::new(),
        }
    }
}

fn data_home() -> String {
    match std::env::var("XDG_DATA_HOME") {
        Ok(v) if !v.is_empty() => v,
        _ => format!("{}/.local/share", home()),
    }
}

fn state_home() -> String {
    match std::env::var("XDG_STATE_HOME") {
        Ok(v) if !v.is_empty() => v,
        _ => format!("{}/.local/state", home()),
    }
}

fn env_or(k: &str, d: &str) -> String {
    match std::env::var(k) {
        Ok(v) if !v.is_empty() => v,
        _ => d.to_string(),
    }
}

/// The icons: Papirus in the scheme's own colours. ewe's `ewe-icons` (beside
/// the scripts, else on PATH) writes them once per scheme + accent as the icon
/// theme `Ewe-<hash>` and prints that name — a new NAME each time, which is what
/// makes running GTK and Qt apps look again. `None` without it, or without
/// papirus-icon-theme: the stock Papirus stands.
fn painted_icons(env: &Env, run: &mut Run) -> Option<String> {
    let beside = format!("{}/bin/ewe-icons", env.here);
    let tool = if is_program(&beside) { beside } else { paths::which("ewe-icons")? };
    let out = run.capture(&tool, &["build"]);
    out.lines().find_map(|l| last_match(l, "theme", quoted_ewe_theme))
}

/// `[ -x FILE ]`, for a file.
fn is_program(path: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// `"Ewe-<hex>"` at the start of `rest`, without its quotes.
fn quoted_ewe_theme(rest: &str) -> Option<String> {
    let r = rest.strip_prefix('"')?;
    let hash = r.strip_prefix("Ewe-")?;
    let end = hash.find(|c: char| !matches!(c, '0'..='9' | 'a'..='f')).unwrap_or(hash.len());
    hash[end..].starts_with('"').then(|| r[.."Ewe-".len() + end].to_string())
}

/// The `toolkits` verb.
pub fn cmd_toolkits(env: &Env, conf: Option<&str>, rest: &[String]) -> Result<Exit, Exit> {
    let mut positionals: Vec<&str> = Vec::new();
    let mut tokens_file: Option<String> = None;
    let mut only: Option<String> = None;
    let mut i = 0;
    while i < rest.len() {
        let a = rest[i].as_str();
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v.to_string())),
            _ => (a, None),
        };
        match name {
            "--tokens" | "--only" => {
                let v = match inline {
                    Some(v) => v,
                    None => {
                        i += 1;
                        match rest.get(i) {
                            Some(v) => v.clone(),
                            None => {
                                eprintln!("{} toolkits: error: argument {name}: expected one argument", env.prog);
                                return Err(Exit(2));
                            }
                        }
                    }
                };
                if name == "--tokens" {
                    tokens_file = Some(v);
                } else {
                    only = Some(v);
                }
            }
            "-h" | "--help" => {
                println!("usage: {} toolkits [MODE] [ACCENT] [--tokens FILE] [--only fcitx5]", env.prog);
                return Ok(Exit(0));
            }
            _ if a.starts_with("--") => {
                eprintln!("{}: error: unrecognized arguments: {a}", env.prog);
                return Err(Exit(2));
            }
            _ => positionals.push(a),
        }
        i += 1;
    }
    let cfg = cfg_dir();
    let tok = match &tokens_file {
        Some(f) => Tok { text: std::fs::read(f).ok().map(|b| String::from_utf8_lossy(&b).into_owned()) },
        None => {
            let path = match conf {
                Some(c) if !c.is_empty() => c.to_string(),
                _ => env.ewe_conf(),
            };
            let (c, _) = read_conf_checked(&path).map_err(crate::cli::crash)?;
            Tok { text: Some(gen_json(&tokens(&c))) }
        }
    };
    let scripts = format!("{}/dotfiles/quickshell/scripts", env.here);
    let mut run = Run::default();
    match only.as_deref() {
        Some("fcitx5") => fcitx5(&tok, &cfg, &mut run),
        Some(other) => {
            eprintln!("{} toolkits: error: --only takes fcitx5 (not {other})", env.prog);
            return Err(Exit(2));
        }
        None => colorscheme(env, &tok, &cfg, &scripts, positionals.get(1).copied(), &mut run),
    }
    let ran: Vec<Value> =
        run.ran.iter().map(|c| Value::List(c.iter().map(|s| Value::from(s.as_str())).collect())).collect();
    let written: Vec<Value> = run.written.iter().map(|s| Value::from(s.as_str())).collect();
    println!("{}", py::dumps(&Value::Dict(dict! {"ok" => true, "written" => written, "ran" => ran})));
    Ok(Exit(0))
}

#[allow(clippy::too_many_lines)]
fn colorscheme(env: &Env, tok: &Tok, cfg: &str, scripts: &str, accent: Option<&str>, run: &mut Run) {
    let acc: String =
        accent.unwrap_or("").chars().filter(char::is_ascii_hexdigit).collect::<String>().to_ascii_lowercase();
    let acc = if acc.len() >= 6 { acc[acc.len() - 6..].to_string() } else { "eeb407".to_string() };
    let (ar, ag, ab) = rgb(&acc);
    let mut cursor = "Mocu-White-Right";
    let mut cursor_size = "24".to_string();
    let mut gtk_theme = "adw-gtk3-dark";
    let mut prefer_dark = "1";
    let mut cs = "prefer-dark";
    let mut icons = "Papirus-Dark".to_string();

    let s_bg = tok.tok("surface-base", "0b0a08");
    let s_panel = tok.tok("surface-raised", "151411");
    let s_elev = tok.tok("surface-raised", "151411");
    let s_stroke = tok.tok("border-subtle", "2c2a26");
    let s_hover = tok.tok("surface-hover", "2c2a26");
    let s_frame = tok.tok("surface-overlay", "201e1a");
    let s_fg = tok.tok("text-primary", "faf9f6");
    let s_fg_dim = tok.tok("text-muted", "a8a49d");
    let s_fg_inv = tok.tok("on-accent", "020202");
    let (s_bg_r, s_bg_g, s_bg_b) = rgb(&s_bg);
    let light = tok.variant() == "light";
    let mut zed_appearance = "dark";
    let mut z_dim = "636366".to_string();
    let mut s_fg2 = "aeaeb2".to_string();
    let mut s_danger = "ff453a".to_string();
    let mut s_warn = "ff9f0a".to_string();
    let mut s_ok = "30d158".to_string();
    if light {
        gtk_theme = "adw-gtk3";
        prefer_dark = "0";
        cs = "prefer-light";
        icons = "Papirus-Light".to_string();
        cursor = "Mocu-Black-Right";
        zed_appearance = "light";
        z_dim = tok.tok("text-disabled", "a8a49d");
        s_fg2 = tok.tok("text-secondary", "423f3a");
        s_danger = tok.tok("danger", "a04038");
        s_warn = tok.tok("warning", "964d09");
        s_ok = tok.tok("success", "047554");
    }
    if let Some(painted) = painted_icons(env, run) {
        icons = painted;
    }
    // the pointer: [desktop.cursor], carried here by user-theme.json
    let ut = Tok {
        text: std::fs::read(format!("{cfg}/quickshell/user-theme.json"))
            .ok()
            .map(|b| String::from_utf8_lossy(&b).into_owned()),
    };
    let cs_size = ut.lines().find_map(|l| last_match(l, "cursorSize", digits)).unwrap_or_default();
    if ["24", "36", "48", "60", "72", "96"].contains(&cs_size.as_str()) {
        cursor_size = cs_size;
    }
    match ut.lines().find_map(|l| last_match(l, "cursorColor", quoted_lower)).as_deref() {
        Some("white") => cursor = "Mocu-White-Right",
        Some("black") => cursor = "Mocu-Black-Right",
        _ => {}
    }
    let sch_base00 = tok.tok("base00", "");
    let (s_pn_r, s_pn_g, s_pn_b) = rgb(&s_panel);
    let (s_hv_r, s_hv_g, s_hv_b) = rgb(&s_hover);
    let home = home();

    // ── universal cursor: ~/.icons/default ──
    run.write(
        &format!("{home}/.icons/default/index.theme"),
        &format!("[Icon Theme]\nName=Default\nComment=Default cursor theme\nInherits={cursor}\n"),
    );

    // ── GTK3 / GTK4 settings.ini ──
    for v in ["3.0", "4.0"] {
        run.write(
            &format!("{cfg}/gtk-{v}/settings.ini"),
            &format!(
                "[Settings]\ngtk-theme-name={gtk_theme}\ngtk-icon-theme-name={icons}\ngtk-font-name=Geist 11\n\
                 gtk-application-prefer-dark-theme={prefer_dark}\ngtk-cursor-theme-name={cursor}\n\
                 gtk-cursor-theme-size={cursor_size}\ngtk-decoration-layout=:\n"
            ),
        );
    }

    // ── GTK accent + surfaces ──
    let acc_fg =
        if (ar * 299 + ag * 587 + ab * 114) / 1000 > 140 { s_fg_inv.clone() } else { tok.tok("neutral-0", "fefdfc") };
    let bs_css = format!(
        "\n/* ewe surfaces \u{2014} the derived ramp, managed by colorscheme.sh */\n\
         @define-color window_bg_color #{s_bg};\n\
         @define-color headerbar_bg_color #{s_bg};\n\
         @define-color headerbar_backdrop_color #{s_bg};\n\
         @define-color view_bg_color #{s_panel};\n\
         @define-color sidebar_bg_color #{s_frame};\n\
         @define-color sidebar_backdrop_color #{s_frame};\n\
         @define-color secondary_sidebar_bg_color #{s_frame};\n\
         @define-color secondary_sidebar_backdrop_color #{s_frame};\n\
         @define-color card_bg_color #{s_elev};\n\
         @define-color dialog_bg_color #{s_panel};\n\
         @define-color popover_bg_color #{s_panel};\n\
         @define-color thumbnail_bg_color #{s_elev};"
    );
    for v in ["3.0", "4.0"] {
        run.write(
            &format!("{cfg}/gtk-{v}/gtk.css"),
            &format!(
                "/* ewe accent \u{2014} managed by colorscheme.sh; edits here are overwritten */\n\
                 @define-color accent_color #{acc};\n\
                 @define-color accent_bg_color #{acc};\n\
                 @define-color accent_fg_color #{acc_fg};{bs_css}\n"
            ),
        );
    }

    // ── kitty ──
    let sel = format!(
        "{:02x}{:02x}{:02x}",
        (ar * 35 + s_bg_r * 65) / 100,
        (ag * 35 + s_bg_g * 65) / 100,
        (ab * 35 + s_bg_b * 65) / 100
    );
    let mut kitty = format!(
        "# GENERATED by colorscheme.sh \u{2014} style + accent colours (edits are overwritten)\n\
         background            #{s_bg}\n\
         cursor                #{acc}\n\
         cursor_text_color     #{s_bg}\n\
         url_color             #{acc}\n\
         selection_background  #{sel}\n\
         active_tab_background   #{acc}\n\
         active_tab_foreground   #{acc_fg}\n\
         inactive_tab_background #{s_panel}\n\
         active_border_color     #{acc}\n"
    );
    if !sch_base00.is_empty() {
        let b = |r: &str, f: &str| tok.tok(r, f);
        kitty.push_str(&format!(
            "foreground            #{}\ncolor0  #{}\ncolor1  #{}\ncolor2  #{}\ncolor3  #{}\ncolor4  #{}\ncolor5  #{}\n\
             color6  #{}\ncolor7  #{}\ncolor8  #{}\ncolor9  #{}\ncolor10 #{}\ncolor11 #{}\ncolor12 #{}\ncolor13 #{}\n\
             color14 #{}\ncolor15 #{}\n",
            b("base05", &s_fg),
            b("base00", &s_bg),
            b("base08", "f1707b"),
            b("base0B", "54b054"),
            b("base0A", "fdea3d"),
            b("base0D", &acc),
            b("base0E", "b38aff"),
            b("base0C", "9ea2a6"),
            b("base05", "d6d6d6"),
            b("base03", "5b5c5f"),
            b("base12", &b("base08", "f1707b")),
            b("base14", &b("base0B", "54b054")),
            b("base13", &b("base0A", "fdea3d")),
            b("base16", &b("base0D", &acc)),
            b("base17", &b("base0E", "b38aff")),
            b("base15", &b("base0C", "9ea2a6")),
            b("base07", "fefdfc"),
        ));
    }
    run.write(&format!("{cfg}/kitty/flock.conf"), &kitty);
    run.exec(&["pkill", "-USR1", "-x", "kitty"]);

    // ── zathura ──
    run.write(
        &format!("{cfg}/zathura/flock-colors"),
        &format!(
            "# GENERATED by colorscheme.sh \u{2014} style palette (edits are overwritten)\n\
             set default-bg              \"#{s_bg}\"\n\
             set default-fg              \"#{s_fg}\"\n\
             set statusbar-bg            \"#{s_panel}\"\n\
             set statusbar-fg            \"#{s_fg2}\"\n\
             set inputbar-bg             \"#{s_panel}\"\n\
             set inputbar-fg             \"#{s_fg}\"\n\
             set completion-bg           \"#{s_elev}\"\n\
             set completion-fg           \"#{s_fg}\"\n\
             set completion-group-bg     \"#{s_panel}\"\n\
             set completion-group-fg     \"#{s_fg_dim}\"\n\
             set completion-highlight-bg \"#{acc}\"\n\
             set completion-highlight-fg \"#{acc_fg}\"\n\
             set index-bg                \"#{s_bg}\"\n\
             set index-fg                \"#{s_fg}\"\n\
             set index-active-bg         \"#{acc}\"\n\
             set index-active-fg         \"#{acc_fg}\"\n\
             set highlight-color         \"rgba({ar},{ag},{ab},0.35)\"\n\
             set highlight-active-color  \"rgba({ar},{ag},{ab},0.55)\"\n\
             set notification-bg         \"#{s_panel}\"\n\
             set notification-fg         \"#{s_fg}\"\n\
             set notification-error-bg   \"#{s_panel}\"\n\
             set notification-error-fg   \"#{s_danger}\"\n\
             set notification-warning-bg \"#{s_panel}\"\n\
             set notification-warning-fg \"#{s_warn}\"\n\
             set recolor-lightcolor      \"#{s_bg}\"\n\
             set recolor-darkcolor       \"#{s_fg}\"\n"
        ),
    );

    // ── Zed ──
    let (mut z_kw, mut z_str, mut z_fn, mut z_type, mut z_num) =
        ("fb4934".to_string(), "b8bb26".to_string(), "83a598".to_string(), "fabd2f".to_string(), "d3869b".to_string());
    let (mut z_const, mut z_op, mut z_prop) = ("fe8019".to_string(), "d5c4a1".to_string(), "8ec07c".to_string());
    let (mut z_err, mut z_warn, mut z_info) = ("fb4934".to_string(), "fabd2f".to_string(), "83a598".to_string());
    if light {
        z_kw = tok.tok("base0E", "814a8d");
        z_str = tok.tok("base0B", "047554");
        z_fn = tok.tok("base0D", "026a9d");
        z_type = tok.tok("base13", "7f3f02");
        z_num = tok.tok("base09", "964d09");
        z_const = tok.tok("base09", "964d09");
        z_op = s_fg_dim.clone();
        z_prop = tok.tok("base0C", "057176");
        z_err = s_danger.clone();
        z_warn = s_warn.clone();
        z_info = tok.tok("info", "026a9d");
    }
    run.write(
        &format!("{cfg}/zed/themes/ewe.json"),
        &format!(
            r##"{{
  "$schema": "https://zed.dev/schema/themes/v0.2.0.json",
  "name": "ewe",
  "author": "ewe",
  "themes": [
    {{
      "name": "ewe",
      "appearance": "{zed_appearance}",
      "style": {{
        "background": "#{s_panel}",
        "surface.background": "#{s_panel}",
        "elevated_surface.background": "#{s_elev}",
        "editor.background": "#{s_bg}",
        "editor.foreground": "#{s_fg}",
        "editor.gutter.background": "#{s_bg}",
        "editor.line_number": "#{z_dim}",
        "editor.active_line_number": "#{s_fg}",
        "editor.active_line.background": "#{s_elev}",
        "border": "#{s_stroke}",
        "border.variant": "#{s_stroke}",
        "panel.background": "#{s_panel}",
        "status_bar.background": "#{s_elev}",
        "title_bar.background": "#{s_panel}",
        "toolbar.background": "#{s_bg}",
        "tab_bar.background": "#{s_panel}",
        "tab.active_background": "#{s_elev}",
        "tab.inactive_background": "#{s_panel}",
        "element.background": "#{s_elev}",
        "element.hover": "#{s_stroke}",
        "element.selected": "#{acc}40",
        "ghost_element.hover": "#{s_elev}",
        "ghost_element.selected": "#{acc}40",
        "drop_target.background": "#{acc}30",
        "text": "#{s_fg}",
        "text.muted": "#{s_fg_dim}",
        "text.placeholder": "#{z_dim}",
        "text.accent": "#{acc}",
        "icon.accent": "#{acc}",
        "link_text.hover": "#{acc}",
        "scrollbar.thumb.background": "#{s_fg_dim}40",
        "scrollbar.track.background": "#{s_bg}",
        "terminal.background": "#{s_bg}",
        "terminal.foreground": "#{s_fg}",
        "error": "#{z_err}",
        "warning": "#{z_warn}",
        "info": "#{z_info}",
        "hint": "#{s_fg_dim}",
        "players": [
          {{ "cursor": "#{acc}", "selection": "#{acc}59", "background": "#{acc}" }}
        ],
        "syntax": {{
          "keyword":     {{ "color": "#{z_kw}" }},
          "string":      {{ "color": "#{z_str}" }},
          "comment":     {{ "color": "#{s_fg_dim}" }},
          "comment.doc": {{ "color": "#{s_fg_dim}" }},
          "function":    {{ "color": "#{z_fn}" }},
          "type":        {{ "color": "#{z_type}" }},
          "number":      {{ "color": "#{z_num}" }},
          "constant":    {{ "color": "#{z_const}" }},
          "boolean":     {{ "color": "#{z_const}" }},
          "operator":    {{ "color": "#{z_op}" }},
          "variable":    {{ "color": "#{s_fg}" }},
          "property":    {{ "color": "#{z_prop}" }},
          "tag":         {{ "color": "#{z_kw}" }},
          "attribute":   {{ "color": "#{z_type}" }},
          "punctuation": {{ "color": "#{s_fg_dim}" }}
        }}
      }}
    }}
  ]
}}
"##
        ),
    );

    // ── asyar, only when it has ever run ──
    let asyar = format!("{}/org.asyar.app", data_home());
    if Path::new(&asyar).is_dir() {
        let aext = format!("{asyar}/extensions/org.ewe.theme");
        run.write(
            &format!("{aext}/manifest.json"),
            "{\n  \"id\": \"org.ewe.theme\",\n  \"name\": \"ewe\",\n  \"version\": \"1.0.0\",\n  \"description\": \"The ewe desktop's own look \u{2014} follows your style and accent.\",\n  \"author\": \"ewe\",\n  \"type\": \"theme\",\n  \"icon\": \"icon:palette\",\n  \"asyarSdk\": \"^4.3.0\",\n  \"platforms\": [\"linux\"]\n}\n",
        );
        let a_sel = format!("{s_hv_r}, {s_hv_g}, {s_hv_b}");
        run.write(
            &format!("{aext}/theme.json"),
            &format!(
                r##"{{
  "variables": {{
    "--bg-primary": "rgba({s_pn_r}, {s_pn_g}, {s_pn_b}, 0.96)",
    "--bg-secondary": "#{s_bg}",
    "--bg-tertiary": "#{s_bg}",
    "--bg-hover": "rgba({a_sel}, 0.6)",
    "--bg-selected": "rgba({a_sel}, 0.9)",
    "--bg-popup": "rgba({s_pn_r}, {s_pn_g}, {s_pn_b}, 0.97)",
    "--bg-secondary-full-opacity": "#{s_elev}",
    "--text-primary": "#{s_fg}",
    "--text-secondary": "#{s_fg2}",
    "--text-tertiary": "#{s_fg_dim}",
    "--border-color": "#{s_stroke}",
    "--separator": "#{s_stroke}",
    "--accent-primary": "#{acc}",
    "--accent-primary-rgb": "{ar}, {ag}, {ab}",
    "--accent-success": "#{s_ok}",
    "--accent-warning": "#{s_warn}",
    "--accent-danger": "#{s_danger}",
    "--shadow-color": "rgba(0, 0, 0, 0.6)",
    "--shadow-xs": "0 1px 2px var(--shadow-color)",
    "--shadow-sm": "0 2px 4px var(--shadow-color)",
    "--shadow-md": "0 4px 8px var(--shadow-color)",
    "--shadow-lg": "0 8px 16px var(--shadow-color)",
    "--shadow-xl": "0 12px 24px var(--shadow-color)",
    "--shadow-popup": "0 8px 32px rgba(0, 0, 0, 0.35), 0 2px 8px rgba(0, 0, 0, 0.25)",
    "--shadow-focus": "0 0 0 3px rgba({ar}, {ag}, {ab}, 0.4)",
    "--radius-xs": "3px",
    "--radius-sm": "6px",
    "--radius-md": "8px",
    "--radius-lg": "12px",
    "--radius-xl": "16px",
    "--radius-full": "9999px",
    "--font-ui": "\"Geist\", \"Noto Sans Georgian\", \"Noto Sans Arabic UI\", \"Noto Sans Hebrew\", sans-serif",
    "--font-mono": "\"Geist Mono\", \"Noto Sans Georgian\", \"Noto Sans Arabic UI\", \"Noto Sans Hebrew\", monospace",
    "--asyar-brand": "#{acc}",
    "--asyar-brand-hover": "#{acc}",
    "--asyar-brand-muted": "rgba({ar}, {ag}, {ab}, 0.15)",
    "--asyar-brand-subtle": "rgba({ar}, {ag}, {ab}, 0.08)",
    "--scrollbar-thumb": "#{s_stroke}"
  }}
}}
"##
            ),
        );
    }

    // ── gsettings: the live nudge ──
    if paths::which("gsettings").is_some() {
        let iface = "org.gnome.desktop.interface";
        for (k, v) in [
            ("color-scheme", cs),
            ("gtk-theme", gtk_theme),
            ("icon-theme", icons.as_str()),
            ("cursor-theme", cursor),
            ("cursor-size", cursor_size.as_str()),
            ("font-name", "Geist 11"),
            ("document-font-name", "Geist 11"),
        ] {
            run.exec(&["gsettings", "set", iface, k, v]);
        }
        run.exec(&["gsettings", "set", "org.gnome.desktop.wm.preferences", "button-layout", ":"]);
    }
    // the live pointer, only inside a session
    let in_session = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").is_ok_and(|v| !v.is_empty());
    if in_session && paths::which("hyprctl").is_some() {
        run.exec(&["hyprctl", "setcursor", cursor, &cursor_size]);
        let size = format!("XCURSOR_SIZE={cursor_size}");
        let hsize = format!("HYPRCURSOR_SIZE={cursor_size}");
        run.exec(&["systemctl", "--user", "set-environment", "XCURSOR_THEME=default", &size, &hsize]);
        run.exec(&["dbus-update-activation-environment", "XCURSOR_THEME=default", &size, &hsize]);
    }

    // ── Qt (qt6ct + qt5ct) ──
    let colors = format!("{cfg}/qt6ct/colors");
    let q_fg = tok.tok("text-primary", "faf9f6");
    let q_fg3 = tok.tok("text-muted", "a8a49d");
    let q_dis = tok.tok("text-disabled", "5d5a55");
    let q_btn = tok.tok("surface-raised", "151411");
    let q_light = tok.tok("surface-hover", "2c2a26");
    let q_midl = tok.tok("surface-raised", "151411");
    let q_dark = tok.tok("surface-sunken", "020202");
    let q_mid = tok.tok("surface-base", "0b0a08");
    let q_base = tok.tok("surface-base", "0b0a08");
    let q_win = tok.tok("surface-base", "0b0a08");
    let q_shadow = tok.tok("surface-sunken", "020202");
    let q_alt = tok.tok("surface-hover", "2c2a26");
    let q_linkv = tok.tok("accent-text", "f8c23a");
    let q_acc_fg = acc_fg.clone();
    let row = |vals: [&str; 21]| vals.iter().map(|v| format!("#ff{v}")).collect::<Vec<_>>().join(", ");
    let scheme_path = format!("{colors}/ewe-dark.conf");
    let active = row([
        &q_fg, &q_btn, &q_light, &q_midl, &q_dark, &q_mid, &q_fg, &q_fg, &q_fg, &q_base, &q_win, &q_shadow, &acc,
        &q_acc_fg, &acc, &q_linkv, &q_alt, &q_btn, &q_midl, &q_fg, &q_fg3,
    ]);
    let inactive = row([
        &q_fg, &q_btn, &q_light, &q_midl, &q_dark, &q_mid, &q_fg, &q_fg, &q_fg, &q_base, &q_win, &q_shadow, &q_light,
        &q_fg, &acc, &q_linkv, &q_alt, &q_btn, &q_midl, &q_fg, &q_fg3,
    ]);
    let disabled = row([
        &q_dis, &q_btn, &q_light, &q_midl, &q_dark, &q_mid, &q_dis, &q_fg, &q_dis, &q_base, &q_win, &q_shadow,
        &q_light, &q_fg3, &acc, &q_linkv, &q_alt, &q_btn, &q_midl, &q_dis, &q_dis,
    ]);
    run.write(
        &scheme_path,
        &format!("[ColorScheme]\nactive_colors={active}\ninactive_colors={inactive}\ndisabled_colors={disabled}\n"),
    );
    // migrate: the pre-rename scheme files (and the deleted light scheme)
    for f in ["hyprshell-dark.conf", "hyprshell-light.conf", "ewe-light.conf"] {
        let _ = std::fs::remove_file(format!("{colors}/{f}"));
    }
    for q in ["qt6ct", "qt5ct"] {
        run.write(
            &format!("{cfg}/{q}/{q}.conf"),
            &format!(
                "[Appearance]\ncustom_palette=true\ncolor_scheme_path={scheme_path}\nicon_theme={icons}\n\
                 standard_dialogs=xdgdesktopportal\nstyle=Fusion\n"
            ),
        );
    }

    // ── KDE / KF6: kdeglobals ──
    let c_win = tok.tokrgb("surface-base", "0b0a08");
    let c_wina = tok.tokrgb("surface-raised", "151411");
    let c_view = tok.tokrgb("surface-base", "0b0a08");
    let c_viewa = tok.tokrgb("surface-base", "0b0a08");
    let c_btn = tok.tokrgb("surface-raised", "151411");
    let c_fg = tok.tokrgb("text-primary", "faf9f6");
    let c_fgi = tok.tokrgb("text-muted", "a8a49d");
    let c_tip = tok.tokrgb("surface-raised", "151411");
    let c_vis = tok.tokrgb("accent-text", "f8c23a");
    let a = format!("{ar},{ag},{ab}");
    let cgroup = |bg: &str, alt: &str| {
        format!(
            "BackgroundNormal={bg}\nBackgroundAlternate={alt}\nForegroundNormal={c_fg}\nForegroundInactive={c_fgi}\n\
             ForegroundActive={a}\nForegroundLink={a}\nForegroundVisited={c_vis}\nForegroundNegative=218,68,83\n\
             ForegroundNeutral=246,116,0\nForegroundPositive=39,174,96\nDecorationFocus={a}\nDecorationHover={a}\n"
        )
    };
    let kde = format!(
        "[General]\nColorScheme=Ewe\n\n[KDE]\nwidgetStyle=Fusion\n\n[Icons]\nTheme={icons}\n\n\
         [Colors:Window]\n{}\n[Colors:View]\n{}\n[Colors:Button]\n{}\n[Colors:Tooltip]\n{}\n[Colors:Complementary]\n{}\n\
         [Colors:Selection]\nBackgroundNormal={a}\nBackgroundAlternate={a}\n\
         ForegroundNormal=255,255,255\nForegroundInactive=220,220,220\n\
         ForegroundActive=255,255,255\nForegroundLink=255,255,255\n\
         ForegroundVisited=235,235,235\nForegroundNegative=255,255,255\n\
         ForegroundNeutral=255,255,255\nForegroundPositive=255,255,255\n\
         DecorationFocus={a}\nDecorationHover={a}\n",
        cgroup(&c_win, &c_wina),
        cgroup(&c_view, &c_viewa),
        cgroup(&c_btn, &c_wina),
        cgroup(&c_tip, &c_tip),
        cgroup(&c_view, &c_viewa),
    );
    run.write(&format!("{cfg}/kdeglobals"), &kde);
    if paths::which("dbus-send").is_some() {
        run.exec(&[
            "dbus-send",
            "--session",
            "--type=signal",
            "/KGlobalSettings",
            "org.kde.KGlobalSettings.notifyChange",
            "int32",
            "0",
            "int32",
            "0",
        ]);
    }

    // ── Hyprland's group chrome re-reads colors.lua ──
    if paths::which("hyprctl").is_some() && in_session {
        run.exec(&[
            "hyprctl",
            "eval",
            "package.loaded[\"colors\"]=nil package.loaded[\"group-theme\"]=nil require(\"group-theme\")",
        ]);
    }

    // ── mpv + uosc ──
    run.write(
        &format!("{cfg}/mpv/theme.conf"),
        &format!("# Generated by ewe (colorscheme.sh) \u{2014} do not edit; theme via Settings.\nbackground-color=\"#{s_bg}\"\n"),
    );
    run.write(
        &format!("{cfg}/mpv/script-opts/uosc.conf"),
        &format!(
            "# Generated by ewe (colorscheme.sh) \u{2014} do not edit; theme via Settings.\n\
             color=foreground={acc},foreground_text={acc_fg},background={s_bg},background_text={s_fg}\nfont=Geist\n"
        ),
    );

    // ── Helium, while a machine still has it ──
    if paths::which("helium-browser").is_some() {
        let h = if light {
            Helium {
                style: "light".into(),
                acc: acc.clone(),
                bg: s_bg.clone(),
                tool: s_panel.clone(),
                elev: s_hover.clone(),
                fg: s_fg.clone(),
                dim: s_fg_dim.clone(),
            }
        } else {
            Helium::styled(&env_or("STYLE", "flock"), &acc)
        };
        helium(env, &h, cfg, scripts, run);
    }

    // ── fcitx5, when installed ──
    if paths::which("fcitx5").is_some() {
        fcitx5(tok, cfg, run);
    }
}

/// `helium-theme.sh`'s inputs: the style, the accent and the five surfaces.
struct Helium {
    style: String,
    acc: String,
    bg: String,
    tool: String,
    elev: String,
    fg: String,
    dim: String,
}

impl Helium {
    /// `helium-theme.sh <style> <accent>` with the caller's environment.
    fn styled(style: &str, acc: &str) -> Helium {
        let (mut fg, mut dim) = ("f2f2f7".to_string(), "8e8e93".to_string());
        let (bg, tool, elev) = match style {
            "blacksheep" => ("020202".to_string(), "101012".to_string(), "1a1a1c".to_string()),
            "light" => {
                fg = env_or("HELIUM_FG", "0b0a08");
                dim = env_or("HELIUM_DIM", "5d5a55");
                (env_or("HELIUM_BG", "f4f2ee"), env_or("HELIUM_TOOL", "faf9f6"), env_or("HELIUM_ELEV", "e9e6e0"))
            }
            _ => ("1c1c1e".to_string(), "2c2c2e".to_string(), "3a3a3c".to_string()),
        };
        Helium { style: style.into(), acc: acc.trim_start_matches('#').into(), bg, tool, elev, fg, dim }
    }
}

fn ddg() -> [(&'static str, Value); 8] {
    [
        ("short_name", Value::from("DuckDuckGo")),
        ("keyword", Value::from("duckduckgo.com")),
        ("url", Value::from("https://duckduckgo.com/?q={searchTerms}")),
        ("suggestions_url", Value::from("https://duckduckgo.com/ac/?q={searchTerms}&type=list")),
        ("favicon_url", Value::from("https://duckduckgo.com/favicon.ico")),
        ("new_tab_url", Value::from("")),
        ("prepopulate_id", Value::Int(92)),
        ("safe_for_autoreplace", Value::Bool(true)),
    ]
}

fn executable(p: &str) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}

/// `helium-theme.sh`: the theme + new-tab extensions, the flags file, and the
/// profile preferences while the browser is closed.
fn helium(env: &Env, h: &Helium, cfg: &str, scripts: &str, run: &mut Run) {
    let state = format!("{}/ewe/helium", state_home());
    let hdir = format!("{cfg}/net.imput.helium");
    let rgb3 = |x: &str| {
        let (r, g, b) = rgb(x);
        format!("[{r}, {g}, {b}]")
    };
    let _ = std::fs::create_dir_all(format!("{state}/theme"));
    let _ = std::fs::create_dir_all(format!("{state}/ntp"));
    run.write(
        &format!("{state}/theme/manifest.json"),
        &format!(
            "{{\n  \"manifest_version\": 3,\n  \"name\": \"ewe {style}\",\n  \"version\": \"1.0\",\n  \"description\": \"Generated by ewe (helium-theme.sh) \u{2014} do not edit.\",\n  \"theme\": {{\n    \"colors\": {{\n      \"frame\": {bg},\n      \"frame_inactive\": {bg},\n      \"toolbar\": {tool},\n      \"tab_text\": {fg},\n      \"tab_background_text\": {dim},\n      \"bookmark_text\": {fg},\n      \"toolbar_button_icon\": {fg},\n      \"ntp_background\": {bg},\n      \"ntp_text\": {fg},\n      \"omnibox_background\": {bg},\n      \"omnibox_text\": {fg}\n    }}\n  }}\n}}\n",
            style = h.style,
            bg = rgb3(&h.bg),
            tool = rgb3(&h.tool),
            fg = rgb3(&h.fg),
            dim = rgb3(&h.dim),
        ),
    );
    let logo = [format!("{scripts}/../assets/logo.png"), format!("{}/.config/quickshell/assets/logo.png", home())]
        .into_iter()
        .find(|c| std::fs::File::open(c).is_ok());
    if let Some(logo) = logo {
        let _ = std::fs::copy(&logo, format!("{state}/ntp/logo.png"));
    }
    run.write(
        &format!("{state}/ntp/manifest.json"),
        "{\n  \"manifest_version\": 3,\n  \"name\": \"ewe new tab\",\n  \"version\": \"1.0\",\n  \"description\": \"Generated by ewe (helium-theme.sh) \u{2014} do not edit.\",\n  \"chrome_url_overrides\": { \"newtab\": \"ntp.html\" }\n}\n",
    );
    run.write(
        &format!("{state}/ntp/ntp.html"),
        &format!(
            r#"<!doctype html><html><head><meta charset="utf-8"><title>New Tab</title><style>
  html, body {{ margin: 0; height: 100%; background: #{bg}; }}
  body {{ display: flex; align-items: center; justify-content: center;
         font-family: Geist, "Noto Sans Georgian", sans-serif; }}
  .wrap {{ display: flex; flex-direction: column; align-items: center; gap: 34px;
          transform: translateY(-6vh); }}
  img {{ width: 190px; height: 190px; object-fit: contain; opacity: .92;
        -webkit-user-drag: none; user-select: none; }}
  form {{ margin: 0; }}
  input {{
    width: min(560px, 78vw); box-sizing: border-box;
    padding: 15px 24px; font-size: 15px; font-family: inherit;
    color: #{fg}; background: #{tool};
    border: 1px solid #{elev}; border-radius: 18px; outline: none;
    caret-color: #{acc};
  }}
  input:focus {{ border-color: #{acc}; }}
  input::placeholder {{ color: #{dim}; }}
</style></head><body>
  <div class="wrap">
    <img src="logo.png" alt="">
    <form action="https://duckduckgo.com/" method="get">
      <input name="q" type="text" placeholder="Search the web…" autofocus autocomplete="off">
    </form>
  </div>
</body></html>
"#,
            bg = h.bg,
            fg = h.fg,
            tool = h.tool,
            elev = h.elev,
            acc = h.acc,
            dim = h.dim,
        ),
    );
    let mut flags = format!(
        "# Generated by ewe (helium-theme.sh) \u{2014} regenerated on every theme change.\n\
         # Edit desktop.browser.* in ewe.conf instead of this file.\n\
         --load-extension={state}/theme,{state}/ntp\n"
    );
    if std::fs::metadata(format!("{cfg}/hypr/generated/ime.env")).is_ok_and(|m| m.len() > 0) {
        flags.push_str(
            "# >>> ewe: typing in other languages (ewe-ime writes this block) >>>\n\
             --enable-wayland-ime\n--wayland-text-input-version=3\n\
             # <<< ewe: typing in other languages <<<\n",
        );
    }
    run.write(&format!("{cfg}/helium-browser-flags.conf"), &flags);

    // profile preferences, only while the browser is closed
    let mut layout = "vertical".to_string();
    for c in [
        format!("{scripts}/../../../bin/ewe-conf"),
        format!("{}/.local/share/ewe/bin/ewe-conf", home()),
        "/usr/bin/ewe-conf".into(),
    ] {
        if executable(&c) {
            let v = run.capture(&c, &["get", "desktop.browser.layout"]);
            if !v.is_empty() {
                layout = v;
            }
            break;
        }
    }
    let _ = env;
    if run.exec(&["pgrep", "-f", "/opt/helium-browser-bin/"]) == Some(0) {
        return;
    }
    helium_prefs(&hdir, &layout, run);
}

fn helium_prefs(hdir: &str, layout: &str, run: &mut Run) {
    let mut targets: Vec<String> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(hdir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let p = format!("{hdir}/{name}/Preferences");
            if std::fs::symlink_metadata(&p).is_ok() {
                targets.push(p);
            }
        }
    }
    if targets.is_empty() {
        let d = format!("{hdir}/Default");
        let _ = std::fs::create_dir_all(&d);
        targets.push(format!("{d}/Preferences"));
    }
    let is_one = |v: Option<&Value>| match v {
        Some(Value::Int(1)) | Some(Value::Bool(true)) => true,
        Some(Value::Float(f)) => *f == 1.0,
        _ => false,
    };
    for t in targets {
        if t.contains("System Profile") {
            continue;
        }
        let mut p = match std::fs::read(&t).ok().and_then(|b| String::from_utf8(b).ok()).map(|s| py::loads(&s)) {
            Some(Ok(Value::Dict(d))) => d,
            // not a dict: Python's setdefault raises, and the rest is skipped
            Some(Ok(_)) => return,
            _ => Dict::new(),
        };
        let helium = p.entry("helium".into()).or_insert_with(|| Value::Dict(Dict::new()));
        let Some(helium) = helium.as_dict_mut() else { return };
        let browser = helium.entry("browser".into()).or_insert_with(|| Value::Dict(Dict::new()));
        let Some(browser) = browser.as_dict_mut() else { return };
        browser.insert("layout".into(), Value::Int(if layout != "horizontal" { 2 } else { 0 }));
        browser.insert("show_vertical_tabs_collapse_button".into(), Value::Bool(true));
        let dsp = p.entry("default_search_provider_data".into()).or_insert_with(|| Value::Dict(Dict::new()));
        let Some(dsp) = dsp.as_dict_mut() else { return };
        let cur = match dsp.get("mirrored_template_url_data") {
            Some(v) if v.truthy() => match v.as_dict() {
                Some(d) => d.clone(),
                None => return,
            },
            _ => Dict::new(),
        };
        if cur.is_empty()
            || cur.get("safe_for_autoreplace").is_some_and(Value::truthy)
            || is_one(cur.get("prepopulate_id"))
        {
            let mut merged = cur.clone();
            for (k, v) in ddg() {
                merged.insert(k.into(), v);
            }
            dsp.insert("mirrored_template_url_data".into(), Value::Dict(merged));
        }
        match p.get_mut("extensions") {
            Some(Value::Dict(e)) => {
                e.shift_remove("theme");
            }
            Some(_) => return,
            None => {}
        }
        let tmp = format!("{t}.ewe-tmp");
        if std::fs::write(&tmp, py::dumps_compact(&Value::Dict(p))).is_ok() && std::fs::rename(&tmp, &t).is_ok() {
            run.written.push(t);
        }
    }
}

/// px → Pango points (0.75 pt per px): `%.2f`, then one trailing `0` and a
/// trailing `.0` dropped (the script's sed).
fn pt(px: &str) -> String {
    let v: f64 = px.parse().unwrap_or(0.0);
    let s = format!("{:.2}", v * 0.75);
    let s = s.strip_suffix('0').map_or(s.clone(), str::to_string);
    s.strip_suffix(".0").map_or(s.clone(), str::to_string)
}

fn card_svg(fill: &str, stroke: &str, radius: &str, border: &str) -> String {
    let (r, b) = (radius.parse::<i64>().unwrap_or(0), border.parse::<i64>().unwrap_or(0));
    let s = 2 * r + 2 * b + 2;
    let h = format!("{:.1}", b as f64 / 2.0);
    let mut out =
        format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{s}\" height=\"{s}\" viewBox=\"0 0 {s} {s}\">");
    if b > 0 {
        out.push_str(&format!(
            "<rect x=\"{h}\" y=\"{h}\" width=\"{w}\" height=\"{w}\" rx=\"{radius}\" fill=\"#{fill}\" stroke=\"#{stroke}\" stroke-width=\"{border}\"/>",
            w = s - b
        ));
    } else {
        out.push_str(&format!("<rect width=\"{s}\" height=\"{s}\" rx=\"{radius}\" fill=\"#{fill}\"/>"));
    }
    out.push_str("</svg>\n");
    out
}

fn chevron_svg(colour: &str, dir: &str) -> String {
    let d = match dir {
        "left" => "M10 4 6 8l4 4",
        "right" => "M6 4l4 4-4 4",
        _ => "M4 6l4 4 4-4",
    };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"16\" height=\"16\" viewBox=\"0 0 16 16\"><path d=\"{d}\" fill=\"none\" stroke=\"#{colour}\" stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/></svg>\n"
    )
}

/// `fcitx5-theme.sh`: the candidate window from the tokens.
fn fcitx5(tok: &Tok, cfg: &str, run: &mut Run) {
    let theme = format!("{}/fcitx5/themes/ewe", data_home());
    let bg = tok.tok("surface-overlay", "201f1b");
    let stroke = tok.tok("border-subtle", "2c2a26");
    let fg = tok.tok("text-primary", "faf9f6");
    let muted = tok.tok("text-muted", "a8a49d");
    let hover = tok.tok("surface-hover", "2c2a26");
    let acc = tok.tok("accent", "eeb407");
    let onacc = tok.tok("on-accent", "020202");
    let r_card = tok.num("rounded", "10");
    let r_item = tok.num("secondary", "6");
    let bw = tok.num("border-width-1", "1");
    let sxs = tok.num("space-xs", "4");
    let ss = tok.num("space-s", "8");
    let sxxs = tok.num("space-xxs", "2");
    let f_cand = tok.num("font-size-lg", "15");
    let f_menu = tok.num("font-size-md", "13");
    let family = Some(tok.sans_family()).filter(|f| !f.is_empty()).unwrap_or_else(|| "Geist".into());
    let n = |s: &str| s.parse::<i64>().unwrap_or(0);
    let _ = std::fs::create_dir_all(&theme);
    let _ = std::fs::create_dir_all(format!("{cfg}/fcitx5/conf"));
    run.write(&format!("{theme}/panel.svg"), &card_svg(&bg, &stroke, &r_card, &bw));
    run.write(&format!("{theme}/menu.svg"), &card_svg(&bg, &stroke, &r_card, &bw));
    run.write(&format!("{theme}/highlight.svg"), &card_svg(&acc, &acc, &r_item, "0"));
    run.write(&format!("{theme}/menu-highlight.svg"), &card_svg(&hover, &hover, &r_item, "0"));
    run.write(&format!("{theme}/prev.svg"), &chevron_svg(&muted, "left"));
    run.write(&format!("{theme}/next.svg"), &chevron_svg(&muted, "right"));
    run.write(&format!("{theme}/arrow.svg"), &chevron_svg(&muted, "right"));
    run.write(
        &format!("{theme}/radio.svg"),
        &format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"16\" height=\"16\" viewBox=\"0 0 16 16\"><circle cx=\"8\" cy=\"8\" r=\"3\" fill=\"#{acc}\"/></svg>\n"
        ),
    );
    let m_card = n(&r_card) + n(&bw);
    let m_item = r_item.clone();
    let pad_v = (n(&tok.num("control-md", "28")) - n(&tok.num("line-height-md", "18"))) / 2;
    let margin = |l: &dyn std::fmt::Display| format!("Left={l}\nRight={l}\nTop={l}\nBottom={l}\n");
    let text_margin = format!("Left={ss}\nRight={ss}\nTop={pad_v}\nBottom={pad_v}\n");
    let conf = format!(
        "# Generated by ewe (fcitx5-theme.sh) from theme-tokens.json \u{2014} regenerated on\n\
         # every theme change. Edit the scheme in ewe Settings instead of this file.\n\
         [Metadata]\nName=ewe\nVersion=1\nAuthor=ewe\nDescription=ewe's look, from the design tokens\nScaleWithDPI=True\n\n\
         [InputPanel]\nNormalColor=#{fg}\nHighlightCandidateColor=#{onacc}\nHighlightColor=#{onacc}\nHighlightBackgroundColor=#{acc}\n\
         CandidateLabelColor=#{muted}\nHighlightCandidateLabelColor=#{onacc}\nCandidateCommentColor=#{muted}\n\
         HighlightCandidateCommentColor=#{onacc}\nEnableBlur=False\nFullWidthHighlight=True\nPageButtonAlignment=Center\n\n\
         [InputPanel/Background]\nImage=panel.svg\nColor=#{bg}\nBorderColor=#{stroke}\nBorderWidth={bw}\n\n\
         [InputPanel/Background/Margin]\n{mc}\n\
         [InputPanel/ContentMargin]\n{mx}\n\
         [InputPanel/TextMargin]\n{text_margin}\n\
         [InputPanel/Highlight]\nImage=highlight.svg\nColor=#{acc}\n\n\
         [InputPanel/Highlight/Margin]\n{mi}\n\
         [InputPanel/PrevPage]\nImage=prev.svg\n\n\
         [InputPanel/PrevPage/ClickMargin]\n{mx}\n\
         [InputPanel/NextPage]\nImage=next.svg\n\n\
         [InputPanel/NextPage/ClickMargin]\n{mx}\n\
         [Menu]\nNormalColor=#{fg}\nHighlightCandidateColor=#{fg}\nSpacing={sxxs}\n\n\
         [Menu/Background]\nImage=menu.svg\nColor=#{bg}\nBorderColor=#{stroke}\nBorderWidth={bw}\n\n\
         [Menu/Background/Margin]\n{mc}\n\
         [Menu/ContentMargin]\n{mx}\n\
         [Menu/Highlight]\nImage=menu-highlight.svg\nColor=#{hover}\n\n\
         [Menu/Highlight/Margin]\n{mi}\n\
         [Menu/Separator]\nColor=#{stroke}\n\n\
         [Menu/CheckBox]\nImage=radio.svg\n\n\
         [Menu/SubMenu]\nImage=arrow.svg\n\n\
         [Menu/TextMargin]\n{text_margin}",
        mc = margin(&m_card),
        mx = margin(&sxs),
        mi = margin(&m_item),
    );
    run.write(&format!("{theme}/theme.conf"), &conf);
    run.write(
        &format!("{cfg}/fcitx5/conf/classicui.conf"),
        &format!(
            "# Generated by ewe (fcitx5-theme.sh). Edit the look in ewe Settings instead.\n\
             Vertical Candidate List=False\nWheelForPaging=True\nFont=\"{family} {}\"\nMenuFont=\"{family} {}\"\n\
             TrayFont=\"{family} Semibold {}\"\nPreferTextIcon=False\nShowLayoutNameInIcon=True\n\
             UseInputMethodLanguageToDisplayText=True\nTheme=ewe\nDarkTheme=ewe\nUseDarkTheme=False\n\
             UseAccentColor=False\nEnableFractionalScale=True\n",
            pt(&f_cand),
            pt(&f_menu),
            pt(&f_menu),
        ),
    );
    if paths::which("fcitx5-remote").is_some() && run.exec(&["fcitx5-remote", "--check"]) == Some(0) {
        run.exec(&[
            "busctl",
            "--user",
            "call",
            "org.fcitx.Fcitx5",
            "/controller",
            "org.fcitx.Fcitx.Controller1",
            "ReloadAddonConfig",
            "s",
            "classicui",
        ]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tok_reads_like_sed() {
        let t = Tok {
            text: Some(
                "{\n  \"input\": {\n    \"accent\": \"#eeb407\",\n  \"x\": \"#cc0b0a08\",\n  \"n\": 12,\n".into(),
            ),
        };
        assert_eq!(t.tok("accent", "000000"), "eeb407");
        assert_eq!(t.tok("x", "000000"), "0b0a08");
        assert_eq!(t.tok("missing", "123456"), "123456");
        assert_eq!(t.num("n", "1"), "12");
        assert_eq!(pt("15"), "11.25");
        assert_eq!(pt("16"), "12");
        assert_eq!(pt("14"), "10.5");
        let said = |l: &str| last_match(l, "theme", quoted_ewe_theme);
        assert_eq!(said(r#"{"ok": true, "theme": "Ewe-8a6a0f70", "dir": "/x"}"#).as_deref(), Some("Ewe-8a6a0f70"));
        assert_eq!(said(r#"{"ok": false, "error": "no-base", "theme": ""}"#), None);
        assert_eq!(said(r#"{"theme": "Ewe-8a6a0f70; rm"}"#), None);
    }
}

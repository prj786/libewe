#!/usr/bin/env bash
# parity-ewe-theme.sh — hold the Rust `ewe-theme` (crates/ewe-theme) to ewe's
# Python `bin/ewe-theme` and `colorscheme.sh`, byte for byte (RFC-016 §7).
#
#   tools/parity-ewe-theme.sh [--ewe DIR] [--quick] [--skip-ewe-tests] [--keep]
#   tools/parity-ewe-theme.sh --gen-unicode [--ewe DIR]   regenerate src/py_unicode.rs
#
#  1. builds ewe-theme (release) and copies the ewe checkout (tracked and
#     untracked files, default ../ewe) twice into a temp dir: tree-py keeps the
#     Python bin/ewe-theme, tree-rs gets the Rust binary;
#  2. runs the case matrix (the driver below): every case in its own sandbox —
#     HOME and every XDG_* dir in the temp dir, the process env cleared, and
#     logging no-op shims for gsettings, hyprctl, systemctl,
#     dbus-update-activation-environment, dbus-send, pkill, pgrep, kitty, qs,
#     busctl, notify-send, gio, xdg-settings (+ helium-browser, fcitx5,
#     fcitx5-remote when a case wants them) first on PATH — Python first, then
#     Rust in the same sandbox path, comparing stdout, exit codes, every file
#     the run left and the shim log, byte for byte;
#  3. the toolkits: dotfiles/quickshell/scripts/colorscheme.sh (and
#     fcitx5-theme.sh) in tree-py against `ewe-theme toolkits` in tree-rs —
#     every file written and every command run;
#  4. ewe's own checks in both trees: tests/ewe-theme-test.sh,
#     design/check-spec.sh, design/check-contrast.sh. Two checks of
#     ewe-theme-test.sh exec the Python source to read its built-in records;
#     tree-rs runs them against `ewe-theme scheme show <slug>` instead (the
#     same assertions; crates/ewe-theme's unit tests hold the raw records to
#     the asset files), and tree-py runs both versions as the control.
#
# Never touches the real HOME/~/.config. Prints a report, then one JSON line;
# exits 1 when anything differs.
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
ewe=$here/../ewe
quick=0; skip_tests=0; keep=0; gen_unicode=0
while [ $# -gt 0 ]; do
  case "$1" in
    --ewe) ewe=$2; shift ;;
    --quick) quick=1 ;;
    --skip-ewe-tests) skip_tests=1 ;;
    --keep) keep=1 ;;
    --gen-unicode) gen_unicode=1 ;;
    *) echo "usage: $0 [--ewe DIR] [--quick] [--skip-ewe-tests] [--keep] [--gen-unicode]" >&2; exit 2 ;;
  esac
  shift
done
ewe=$(cd "$ewe" && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/parity-ewe-theme.XXXXXX")
[ "$keep" = 1 ] || trap 'rm -rf "$work"' EXIT

if [ "$gen_unicode" = 1 ]; then
  # Python's str.isalnum against Rust's char::is_alphanumeric: the code points
  # Rust calls alphanumeric and Python does not (a strict superset, checked)
  cat > "$work/uni.rs" <<'RS'
fn main() { for u in 0u32..=0x10FFFF { if let Some(c) = char::from_u32(u) { if c.is_alphanumeric() { println!("{u}"); } } } }
RS
  rustc -O -o "$work/uni" "$work/uni.rs"
  "$work/uni" > "$work/rust-alnum.txt"
  python3 - "$work/rust-alnum.txt" "$here/crates/ewe-theme/src/py_unicode.rs" <<'PY'
import sys, unicodedata
rust = set(int(x) for x in open(sys.argv[1]))
py = set(u for u in range(0x110000) if not 0xd800 <= u <= 0xdfff and chr(u).isalnum())
assert py <= rust, sorted(py - rust)[:20]
extra, ranges = sorted(rust - py), []
for u in extra:
    if ranges and ranges[-1][1] == u - 1: ranges[-1][1] = u
    else: ranges.append([u, u])
out = ["//! GENERATED from CPython %d.%d (Unicode %s) — the code points Rust's" % (sys.version_info[0], sys.version_info[1], unicodedata.unidata_version),
       "//! `char::is_alphanumeric` calls alphanumeric and Python's `str.isalnum` does not",
       "//! (Other_Alphabetic marks, and letters newer than Python's Unicode). Regenerate",
       "//! with the snippet in `tools/parity-ewe-theme.sh --gen-unicode` when Python moves.",
       "", "/// Inclusive code point ranges, sorted.", "pub(crate) const NOT_PY_ALNUM: &[(u32, u32)] = &["]
for i in range(0, len(ranges), 6):
    out.append("    " + " ".join("(0x%X, 0x%X)," % tuple(r) for r in ranges[i:i + 6]))
out.append("];")
open(sys.argv[2], "w").write("\n".join(out) + "\n")
print('{"ok": true, "ranges": %d}' % len(ranges))
PY
  exit 0
fi

echo "== building ewe-theme (release)"
(cd "$here" && CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-6} cargo build -q --release -p ewe-theme)
rsbin=$here/target/release/ewe-theme

echo "== copying $ewe twice into $work"
for t in py rs; do
  mkdir -p "$work/tree-$t"
  (cd "$ewe" && git ls-files -z --cached --others --exclude-standard) \
    | (cd "$ewe" && rsync -a --from0 --files-from=- ./ "$work/tree-$t/")
done
cp "$rsbin" "$work/tree-rs/bin/ewe-theme"
cp "$work/tree-py/design/tokens.css" "$work/pristine-tokens.css"

# ── shims: log the command line, change nothing ───────────────────────────
mkdir -p "$work/shims/base" "$work/shims/helium" "$work/shims/fcitx5"
for c in gsettings hyprctl systemctl dbus-update-activation-environment dbus-send pkill kitty qs busctl \
         notify-send gio xdg-settings; do
  printf '#!/bin/sh\necho "%s $*" >> "${SHIM_LOG:-/dev/null}"\nexit 0\n' "$c" > "$work/shims/base/$c"
done
# pgrep: Helium is never running in a sandbox
printf '#!/bin/sh\necho "pgrep $*" >> "${SHIM_LOG:-/dev/null}"\nexit 1\n' > "$work/shims/base/pgrep"
printf '#!/bin/sh\necho "helium-browser $*" >> "${SHIM_LOG:-/dev/null}"\nexit 0\n' > "$work/shims/helium/helium-browser"
printf '#!/bin/sh\necho "fcitx5 $*" >> "${SHIM_LOG:-/dev/null}"\nexit 0\n' > "$work/shims/fcitx5/fcitx5"
printf '#!/bin/sh\necho "fcitx5-remote $*" >> "${SHIM_LOG:-/dev/null}"\nexit "${FCITX5_REMOTE_EXIT:-0}"\n' > "$work/shims/fcitx5/fcitx5-remote"
chmod +x "$work"/shims/*/*

# ── the fixtures (the scheme files ewe-theme-test.sh writes, and more) ─────
fx=$work/fixtures; mkdir -p "$fx/tokyo-night" "$fx/light-omarchy"
cp "$ewe/tests/fixtures/catppuccin-palette.json" "$fx/"
cp "$ewe"/design/system/assets/Schemes/*.json "$ewe"/design/system/assets/Schemes/*.yaml "$fx/"
cat > "$fx/gruvbox.yaml" <<'Y'
system: "base16"
name: "Gruvbox dark, medium"
author: "Dawid Kurek (dawikur@gmail.com), morhetz (https://github.com/morhetz/gruvbox)"
variant: "dark"
palette:
  base00: "#282828" # ----
  base01: "#3c3836"
  base02: "#504945"
  base03: "#665c54"
  base04: "#bdae93"
  base05: "#d5c4a1"
  base06: "#ebdbb2"
  base07: "#fbf1c7"
  base08: "#fb4934"
  base09: "#fe8019"
  base0A: "#fabd2f"
  base0B: "#b8bb26"
  base0C: "#8ec07c"
  base0D: "#83a598"
  base0E: "#d3869b"
  base0F: "#d65d0e"
Y
cat > "$fx/ov.yaml" <<'Y'
system: "base24"
name: "Overridden"
variant: "dark"
semantic: false
palette:
  base00: "#101014"
  base01: "#1a1a20"
  base02: "#2a2a32"
  base03: "#50505a"
  base04: "#9a9aa4"
  base05: "#e0e0e6"
  base06: "#c8c8d0"
  base07: "#f4f4f8"
  base08: "#ff6b6b"
  base09: "#ffa94d"
  base0A: "#ffd43b"
  base0B: "#69db7c"
  base0C: "#66d9e8"
  base0D: "#74c0fc"
  base0E: "#da77f2"
  base0F: "#c0a080"
overrides:
  accent-text: "#a0c8ff"
  surface-overlay: "#33333c"
  on-status: "#123456"
  warning-subtle: "#654321"
Y
cat > "$fx/sol.yaml" <<'Y'
system: "base16"
name: "Solarized Light"
variant: "light"
palette:
  base00: "#fdf6e3"
  base01: "#eee8d5"
  base02: "#93a1a1"
  base03: "#839496"
  base04: "#657b83"
  base05: "#586e75"
  base06: "#073642"
  base07: "#002b36"
  base08: "#dc322f"
  base09: "#cb4b16"
  base0A: "#b58900"
  base0B: "#859900"
  base0C: "#2aa198"
  base0D: "#268bd2"
  base0E: "#6c71c4"
  base0F: "#d33682"
Y
cat > "$fx/flat.yaml" <<'Y'
system: "base16"
name: "Flat light"
variant: "light"
palette:
  base00: "#ffffff"
  base01: "#fdfdfd"
  base02: "#fafafa"
  base03: "#d0d0d0"
  base04: "#7a7a7a"
  base05: "#3a3a3a"
  base06: "#202020"
  base07: "#ffffff"
  base08: "#d02020"
  base09: "#d07020"
  base0A: "#c0a000"
  base0B: "#308030"
  base0C: "#208090"
  base0D: "#2060c0"
  base0E: "#8040a0"
  base0F: "#806040"
Y
cat > "$fx/tokyo-night/colors.toml" <<'T'
mode = "dark"
accent = "#7aa2f7"
selection = "#33467c"
muted = "#565f89"
background = "#1a1b26"
dark_background = "#16161e"
darker_background = "#101014"
lighter_background = "#24283b"
foreground = "#a9b1d6"
dark_foreground = "#787c99"
light_foreground = "#c0caf5"
bright_foreground = "#ffffff"
red = "#f7768e"
yellow = "#e0af68"
orange = "#ff9e64"
green = "#9ece6a"
cyan = "#7dcfff"
blue = "#7aa2f7"
magenta = "#bb9af7"
brown = "#c0a36e"
bright_red = "#ff7a93"
bright_yellow = "#ffcf7a"
bright_green = "#b9f27c"
bright_cyan = "#8fd6ff"
bright_blue = "#8fb8ff"
bright_magenta = "#d0aaff"
T
cat > "$fx/light-omarchy/colors.toml" <<'T'
mode = "light"
background = "#fafaf7"
lighter_background = "#f0f0ea"
selection = "#dcdcd0"
foreground = "#2a2a28"
muted = "#9a9a90"
red = "#c03030"
orange = "#c06010"
yellow = "#a07000"
green = "#307a30"
cyan = "#207a8a"
blue = "#2050a0"
magenta = "#8030a0"
T
mkdir -p "$fx/short-omarchy"
grep -v -e '^selection' -e '^lighter' -e '^orange' "$fx/light-omarchy/colors.toml" > "$fx/short-omarchy/colors.toml"
cat > "$fx/aco.yml" <<'G'
name: "Aco"
author: "Gogh"
variant: "dark"
color_01: "#3F3F3F"
color_02: "#FF0883"
color_03: "#83FF08"
color_04: "#FF8308"
color_05: "#0883FF"
color_06: "#8308FF"
color_07: "#08FF83"
color_08: "#B6B6B6"
color_09: "#424242"
color_10: "#FF1E8E"
color_11: "#8EFF1E"
color_12: "#FF8E1E"
color_13: "#1E8EFF"
color_14: "#8E1EFF"
color_15: "#1EFF8E"
color_16: "#C0C0C0"
background: "#1F1305"
foreground: "#B4E1FD"
cursor: "#B4E1FD"
G
sed -e 's/^name: "Aco"/name: "Paper Gogh"/' -e 's/^background: .*/background: "#F2EEDE"/' \
    -e 's/^foreground: .*/foreground: "#2B2B2B"/' "$fx/aco.yml" > "$fx/paper.yml"
sed -e 's/^background: .*/background: "red"/' "$fx/aco.yml" > "$fx/gogh-badbg.yml"
sed -e '/^color_16/d' "$fx/aco.yml" > "$fx/gogh-short.yml"
cat > "$fx/base16.json" <<'J'
{"scheme": "JSON sixteen", "author": "someone", "base00": "1d1f21", "base01": "282a2e", "base02": "373b41",
 "base03": "969896", "base04": "b4b7b4", "base05": "c5c8c6", "base06": "e0e0e0", "base07": "ffffff",
 "base08": "CC6666", "base09": "de935f", "base0A": "f0c674", "base0B": "b5bd68", "base0C": "8abeb7",
 "base0D": "81a2be", "base0E": "b294bb", "base0F": "a3685a", "overrides": {"focus-ring": "#00ff00", "nope": "#000"}}
J
cat > "$fx/weird.yaml" <<'Y'
# a comment line
system: 'base24'   # trailing comment
name: "Weird \"quoted\" name — ünïcödé"
slug: "Weird Slug!!"
semantic: "no"
variant: LIGHT
- a list item
palette:
  base00: '#FFF'
  base01: "#f0f0f0"
  base02:    "#e0e0e0"
  base03: "#c0c0c0"   # with a comment
  base04: "#808080"
  base05: "#202020"
  base06: "#404040"
  base07: "#ffffff"
  base08: "#c00"
  base09: "#c60"
  base0a: "#a80"
  base0B: "#080"
  base0C: "#088"
  base0D: "#008"
  base0E: "#808"
  base0F: "#840"
  nested:
    deeper: "#123456"
overrides:
  text-primary: "#000000"
  border-strong: "not-a-colour"
Y
printf 'system: "base16"\nname: "Partial"\npalette:\n  base00: "#000000"\n' > "$fx/partial.yaml"
: > "$fx/empty.yaml"
printf '{"a": }' > "$fx/bad.json"
printf '{"palette": {"base00": "#000"},}' > "$fx/trailing.json"
printf '{\n  "name": "x",\n  "palette": "nope"\n' > "$fx/unterminated.json"
printf '[1, 2, 3]\n' > "$fx/list.json"
printf 'a = = 1\n' > "$fx/bad.toml"
printf 'background: "\xff\xfe"\n' > "$fx/nonutf8.yaml"
python3 - "$fx" <<'PY'
import json, sys
fx = sys.argv[1]
d = json.load(open(fx + "/catppuccin-palette.json"))
m = json.loads(json.dumps(d))
del m["mocha"]["colors"]["crust"]
json.dump(m, open(fx + "/catppuccin-no-crust.json", "w"))
PY

echo "== the case matrix"
cat > "$work/driver.py" <<'PY'
import json, os, random, shutil, subprocess, sys, importlib.machinery, importlib.util
from concurrent.futures import ThreadPoolExecutor

WORK, QUICK = sys.argv[1], sys.argv[2] == "1"
TPY, TRS = WORK + "/tree-py", WORK + "/tree-rs"
FX, SHIMS = WORK + "/fixtures", WORK + "/shims"
_loader = importlib.machinery.SourceFileLoader("ewe_theme_ref", TPY + "/bin/ewe-theme")
REF = importlib.util.module_from_spec(importlib.util.spec_from_loader("ewe_theme_ref", _loader))
_loader.exec_module(REF)

# ── TOML for the ewe.conf of a case ────────────────────────────────────────
def tv(v):
    if isinstance(v, bool): return "true" if v else "false"
    if isinstance(v, (int, float)): return repr(v)
    return json.dumps(v)

def conf(theme=None, schemes=(), bar=None, a11y=None, anim=None, extra=""):
    out = ["schema = 1", "[desktop.theme]"]
    for k, v in (theme or {}).items(): out.append("%s = %s" % (k, tv(v)))
    for sc in schemes:
        out.append("[[desktop.theme.schemes]]")
        for k, v in sc.items():
            if not isinstance(v, dict): out.append("%s = %s" % (json.dumps(k), tv(v)))
        for sub in ("palette", "overrides"):
            if isinstance(sc.get(sub), dict):
                out.append("[desktop.theme.schemes.%s]" % sub)
                for k, v in sc[sub].items(): out.append("%s = %s" % (json.dumps(k), tv(v)))
    for name, d in (("bar", bar), ("accessibility", a11y), ("animations", anim)):
        if d is not None:
            out.append("[desktop.%s]" % name)
            for k, v in d.items(): out.append("%s = %s" % (k, tv(v)))
    return "\n".join(out) + "\n" + extra

# ── the user schemes, normalised by the Python importer itself ─────────────
SCHEMES = {}
for f, fl in (("gruvbox.yaml", None), ("sol.yaml", None), ("flat.yaml", None), ("ov.yaml", None),
              ("tokyo-night/colors.toml", None), ("catppuccin-palette.json", "mocha"),
              ("catppuccin-palette.json", "latte"), ("aco.yml", None), ("paper.yml", None),
              ("base16.json", None), ("weird.yaml", None), ("light-omarchy/colors.toml", None)):
    sc = REF.read_scheme_file(FX + "/" + f, fl); sc["source"] = "fixture"
    SCHEMES[sc["slug"]] = sc
for wall in ("ewe-flock.jpg", "ewe-dawn.jpg"):
    for light in (False, True):
        sc = REF.scheme_from_image(TPY + "/design/system/assets/Wallpapers/" + wall, light=light,
                                   name="Wall %s %s" % (wall, light))
        sc["slug"] = "wall-%s-%s" % (wall.split(".")[0], "light" if light else "dark")
        sc["wallpaper"] = "fixture"
        SCHEMES[sc["slug"]] = sc
rnd = random.Random(7)
for i in range(8):
    pal = {"base%02X" % j: "#%06x" % rnd.randrange(1 << 24) for j in range(0x18 if i % 2 else 0x10)}
    sc = {"name": "Random %d" % i, "slug": "random-%d" % i, "variant": "light" if i >= 4 else "dark",
          "semantic": i % 3 != 0, "palette": pal}
    if i % 2: sc["accent"] = "#%06x" % rnd.randrange(1 << 24)
    if i in (2, 5): sc["overrides"] = {"glass-accent": "#%06x" % rnd.randrange(1 << 24), "success-subtle": "#102030", "text-muted": "#777777"}
    SCHEMES[sc["slug"]] = sc

ACCENTS = ["#eeb407", "#1b559c", "#fe8019", "#808080", "#7f7f80", "#8a8a8a", "#777777", "#fefefe",
           "#ffffe0", "#f8f8ff", "#ffffff", "#000000", "#010101", "#0a0a14", "#1b0000", "#ff0000",
           "#00ff00", "#0000ff", "#f08a3c", "#e5675b", "#d86fb3", "#9a8cf0", "#62a8f5", "#4cc1b0",
           "#7cc36a", "#a8a49d", "#ffd700", "#00ffff", "#ff00ff", "#abc", "EEB407", "not-a-colour"]
if QUICK: ACCENTS = ACCENTS[::4]

CASES = []
def case(name, cmds, conf_text=None, files=None, env=None, serial=False, shims=()):
    CASES.append(dict(name=name, cmds=cmds, conf=conf_text, files=files or {}, env=env or {},
                      serial=serial, shims=shims))

T = "{T}"
def std_cmds(slug):
    return [[T, "show"], [T, "scheme", "show"], [T, "scheme", "list"],
            [T, "build", "--json", "{BOX}/t.json", "--css", "{BOX}/t.css"],
            [T, "check", "--json", "{BOX}/t.json", "--css", "{BOX}/t.css"],
            [T, "preview", "--out", "{BOX}/p.html"],
            [T, "build", "--json", "{BOX}/s.json", "--css", "{BOX}/s.css", "--scheme", slug,
             "--selector", ':root[data-theme="x"]']]

# A1. every scheme x every accent
for slug in ["ewe-dark", "ewe-light"] + list(SCHEMES):
    for acc in ACCENTS:
        if slug in ("ewe-dark", "ewe-light"):
            c = conf({"scheme": slug, "accent": acc})
        else:
            sc = dict(SCHEMES[slug]); sc["accent"] = acc
            c = conf({"scheme": slug}, [sc])
        case("scheme=%s accent=%s" % (slug, acc), std_cmds(slug), c)

# A2. the knobs, one at a time and in random combinations, on four schemes
KNOBS = [("theme", "corner", ["none", "small", "medium", "large", "round", "blob", 5]),
         ("theme", "density", ["compact", "comfortable", "roomy", "huge"]),
         ("theme", "stroke", ["none", "thin", "thick", "x"]),
         ("theme", "bar_opacity", [100, 99, 80, 60, 25, 10, 9, 0, "80", -5, 150, 80.7, True]),
         ("theme", "app_blur", [True, False, "yes", "off", 0, 1]),
         ("theme", "window_transparency", [True, False, "0.0", "true"]),
         ("theme", "neutral_tint", [0, 8, 40, 99, -3, "12", "x"]),
         ("theme", "surface", ["glass", "solid"]),
         ("theme", "scheme", ["accent", "nothing-here", "", "  ewe-light  "]),
         ("a11y", "reduce_motion", [True, False, "yes"]),
         ("a11y", "reduce_transparency", [True, False]),
         ("a11y", "increase_contrast", [True, False, "on"]),
         ("a11y", "text_scale", [100, 115, 130, 120, 107, 1000, "115", 114.9, "x"]),
         ("anim", "speed", [1, 2, 0.5, 0, 1.5, 3.3, "2", -1, "abc", True, "inf", 1e-9]),
         ("bar", "icon_size", ["small", "normal", "large", "huge", 3]),
         ("bar", "size", ["large", "normal"])]
def knob_conf(slug, picks):
    th, a11y, anim, bar = {}, {}, {}, {}
    for sect, k, v in picks:
        {"theme": th, "a11y": a11y, "anim": anim, "bar": bar}[sect][k] = v
    schemes = []
    if slug not in ("ewe-dark", "ewe-light"): schemes = [SCHEMES[slug]]
    th.setdefault("scheme", slug)
    return conf(th, schemes, bar or None, a11y or None, anim or None)
for slug in ("ewe-dark", "ewe-light", "gruvbox-dark-medium", "solarized-light"):
    for sect, k, vals in KNOBS:
        for v in vals:
            case("knob %s %s.%s=%r" % (slug, sect, k, v), [[T, "show"], [T, "build", "--json", "{BOX}/t.json", "--css", "{BOX}/t.css"]],
                 knob_conf(slug, [(sect, k, v)]))
rnd = random.Random(11)
for i in range(60 if QUICK else 300):
    slug = rnd.choice(["ewe-dark", "ewe-light"] + list(SCHEMES))
    picks = [(s, k, rnd.choice(vals)) for s, k, vals in KNOBS if rnd.random() < 0.6 and k != "scheme"]
    case("combo %d %s" % (i, slug), [[T, "show"], [T, "scheme", "show"], [T, "preview", "--out", "{BOX}/p.html"]],
         knob_conf(slug, picks))

# B. the scheme verbs, through the real ewe-conf (state carried between commands)
N = "--no-hooks"
for f, extra in (("gruvbox.yaml", []), ("sol.yaml", []), ("flat.yaml", []), ("ov.yaml", []),
                 ("tokyo-night/colors.toml", []), ("catppuccin-palette.json", []),
                 ("catppuccin-palette.json", ["--flavour", "latte"]), ("catppuccin-palette.json", ["--flavour", "LATTE"]),
                 ("aco.yml", []), ("paper.yml", []), ("base16.json", []), ("weird.yaml", []),
                 ("light-omarchy/colors.toml", []), ("ewe-dark.yaml", ["--slug", "my-dark"]),
                 ("ewe-light.json", ["--name", "Mine light"]), ("ewe-light.yaml", [])):
    p = "{FX}/" + f
    case("import %s %s" % (f, " ".join(extra)), [
        [T, "scheme", N, "import", p] + extra,
        [T, "scheme", "list"],
        [T, "scheme", N, "import", p, "--apply", "--accent", "#7e9cd8"] + extra,
        [T, "show"], [T, "scheme", "show"],
        {"argv": [T, "scheme", "export"], "stdout_to": "{BOX}/exported.yaml"},
        [T, "scheme", N, "import", "{BOX}/exported.yaml", "--name", "Re imported"],
        [T, "scheme", "show", "re-imported"],
        [T, "scheme", N, "duplicate", "re-imported", "--name", "Third copy", "--apply"],
        [T, "scheme", N, "set", "accent", "#123abc"],
        [T, "scheme", N, "set", "base0a", "#ABCDEF"],
        [T, "scheme", N, "set", "base17", "#fedcba"],
        [T, "scheme", N, "set", "name", "  Renamed  "],
        [T, "scheme", N, "set", "variant", "light"],
        [T, "scheme", N, "set", "semantic", "off"],
        [T, "scheme", N, "set", "overrides.accent-text", "#00ff00"],
        [T, "scheme", N, "set", "overrides.on-status", "#ff00ff"],
        [T, "scheme", N, "set", "overrides.accent-text", "none"],
        [T, "scheme", N, "set", "overrides.nope", "#00ff00"],
        [T, "scheme", N, "set", "variant", "grey"],
        [T, "scheme", N, "set", "accent", "zz"],
        [T, "scheme", N, "set", "base0Z", "#000000"],
        [T, "scheme", N, "set", "colour", "#000000"],
        [T, "show"],
        [T, "scheme", N, "remove", "third-copy"],
        [T, "scheme", "list"],
        [T, "scheme", N, "apply", "accent"], [T, "show"],
        [T, "scheme", N, "apply", "nothing-here"],
    ])
case("builtins refuse change", [
    [T, "scheme", N, "set", "accent", "#ff0000"],
    [T, "scheme", N, "remove", "ewe-light"],
    [T, "scheme", N, "set", "overrides.accent-text", "#ff0000", "--slug", "ewe-light"],
    {"argv": [T, "scheme", "export", "ewe-light"], "stdout_to": "{BOX}/el.yaml"},
    [T, "scheme", N, "import", "{BOX}/el.yaml"],
    [T, "scheme", N, "import", "{BOX}/el.yaml", "--slug", "my-light"],
    [T, "scheme", "show", "my-light"],
    [T, "scheme", N, "duplicate", "ewe-dark", "--name", "My dark"],
    [T, "scheme", N, "duplicate", "ewe-dark", "--slug", "ewe-light"],
    [T, "scheme", N, "duplicate", "nothing"],
    [T, "scheme", N, "set", "accent", "#7e9cd8", "--slug", "my-dark"],
    [T, "scheme", "show", "my-dark"], [T, "scheme", "export", "my-dark"],
    [T, "scheme", "export", "nothing"], [T, "scheme", "show", "nothing"],
    [T, "scheme", N, "remove", "nothing"],
], conf({"accent": "#1b559c"}))
# the same verbs with ewe-conf's hooks on, inside a (shimmed) Hyprland session
case("scheme verbs with hooks", [
    [T, "scheme", "import", "{FX}/gruvbox.yaml", "--apply"],
    [T, "scheme", "set", "accent", "#123456"],
    [T, "scheme", "apply", "ewe-light"],
    [T, "scheme", "duplicate", "ewe-light", "--apply"],
    [T, "scheme", "remove", "ewe-light-copy"],
    [T, "scheme", "from-wallpaper", "--path", "{TREE}/design/system/assets/Wallpapers/ewe-dawn.jpg", "--apply"],
    [T, "show"]], conf({}), env={"HYPRLAND_INSTANCE_SIGNATURE": "sig-test"})
for f, extra in (("catppuccin-palette.json", ["--flavour", "frappe"]), ("catppuccin-no-crust.json", []),
                 ("partial.yaml", []), ("empty.yaml", []), ("bad.json", []), ("trailing.json", []),
                 ("unterminated.json", []), ("list.json", []), ("bad.toml", []), ("nonutf8.yaml", []),
                 ("gogh-badbg.yml", []), ("gogh-short.yml", []), ("short-omarchy/colors.toml", []), ("missing.yaml", []), ("", []),
                 ("gruvbox.yaml", ["--accent", "nope"]), ("gruvbox.yaml", ["--name", "ewe-dark"])):
    case("import error %s %s" % (f, " ".join(extra)),
         [[T, "scheme", N, "import", "{FX}/" + f] + extra, [T, "scheme", "list"]], conf({}))
case("import a directory", [[T, "scheme", N, "import", "{FX}/tokyo-night"]], conf({}))

# wallpapers
walls = sorted(os.listdir(TPY + "/design/system/assets/Wallpapers"))
for w in walls:
    if not w.endswith((".jpg", ".png")): continue
    p = "{TREE}/design/system/assets/Wallpapers/" + w
    case("wallpaper " + w, [
        [T, "scheme", N, "from-wallpaper", "--path", p, "--apply"], [T, "show"],
        [T, "scheme", N, "from-wallpaper", "--path", p, "--if-changed"],
        [T, "scheme", N, "from-wallpaper", "--path", p, "--light", "--name", "Light wall"], [T, "scheme", "show", "wallpaper"],
        [T, "scheme", N, "from-wallpaper", "--path", p, "--light", "--apply"], [T, "show"]], conf({}))
case("wallpaper from wallpapers.conf", [
    [T, "scheme", N, "from-wallpaper"], [T, "scheme", N, "from-wallpaper", "--apply"],
    [T, "scheme", N, "from-wallpaper", "--if-changed"], [T, "scheme", N, "from-wallpaper", "--path", "{BOX}/none.png"]],
    conf({}), files={"cfg/hypr/generated/wallpapers.conf":
        "# wallpapers\nfoo = bar\nDP-1 = \"{TREE}/design/system/assets/Wallpapers/ewe-meadow.jpg\"\n"})
case("no wallpaper", [[T, "scheme", N, "from-wallpaper"]], conf({}))
case("wallpaper not an image", [[T, "scheme", N, "from-wallpaper", "--path", "{FX}/gruvbox.yaml"]], conf({}))

# C. the command line
alt = conf({"scheme": "ewe-light", "accent": "#d86fb3", "corner": "small"})
cli = [[T], [T, "show", "legacy-look"], [T, "--conf", "{BOX}/alt.conf"], [T, "--conf", "{BOX}/alt.conf", "show"],
       [T, "show", "--conf", "{BOX}/alt.conf"], [T, "--conf={BOX}/alt.conf", "show"], [T, "--con", "{BOX}/alt.conf", "show"],
       [T, "--conf", "/dev/null", "show"], [T, "--conf", "{BOX}/missing.conf", "show"], [T, "--conf", "", "show"],
       [T, "--conf", "{BOX}/alt.conf", "build", "--json", "{BOX}/a.json", "--css", "/dev/null"],
       [T, "build", "--js", "{BOX}/b.json", "--cs", "{BOX}/b.css", "--sc", "ewe-light", "--se", "html"],
       [T, "build", "--json={BOX}/c.json", "--css={BOX}/c.css", "--scheme=gruvbox-dark-medium"],
       [T, "build", "--json", "/dev/null", "--css", "/dev/null"], [T, "build", "--css", "/dev/null", "--scheme", "ewe-light"],
       [T, "build", "--json", "/dev/null", "--css", "{BOX}/nodir/x.css"], [T, "build", "--json", "{BOX}/deep/er/d.json", "--css", "/dev/null"],
       [T, "build", "--scheme", "nothing", "--css", "/dev/null"], [T, "build", "--scheme", "", "--json", "/dev/null", "--css", "/dev/null"],
       [T, "check"], [T, "check", "--json", "{BOX}/a.json", "--css", "/dev/null"], [T, "check", "--json", "/dev/null"],
       [T, "check", "--json", "{BOX}/b.json", "--css", "{BOX}/b.css"],
       [T, "scheme", "--conf", "{BOX}/alt.conf", "list"], [T, "--conf", "{BOX}/alt.conf", "scheme", "list"],
       [T, "scheme"], [T, "scheme", "show", "ewe-light"], [T, "scheme", "export"],
       [T, "preview", "--out", "{BOX}/sp.html"], [T, "--", "show"],
       [T, "show", "a", "b"], [T, "bogus"], [T, "scheme", "bogus"], [T, "scheme", "apply"], [T, "scheme", "set", "accent"],
       [T, "build", "--json"], [T, "build", "--s", "x"], [T, "build", "--c", "x"], [T, "scheme", "list", "--no-hooks"],
       [T, "scheme", "--no-hooks=1", "list"], [T, "--bogus"], [T, "show", "--bogus"]]
case("command line", cli, conf({"scheme": "gruvbox-dark-medium"}, [SCHEMES["gruvbox-dark-medium"]]), files={"alt.conf": alt})
case("broken ewe.conf", [[T, "show"], [T, "scheme", "list"]], "schema = 1\n[desktop.theme\nscheme = 'x'\n")
case("no ewe.conf", [[T, "show"], [T, "build", "--json", "{BOX}/t.json", "--css", "{BOX}/t.css"]], None)
case("odd types in ewe.conf", [[T, "show"]],
     'schema = 1\ndesktop = 5\n')
case("odd theme section", [[T, "show"]],
     'schema = 1\n[desktop]\ntheme = "x"\nbar = 3\n[desktop.accessibility]\nreduce_motion = 1\ntext_scale = 115.0\n')
case("schemes not a list", [[T, "show"], [T, "scheme", "list"]],
     'schema = 1\n[desktop.theme]\nscheme = "x"\nschemes = "abc"\n')
case("user scheme under a built-in slug + duplicates + invalid", [[T, "show"], [T, "scheme", "list"]],
     conf({"scheme": "dup"}, [dict(SCHEMES["gruvbox-dark-medium"], slug="ewe-dark"),
                              dict(SCHEMES["gruvbox-dark-medium"], slug="dup", name="First"),
                              dict(SCHEMES["solarized-light"], slug="dup", name="Second"),
                              {"name": "Broken", "palette": {"base00": "#000000"}}]))
case("scheme = 5", [[T, "show"]], 'schema = 1\n[desktop.theme]\nscheme = 5\n[[desktop.theme.schemes]]\nname = "Five"\n'
     '[desktop.theme.schemes.palette]\n' + "".join('base%02X = "#%02x%02x%02x"\n' % (i, i * 10, i * 9, i * 8) for i in range(16)))

# F. what lands in the tree (serial: the trees are shared)
case("build into the tree", [[T, "build"], [T, "check"], [T, "preview"], [T, "build", "--css", "{TREE}/nodir/x.css"]],
     conf({"scheme": "ewe-light", "accent": "#62a8f5"}), serial=True)
case("build into the tree, defaults", [[T, "build"], [T, "check"]], conf({}), serial=True)

# G. the toolkits: colorscheme.sh against `ewe-theme toolkits`
SH = WORK + "/tree-py/dotfiles/quickshell/scripts"
def tk(name, conf_text, acc, shims=(), env=None, files=None, tokens_mode="engine", build=True):
    pre = [[T, "build", "--css", "/dev/null"]] if build else []
    acc_args = [acc] if acc is not None else []
    if tokens_mode == "file":
        rs_cmd = [T, "toolkits", "dark"] + acc_args + ["--tokens", "{BOX}/cfg/quickshell/theme-tokens.json"]
    else:
        rs_cmd = [T, "toolkits", "dark"] + acc_args
    pair = {"py": ["sh", SH + "/colorscheme.sh", "dark"] + acc_args, "rs": rs_cmd, "nostdout": True}
    case("toolkits " + name, pre + [pair], conf_text, files=files, env=env, shims=shims)
tk_schemes = ["ewe-dark", "ewe-light", "gruvbox-dark-medium", "solarized-light", "catppuccin-latte", "flat-light",
              "aco", "wall-ewe-flock-light", "random-3", "random-6"]
tk_accents = ["eeb407", "1b559c", "808080", "fe8019", None, "#7E9CD8", "zz12", "abc", "ffffff"]
for i, slug in enumerate(tk_schemes):
    scs = [] if slug.startswith("ewe-") else [SCHEMES[slug]]
    for j, acc in enumerate(tk_accents if not QUICK else tk_accents[:3]):
        c = conf({"scheme": slug, "accent": "#" + (acc or "eeb407").lstrip("#")[:6]}, scs)
        shims = [("helium",), ("fcitx5",), ("helium", "fcitx5"), ()][(i + j) % 4]
        env = {"HYPRLAND_INSTANCE_SIGNATURE": "sig-test"} if (i + j) % 3 == 0 else {}
        tk("%s %s %s %s" % (slug, acc, "+".join(shims), "session" if env else ""), c, acc, shims=shims, env=env,
           tokens_mode="file" if (i + j) % 2 else "engine")
ut = '{\n  "scheme": "ewe-light",\n  "cursorSize": 48,\n  "cursorColor": "white"\n}\n'
tk("cursor white/48 + asyar + ime + helium prefs", conf({"scheme": "ewe-light"}), "eeb407",
   shims=("helium", "fcitx5"), env={"HYPRLAND_INSTANCE_SIGNATURE": "sig-test", "FCITX5_REMOTE_EXIT": "1"},
   files={"cfg/quickshell/user-theme.json": ut, "data/org.asyar.app/.keep": "",
          "cfg/hypr/generated/ime.env": "XMODIFIERS=@im=fcitx\n",
          "cfg/net.imput.helium/Default/Preferences": json.dumps({"extensions": {"theme": {"id": "x"}, "y": 1}, "helium": {"browser": {"layout": 0}}, "n": 1.5, "big": 123456789012345678901234567890}),
          "cfg/net.imput.helium/Profile 1/Preferences": json.dumps({"default_search_provider_data": {"mirrored_template_url_data": {"short_name": "Mine", "prepopulate_id": 0}}}),
          "cfg/net.imput.helium/System Profile/Preferences": "{}",
          "cfg/net.imput.helium/Profile 2/Preferences": "not json"})
tk("cursor black/36, odd user-theme", conf({"scheme": "ewe-dark"}), "1b559c",
   files={"cfg/quickshell/user-theme.json": '{"cursorSize": 50, "cursorColor": "black"}\n'})
tk("STYLE=blacksheep helium", conf({"scheme": "ewe-dark"}), "62a8f5", shims=("helium",), env={"STYLE": "blacksheep"})
tk("no token file", conf({"scheme": "ewe-light"}), "eeb407", shims=("helium", "fcitx5"), tokens_mode="file", build=False)
tk("stale token file", conf({"scheme": "ewe-light"}), "eeb407", tokens_mode="file",
   files={"cfg/quickshell/theme-tokens.json": '{\n  "input": {\n    "accent": "#ff0000",\n    "variant": "light"\n  },\n  "color": {\n    "surface-base": "#ccabcdef",\n    "text-primary": "#123"\n  }\n}\n'}, build=False)
for slug in ("ewe-dark", "ewe-light", "gruvbox-dark-medium"):
    scs = [] if slug.startswith("ewe-") else [SCHEMES[slug]]
    for corner, ts in (("medium", 100), ("none", 130), ("large", 115)):
        c = conf({"scheme": slug, "corner": corner, "stroke": "thick" if ts == 130 else "thin"}, scs, a11y={"text_scale": ts})
        for remote in ("0", "1"):
            case("fcitx5-theme %s %s %s remote=%s" % (slug, corner, ts, remote),
                 [[T, "build", "--css", "/dev/null"],
                  {"py": ["bash", SH + "/fcitx5-theme.sh"], "rs": [T, "toolkits", "--only", "fcitx5", "--tokens", "{BOX}/cfg/quickshell/theme-tokens.json"], "nostdout": True},
                  {"py": ["bash", SH + "/fcitx5-theme.sh"], "rs": [T, "toolkits", "--only", "fcitx5"], "nostdout": True}],
                 c, shims=("fcitx5",), env={"FCITX5_REMOTE_EXIT": remote})

# ── running a case ─────────────────────────────────────────────────────────
def expand(s, box, tree):
    return s.replace("{T}", tree + "/bin/ewe-theme").replace("{BOX}", box).replace("{FX}", FX).replace("{TREE}", tree)

def run(c, impl, box):
    tree = TPY if impl == "py" else TRS
    shutil.rmtree(box, ignore_errors=True)
    for d in ("cfg/ewe", "home", "data", "state", "cache"): os.makedirs(box + "/" + d)
    if c["conf"] is not None: open(box + "/cfg/ewe/ewe.conf", "w").write(c["conf"])
    for rel, text in c["files"].items():
        os.makedirs(os.path.dirname(box + "/" + rel), exist_ok=True)
        open(box + "/" + rel, "w").write(expand(text, box, TPY))
    path = ":".join([SHIMS + "/base"] + [SHIMS + "/" + s for s in c["shims"]] + ["/usr/bin", "/bin"])
    env = {"PATH": path, "HOME": box + "/home", "XDG_CONFIG_HOME": box + "/cfg", "XDG_DATA_HOME": box + "/data",
           "XDG_STATE_HOME": box + "/state", "XDG_CACHE_HOME": box + "/cache", "LANG": "C.UTF-8",
           "SHIM_LOG": box + "/shim.log"}
    env.update(c["env"])
    if c["serial"]:
        shutil.copy(WORK + "/pristine-tokens.css", tree + "/design/tokens.css")
        for f in ("design/specimen.html", "nodir"):
            p = tree + "/" + f
            if os.path.isdir(p): shutil.rmtree(p)
            elif os.path.exists(p): os.remove(p)
    log = []
    for cmd in c["cmds"]:
        nostdout = isinstance(cmd, dict) and cmd.get("nostdout")
        stdout_to = cmd.get("stdout_to") if isinstance(cmd, dict) else None
        argv = cmd[impl] if isinstance(cmd, dict) and impl in cmd else (cmd["argv"] if isinstance(cmd, dict) else cmd)
        argv = [expand(a, box, tree) for a in argv]
        r = subprocess.run(argv, cwd=box, env=env, capture_output=True, timeout=300)
        out = r.stdout.decode("utf-8", "replace")
        if stdout_to: open(expand(stdout_to, box, tree), "w").write(out)
        shown = "<not compared>" if nostdout else out
        err = r.stderr.decode("utf-8", "replace") if r.returncode == 0 and not nostdout else ""
        log.append("$ %s\n%s%s\nexit %d" % (" ".join(cmd if isinstance(cmd, list) else cmd.get("argv", ["<pair>"])),
                                            shown, ("stderr: " + err) if err else "", r.returncode))
    snap = {}
    for root, dirs, files in os.walk(box):
        for f in files:
            p = os.path.join(root, f)
            snap[os.path.relpath(p, box)] = open(p, "rb").read() if not os.path.islink(p) else b"-> " + os.readlink(p).encode()
    if c["serial"]:
        for f in ("design/tokens.css", "design/specimen.html"):
            p = tree + "/" + f
            snap["TREE/" + f] = open(p, "rb").read() if os.path.exists(p) else b"<missing>"
    text = "\n".join(log).replace(TRS, TPY)
    snap = {k: v.replace(TRS.encode(), TPY.encode()) for k, v in snap.items()}
    return text, snap

def compare(i):
    c = CASES[i]
    box = WORK + "/boxes/%04d" % i
    a_log, a_snap = run(c, "py", box)
    b_log, b_snap = run(c, "rs", box)
    if not KEEP: shutil.rmtree(box, ignore_errors=True)
    problems = []
    if a_log != b_log:
        import difflib
        d = list(difflib.unified_diff(a_log.split("\n"), b_log.split("\n"), "python", "rust", lineterm="", n=1))
        problems.append("output differs:\n" + "\n".join(d[:30]))
    for k in sorted(set(a_snap) | set(b_snap)):
        if a_snap.get(k) != b_snap.get(k):
            if k not in a_snap or k not in b_snap:
                problems.append("file %s only in %s" % (k, "python" if k in a_snap else "rust"))
            else:
                import difflib
                d = list(difflib.unified_diff(a_snap[k].decode("utf-8", "replace").split("\n"),
                                              b_snap[k].decode("utf-8", "replace").split("\n"), "python", "rust", lineterm="", n=1))
                problems.append("file %s differs:\n%s" % (k, "\n".join(d[:20])))
    ncmd = len(c["cmds"])
    return i, problems, ncmd, len(a_snap)

KEEP = os.environ.get("PARITY_KEEP") == "1"
par = [i for i, c in enumerate(CASES) if not c["serial"]]
ser = [i for i, c in enumerate(CASES) if c["serial"]]
results = []
with ThreadPoolExecutor(max_workers=int(os.environ.get("PARITY_JOBS", "8"))) as ex:
    results.extend(ex.map(compare, par))
results.extend(compare(i) for i in ser)
failed = [(i, p) for i, p, _, _ in results if p]
ncmds = sum(n for _, _, n, _ in results)
nfiles = sum(f for _, _, _, f in results)
with open(WORK + "/report.txt", "w") as rep:
    for i, p in failed:
        rep.write("### %s\n%s\n\n" % (CASES[i]["name"], "\n".join(p)))
for i, p in failed[:15]:
    print("DIFF  %s\n      %s" % (CASES[i]["name"], p[0].replace("\n", "\n      ")[:1500]))
json.dump({"cases": len(CASES), "commands": ncmds, "files_compared": nfiles, "cases_differing": len(failed),
           "differing": [CASES[i]["name"] for i, _ in failed][:200]}, open(WORK + "/matrix.json", "w"))
print("matrix: %d cases, %d commands (each run by both), %d files compared, %d cases differ"
      % (len(CASES), ncmds, nfiles, len(failed)))
PY
PARITY_KEEP=$keep python3 "$work/driver.py" "$work" "$quick" || true
matrix=$(cat "$work/matrix.json")

# ── ewe's own checks, in both trees ────────────────────────────────────────
tests_json='"skipped"'
if [ "$skip_tests" = 0 ]; then
  # tree-rs: the two checks that exec the Python source read the engine's
  # records through `ewe-theme scheme show` instead (same assertions)
  python3 - "$work/tree-rs/tests/ewe-theme-test.sh" "$work/patched-ewe-theme-test.sh" <<'PY'
import sys
src = open(sys.argv[1], encoding="utf-8").read()
a = '''sys.argv=[\\"x\\"]; src=open(\\"bin/ewe-theme\\").read()
ns={\\"__file__\\": \\"bin/ewe-theme\\"}; exec(src.split(\\"# ═══ the accent ramp\\")[0], ns)
for slug in (\\"ewe-dark\\",\\"ewe-light\\"):
    a=json.load(open(\\"design/system/assets/Schemes/%s.json\\"%slug)); b=ns[\\"BUILTIN_BY_SLUG\\"][slug]'''
a2 = '''import subprocess
for slug in (\\"ewe-dark\\",\\"ewe-light\\"):
    a=json.load(open(\\"design/system/assets/Schemes/%s.json\\"%slug)); b=json.loads(subprocess.run([\\"bin/ewe-theme\\",\\"--conf\\",\\"/dev/null\\",\\"scheme\\",\\"show\\",slug],capture_output=True,text=True).stdout)[\\"scheme\\"]'''
b = '''sys.argv=[\\"x\\"]; src=open(\\"bin/ewe-theme\\").read()
ns={\\"__file__\\": \\"bin/ewe-theme\\"}; exec(src.split(\\"# ═══ one black, one white\\")[0], ns)
for b in ns[\\"BUILTIN_SCHEMES\\"]:'''
b2 = '''import subprocess
for b in [json.loads(subprocess.run([\\"bin/ewe-theme\\",\\"--conf\\",\\"/dev/null\\",\\"scheme\\",\\"show\\",s],capture_output=True,text=True).stdout)[\\"scheme\\"] for s in (\\"ewe-dark\\",\\"ewe-light\\")]:'''
assert src.count(a) == 1 and src.count(b) == 1, "ewe-theme-test.sh changed: update the two adapted checks"
open(sys.argv[2], "w", encoding="utf-8").write(src.replace(a, a2).replace(b, b2))
PY
  cp "$work/patched-ewe-theme-test.sh" "$work/tree-rs/tests/ewe-theme-test-rs.sh"
  cp "$work/patched-ewe-theme-test.sh" "$work/tree-py/tests/ewe-theme-test-rs.sh"
  chmod +x "$work"/tree-*/tests/ewe-theme-test-rs.sh
  mkdir -p "$work/testhome"
  runt() {  # runt <tree> <script> → "<exit> <pass> <fail>" ; output kept
    local log="$work/$(basename "$1")-$(basename "$2").log" rc=0
    (cd "$work/$1" && env -i PATH="$work/shims/base:/usr/bin:/bin" HOME="$work/testhome" LANG=C.UTF-8 \
       TMPDIR="$work" bash "$2") > "$log" 2>&1 || rc=$?
    local p f
    p=$(sed -n 's/^ewe-theme: \([0-9]*\) passed, \([0-9]*\) failed$/\1/p' "$log" | tail -1)
    f=$(sed -n 's/^ewe-theme: \([0-9]*\) passed, \([0-9]*\) failed$/\2/p' "$log" | tail -1)
    if [ -z "$p" ]; then
      p=$(sed -n 's/^\([0-9]*\) of \([0-9]*\) spec tokens on target.*/\1\/\2/p' "$log" | tail -1)
      [ -n "$p" ] || p=$(grep -c '^ok ' "$log" || true)
      f=$(grep -c '^\(FAIL\|DRIFT\|MISSING\)' "$log" || true)
    fi
    echo "$rc $p $f"
  }
  echo "== ewe's tests"
  tests_json='{'
  sep=''
  for tr in tree-py tree-rs; do
    for s in tests/ewe-theme-test.sh tests/ewe-theme-test-rs.sh design/check-spec.sh design/check-contrast.sh; do
      read -r rc p f < <(runt "$tr" "$s")
      printf '   %-8s %-30s exit %s  pass %s  fail %s\n' "$tr" "$s" "$rc" "$p" "$f"
      grep -E '^(FAIL|DRIFT|MISSING)' "$work/$tr-$(basename "$s").log" | sed 's/^/      /' | head -10 || true
      tests_json="$tests_json$sep\"$tr $s\": {\"exit\": $rc, \"pass\": \"$p\", \"fail\": \"$f\"}"
      sep=', '
    done
  done
  tests_json="$tests_json}"
fi

echo "== report: $work/report.txt"
echo "{\"ok\": $(python3 -c 'import json,sys; print("true" if json.loads(sys.argv[1])["cases_differing"] == 0 else "false")' "$matrix"), \"matrix\": $matrix, \"ewe_tests\": $tests_json}"
python3 -c 'import json,sys; sys.exit(0 if json.loads(sys.argv[1])["cases_differing"] == 0 else 1)' "$matrix"

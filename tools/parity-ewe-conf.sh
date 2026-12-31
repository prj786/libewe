#!/usr/bin/env bash
# parity-ewe-conf.sh — run ewe's ewe-conf test suites against an ewe-conf
# binary (RFC-016 phase 1c: the Rust port is held to the Python tool's tests).
#
#   tools/parity-ewe-conf.sh [--python] [--bin PATH] [--ewe DIR] [--keep]
#                            [--no-live-goldens] [--no-patch] [suite …]
#
# It copies the ewe checkout (the working tree, untracked files included,
# without .git) to a temp dir, swaps the Rust binary in as bin/ewe-conf (a
# COPY: the tool finds its siblings — ewe-theme, ewe-ime, ewe-auth,
# ewe-cloud — beside its own real path), and runs each suite there.
# --python runs the same suites against the Python tool as it is on disk:
# the baseline the Rust counts must match.
#
# Never the real session: HOME and every XDG_* dir are sandboxes, the machine
# id is a fixture, DBus/Wayland/Hyprland variables are unset, and logging
# no-op shims for hyprctl, systemctl, qs, notify-send and nmcli sit first on
# PATH (a suite that brings its own fakes puts them before these). Sync only
# ever talks to the suites' own mock servers on loopback.
#
# Four places reach into the Python source rather than run the CLI (the
# couplings the port report lists). In Rust mode they are patched, in the
# copy only (--no-patch runs without, to show what breaks):
#   * bin/ewe-mail runs `python3 bin/ewe-conf …` (sys.executable + the path)
#     — it runs the tool itself instead: the one-line fix ewe needs.
#   * ewe-conf-network-test.sh §7 writes a fixture file through the Python
#     module (load/dig/save, no validation) — it is pointed at the original
#     Python tool, kept beside the copy; the Rust binary still does the apply
#     that the checks are about.
#   * ewe-workspaces-test.sh §3–4 call gen_windowrules_lua, gen_keybinds_lua
#     and parse_keybinds_lua directly — replaced by the same checks through
#     the CLI (set → the generated file; import → the parsed keybinds).
#   * ewe-conf-untrusted-test.sh §2 and one line of §4 call the ssh and number
#     checks and the HTTP client of the Python module: §2 is left out (the
#     crate's own tests hold those), §4 asks the redirecting server through
#     the CLI.
#
# The roundtrip suite compares its output with the live machine's generated
# files when it finds them. They are COPIED (read-only) into the sandbox and
# handed over as EWE_TEST_GEN / EWE_TEST_QS; --no-live-goldens skips that.
#
# Output: one line per suite — exit code, ok and FAIL counts — and a summary.
# Each suite's full log is kept in the work dir (printed with --keep).
set -u
HERE="$(cd "$(dirname "$0")/.." && pwd)"
EWE="${EWE_CHECKOUT:-$HERE/../ewe}"
BIN=""
MODE=rust
KEEP=0
LIVE_GOLDENS=1
PATCH=1
SUITES=()
while [ $# -gt 0 ]; do
    case "$1" in
        --python) MODE=python ;;
        --bin) BIN="$2"; shift ;;
        --ewe) EWE="$2"; shift ;;
        --keep) KEEP=1 ;;
        --no-live-goldens) LIVE_GOLDENS=0 ;;
        --no-patch) PATCH=0 ;;
        -h|--help) sed -n '2,32p' "$0"; exit 0 ;;
        *) SUITES+=("$1") ;;
    esac
    shift
done
EWE="$(cd "$EWE" && pwd)" || { echo "no ewe checkout at $EWE" >&2; exit 2; }
[ -f "$EWE/bin/ewe-conf" ] || { echo "$EWE has no bin/ewe-conf" >&2; exit 2; }

if [ ${#SUITES[@]} -eq 0 ]; then
    SUITES=(
        ewe-conf-app-tables-test ewe-conf-companion-test ewe-conf-keys-test
        ewe-conf-merge-test ewe-conf-network-test ewe-conf-roundtrip
        ewe-conf-safe-test ewe-conf-sync-test ewe-conf-untrusted-test
        # the other suites that run bin/ewe-conf
        ewe-ime-test ewe-mail-test ewe-plugin-test ewe-remote-test
        ewe-startup-migration-test ewe-theme-test ewe-wallpaper-test
        ewe-workspaces-test
    )
fi

if [ "$MODE" = rust ] && [ -z "$BIN" ]; then
    ( cd "$HERE" && CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-6}" cargo build -q -p ewe-conf ) || { echo "cargo build failed" >&2; exit 2; }
    BIN="$HERE/target/debug/ewe-conf"
fi
if [ "$MODE" = rust ]; then
    BIN="$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")"
    [ -x "$BIN" ] || { echo "no binary at $BIN" >&2; exit 2; }
fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/ewe-conf-parity.XXXXXX")"
cleanup() { [ "$KEEP" = 1 ] && echo "work dir kept: $WORK" || rm -rf "$WORK"; }
trap cleanup EXIT
COPY="$WORK/ewe"
mkdir -p "$COPY" "$WORK/logs" "$WORK/shims" "$WORK/home" "$WORK/cfg" "$WORK/state" \
         "$WORK/data" "$WORK/cache" "$WORK/run" "$WORK/goldens/gen" "$WORK/goldens/qs"
chmod 700 "$WORK/run"
# the working tree as it is, untracked files included, without .git
tar -C "$EWE" --exclude=./.git --exclude='__pycache__' -cf - . | tar -C "$COPY" -xf -
cp "$EWE/bin/ewe-conf" "$WORK/ewe-conf.py"
if [ "$MODE" = rust ]; then
    rm -f "$COPY/bin/ewe-conf"
    cp "$BIN" "$COPY/bin/ewe-conf"
    chmod 755 "$COPY/bin/ewe-conf"
fi

# ── the couplings, patched in the copy (Rust mode only) ─────────────────────
if [ "$MODE" = rust ] && [ "$PATCH" = 1 ]; then
python3 - "$COPY/tests" "$WORK/ewe-conf.py" <<'PY' || { echo "patching the coupled suites failed (did a suite change?)" >&2; exit 2; }
import sys, pathlib
tests, py = pathlib.Path(sys.argv[1]), sys.argv[2]

def patch(name, old, new):
    p = (tests.parent / name) if "/" in name else (tests / name)
    s = p.read_text()
    if old not in s:
        sys.exit("%s: the block to patch is not there" % name)
    p.write_text(s.replace(old, new, 1))

# bin/ewe-mail: run the tool, not `python3 <the tool>`
patch("bin/ewe-mail",
      "subprocess.run([sys.executable, EWE_CONF, *args]",
      "subprocess.run([EWE_CONF, *args]")

# network §7: the fixture writer runs the ORIGINAL Python module
patch("ewe-conf-network-test.sh",
      'python3 - "$EC" <<\'PY\'\n# write the file the way a sync would bring it',
      'python3 - "%s" <<\'PY\'\n# write the file the way a sync would bring it' % py)

# workspaces §3: the window-rules generator, through the CLI
patch("ewe-workspaces-test.sh",
      '''rules=$(python3 -c "
from importlib.machinery import SourceFileLoader
m = SourceFileLoader('ewe_conf', 'bin/ewe-conf').load_module()
print(m.gen_windowrules_lua([{'class': 'kitty', 'workspace': 3}]))")''',
      '''rules=$(bin/ewe-conf set --no-hooks desktop.window_rules '[{"class": "kitty", "workspace": 3}]' >/dev/null && cat "$XDG_CONFIG_HOME/hypr/generated/windowrules.lua")''')

# workspaces §4: the keybinds generator and parser, through the CLI (set
# writes keybinds.lua; import parses it back, the old form appended)
patch("ewe-workspaces-test.sh",
      '''kb=$(python3 -c "
from importlib.machinery import SourceFileLoader
m = SourceFileLoader('ewe_conf', 'bin/ewe-conf').load_module()
out = m.gen_keybinds_lua([{'combo': 'SUPER + T', 'exec': 'kitty'}])
print(out)
old = 'hl.bind(\\"SUPER + Y\\", hl.dsp.exec_cmd(\\"nemo\\"))\\n'
print('PARSE', m.parse_keybinds_lua(out + old))")''',
      '''kb=$(bin/ewe-conf set --no-hooks desktop.keybinds '[{"combo": "SUPER + T", "exec": "kitty"}]' >/dev/null \\
  && cat "$XDG_CONFIG_HOME/hypr/generated/keybinds.lua" \\
  && printf 'hl.bind("SUPER + Y", hl.dsp.exec_cmd("nemo"))\\n' >> "$XDG_CONFIG_HOME/hypr/generated/keybinds.lua" \\
  && bin/ewe-conf import >/dev/null \\
  && bin/ewe-conf get desktop.keybinds | python3 -c "import json,sys; print('PARSE', json.load(sys.stdin))")''')

# untrusted §2: the Python module's own functions; §4: its HTTP client
name = "ewe-conf-untrusted-test.sh"
if (tests / name).exists():
    s = (tests / name).read_text()
    a, b = s.find("# ── 2 · "), s.find("# ── 3 · ")
    if not 0 < a < b:
        sys.exit("%s: section 2 is not there" % name)
    (tests / name).write_text(s[:a] + s[b:])
    patch(name, 'load("ewe-conf")._Nc(base + "/", ("u", "secret")).req("GET", "ewe.conf")\n', "")
    patch(name, 'python3 - "$HERE/bin" "$RPORT" <<',
          '''machine r
printf '{"server": "http://127.0.0.1:%s", "login_name": "tester"}\\n' "$RPORT" > "$WORK/r/config/ewe/cloud.json"
for v in sync-status pull "push --force" "sync --join --no-hooks"; do on r $v >"$WORK/redirect" 2>&1 || true; done
[ -s "$WORK/redirect" ] || no "sync said nothing to a redirect"
python3 - "$HERE/bin" "$RPORT" <<''')
PY
fi

# ── the sandbox every suite starts in ───────────────────────────────────────
for t in hyprctl systemctl qs notify-send nmcli; do
    printf '#!/bin/sh\necho "%s $*" >> "%s/shims.log"\nexit 0\n' "$t" "$WORK" > "$WORK/shims/$t"
    chmod +x "$WORK/shims/$t"
done
echo "machine-parity-0123456789" > "$WORK/machine-id"
if [ "$LIVE_GOLDENS" = 1 ]; then
    for f in animations.lua windowrules.lua wallpapers.conf input.lua user.lua; do
        [ -f "$HOME/.config/hypr/generated/$f" ] && cp "$HOME/.config/hypr/generated/$f" "$WORK/goldens/gen/"
    done
    [ -f "$HOME/.config/quickshell/user-theme.json" ] && cp "$HOME/.config/quickshell/user-theme.json" "$WORK/goldens/qs/"
fi

run_suite() {
    local s="$1" log="$WORK/logs/$1.log"
    [ -f "$COPY/tests/$s.sh" ] || { printf '%-28s %s\n' "$s" "missing"; return; }
    (
        cd "$COPY" || exit 99
        unset HYPRLAND_INSTANCE_SIGNATURE WAYLAND_DISPLAY DISPLAY DBUS_SESSION_BUS_ADDRESS \
              EWE_CONF_DRIVE_BASE EWE_CONF_TEST_TOKEN EWE_CONF_SSH_CONFIG EWE_IME_SELF
        export HOME="$WORK/home" XDG_CONFIG_HOME="$WORK/cfg" XDG_STATE_HOME="$WORK/state" \
               XDG_DATA_HOME="$WORK/data" XDG_CACHE_HOME="$WORK/cache" XDG_RUNTIME_DIR="$WORK/run" \
               EWE_CONF_MACHINE_ID_FILE="$WORK/machine-id" \
               EWE_TEST_GEN="$WORK/goldens/gen" EWE_TEST_QS="$WORK/goldens/qs" \
               PATH="$WORK/shims:$PATH"
        timeout 600 bash "tests/$s.sh"
    ) >"$log" 2>&1
    local rc=$?
    local oks fails tally
    # a suite either prints one line per check (ok … / FAIL …) or a tally
    # ("ewe-theme: 116 passed, 0 failed")
    tally=$(grep -oE '[0-9]+ passed, [0-9]+ failed' "$log" | tail -1)
    if [ -n "$tally" ]; then
        oks=${tally%% passed*}
        fails=${tally#*, }; fails=${fails%% failed}
    else
        oks=$(grep -cE '^(ok|PASS)\b' "$log")
        fails=$(grep -cE '^(FAIL|not ok)\b' "$log")
    fi
    printf '%-28s exit=%-3s ok=%-3s FAIL=%s\n' "$s" "$rc" "$oks" "$fails"
    echo "$s $rc $oks $fails" >> "$WORK/summary"
}

echo "ewe-conf parity — mode: $MODE${BIN:+ ($BIN)}$([ "$MODE" = rust ] && [ "$PATCH" = 0 ] && echo " UNPATCHED") — ewe: $EWE"
for s in "${SUITES[@]}"; do run_suite "$s"; done
[ "$KEEP" = 1 ] && echo "logs: $WORK/logs"
awk '{ if ($2 != 0) bad++ } END { printf "suites: %d, non-zero exits: %d\n", NR, bad + 0 }' "$WORK/summary"

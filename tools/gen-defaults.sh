#!/usr/bin/env bash
# Regenerate crates/ewe-tokens/defaults/ewe-{dark,light}.json with the real generator
# (ewe's bin/ewe-theme), so the built-in fallbacks are exactly what a fresh ewe writes.
# usage: tools/gen-defaults.sh [path/to/ewe checkout]   (default: ../ewe)
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
ewe=${1:-$here/../ewe}
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
for v in dark light; do
  mkdir -p "$tmp/$v/ewe"
  printf 'schema = 1\n[desktop.theme]\nscheme = "ewe-%s"\n' "$v" > "$tmp/$v/ewe/ewe.conf"
  XDG_CONFIG_HOME="$tmp/$v" python3 "$ewe/bin/ewe-theme" build --json "$tmp/ewe-$v.json" --css "$tmp/ewe-$v.css" >/dev/null
  python3 -c 'import json,sys; json.dump(json.load(open(sys.argv[1])), open(sys.argv[2],"w"), indent=1)' \
    "$tmp/ewe-$v.json" "$here/crates/ewe-tokens/defaults/ewe-$v.json"
done
echo '{"ok": true}'

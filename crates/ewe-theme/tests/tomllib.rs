//! The TOML reader against CPython's `tomllib`, document for document: the
//! same values (as JSON, dates as `str()`) and the same error message for
//! every document of a seed corpus and thousands of random mutations of it.
//! Skipped when `python3` is not installed.

use std::io::Write;
use std::process::{Command, Stdio};

use ewe_theme::py::{self, Value};

const SEEDS: &[&str] = &[
    r##"schema = 1

[desktop]
shell = "quickshell"

[desktop.theme]
scheme = "gruvbox-dark-medium"
accent = "#fe8019"
corner = "large"
bar_opacity = 80
app_blur = false

[[desktop.theme.schemes]]
name = "Gruvbox dark, medium"
slug = "gruvbox-dark-medium"
variant = "dark"
semantic = true
author = "Dawid Kurek (dawikur@gmail.com), morhetz (https://github.com/morhetz/gruvbox)"
source = "/tmp/gruvbox.yaml"

[desktop.theme.schemes.palette]
base00 = "#282828"
base01 = "#3c3836"
base0A = "#fabd2f"

[desktop.theme.schemes.overrides]
border-subtle = "#ff00ff"

[desktop.accessibility]
text_scale = 115
reduce_motion = true

[desktop.animations]
speed = 1.5
detail = { enabled = false, global = { ms = 300, curve = "snap" } }
"##,
    "a = 'lit\\eral'\nb = \"esc \\t \\u00e9 \\U0001F600 \\\\ \\\"\"\nc = \"\"\"\nmulti\\\n   line \"quoted\" \"\"\"\nd = '''\nraw ''multi'' '''\n",
    "n1 = +99\nn2 = -0\nn3 = 1_000\nh = 0xDEAD_beef\no = 0o755\nb = 0b1101\nf1 = 6.626e-34\nf2 = -1E+3\nf3 = 3.14_15\ni = inf\nj = -nan\nk = +inf\n",
    "d1 = 1979-05-27T07:32:00Z\nd2 = 1979-05-27 00:32:00.999999-07:00\nd3 = 1979-05-27\nt = 07:32:00\nt2 = 00:32:00.5\nbad = 2021-02-29\n",
    "[a.b.c]\nx = 1\n[a]\ny = 2\n[a.b]\nz = 3\n[[arr]]\nq = 1\n[[arr]]\nq = 2\n[arr.sub]\nr = 3\n",
    "p.q.r = 1\np.q.s = 2\n[p.t]\nu = 3\n\"quoted key\" = 4\n'lit key' = 5\n1234 = 6\n-_- = 7\n",
    "arr = [ 1, 2, # comment\n  3,\n]\nnested = [[1, 2], ['a'], [{x = 1}], []]\nempty = {}\n",
    "# only a comment\n\n   \n\t# indented\n",
    "a = 1 # trailing\nb = 'x' # c\n[t] # c\n",
];

#[test]
fn toml_reader_matches_tomllib() {
    let Ok(mut child) =
        Command::new("python3").args(["-I", "-c", PY]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()
    else {
        eprintln!("skip: no python3");
        return;
    };
    let seeds = Value::List(SEEDS.iter().map(|s| Value::from(*s)).collect());
    child.stdin.take().unwrap().write_all(py::dumps(&seeds).as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "python3 failed");
    let v = py::loads(&String::from_utf8(out.stdout).unwrap()).unwrap();
    let d = v.as_dict().unwrap();
    let (Some(Value::List(docs)), Some(Value::List(want))) = (d.get("docs"), d.get("out")) else {
        panic!("bad driver output")
    };
    let mut checked = 0;
    let mut bad = Vec::new();
    for (doc, w) in docs.iter().zip(want) {
        let doc = doc.as_str().unwrap();
        let w = w.as_dict().unwrap();
        let got = match ewe_theme::toml::parse(doc) {
            Ok(t) => ("ok", py::dumps(&Value::Dict(t))),
            Err(e) if e.decode => ("err", e.msg),
            Err(e) => ("other", e.msg),
        };
        let (k, v) = w.iter().next().unwrap();
        if k == "other" {
            continue;
        }
        checked += 1;
        if (k.as_str(), v.as_str().unwrap()) != (got.0, got.1.as_str()) {
            bad.push(format!("{doc:?}\n  tomllib: {k} {}\n  ours:    {} {}", v.as_str().unwrap(), got.0, got.1));
        }
    }
    assert!(bad.is_empty(), "{} of {checked} differ:\n{}", bad.len(), bad[..bad.len().min(10)].join("\n"));
    assert!(checked > 1000, "only {checked} documents checked");
}

const PY: &str = r##"
import json, random, sys, tomllib
seeds = json.load(sys.stdin)
docs = list(seeds)
rnd = random.Random(1)
alphabet = list("[]{}=.,'\"#\n \t\\abcxyz0123456789-_+:TZe")
for base in seeds:
    for _ in range(400):
        s = list(base)
        for _ in range(rnd.randint(1, 4)):
            i = rnd.randrange(len(s) + 1)
            op = rnd.random()
            if op < 0.4 and s: del s[min(i, len(s) - 1)]
            elif op < 0.8: s.insert(i, rnd.choice(alphabet))
            elif s: s[min(i, len(s) - 1)] = rnd.choice(alphabet)
        docs.append("".join(s))
out = []
for d in docs:
    try: out.append({"ok": json.dumps(tomllib.loads(d), default=str)})
    except tomllib.TOMLDecodeError as e: out.append({"err": str(e)})
    except Exception as e: out.append({"other": type(e).__name__})
json.dump({"docs": docs, "out": out}, sys.stdout)
"##;

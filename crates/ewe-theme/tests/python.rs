//! The CPython pieces `ewe_theme::py` reproduces, held to CPython itself on
//! random input: `float.__repr__`, `%.2f`/`%.3f`/`%g`, `math.hypot`, `**`,
//! `sum()`, `json.loads` (values and error messages), `str.strip`,
//! `str.splitlines` and the scheme `slugify`. Skipped without `python3`.

use std::io::Write;
use std::process::{Command, Stdio};

use ewe_theme::py::{self, Value};

fn python(script: &str, input: &str) -> Option<Value> {
    let mut child =
        Command::new("python3").args(["-I", "-c", script]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().ok()?;
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "python3 failed");
    Some(py::loads(&String::from_utf8(out.stdout).unwrap()).unwrap())
}

fn bits(v: &Value) -> f64 {
    match v {
        Value::Str(s) => f64::from_bits(u64::from_str_radix(s, 16).unwrap()),
        _ => panic!("not a bit pattern"),
    }
}

#[test]
fn numbers_match_cpython() {
    let Some(v) = python(NUMBERS, "") else {
        eprintln!("skip: no python3");
        return;
    };
    let Value::List(rows) = v else { panic!() };
    let mut n = 0;
    for r in &rows {
        let Value::List(r) = r else { panic!() };
        let (x, y) = (bits(&r[0]), bits(&r[1]));
        let s = |i: usize| r[i].as_str().unwrap().to_string();
        assert_eq!(py::float_repr(x), s(2), "repr {x:e}");
        assert_eq!(py::fmt_f(x, 2), s(3), "%.2f {x:e}");
        assert_eq!(py::fmt_f(x, 3), s(4), "%.3f {x:e}");
        assert_eq!(py::fmt_g(x), s(5), "%g {x:e}");
        assert_eq!(py::hypot(x, y).to_bits(), bits(&r[6]).to_bits(), "hypot({x:e}, {y:e})");
        let ax = x.abs();
        assert_eq!(py::pow(ax, 1.0 / 3.0).to_bits(), bits(&r[7]).to_bits(), "{ax:e} ** (1/3)");
        assert_eq!(py::pow(x, 3.0).to_bits(), bits(&r[8]).to_bits(), "{x:e} ** 3");
        assert_eq!(py::pow(ax, 2.4).to_bits(), bits(&r[9]).to_bits(), "{ax:e} ** 2.4");
        assert_eq!(py::fmod(x, 360.0).to_bits(), bits(&r[10]).to_bits(), "{x:e} % 360");
        assert_eq!(py::degrees(py::atan2(y, x)).to_bits(), bits(&r[11]).to_bits(), "degrees(atan2)");
        assert_eq!(py::round(x).to_bits(), bits(&r[12]).to_bits(), "round {x:e}");
        n += 1;
    }
    assert!(n >= 20000);
}

#[test]
fn sums_match_cpython() {
    let Some(Value::List(rows)) = python(SUMS, "") else { return };
    for r in rows {
        let Value::List(r) = r else { panic!() };
        let Value::List(xs) = &r[0] else { panic!() };
        let xs: Vec<f64> = xs.iter().map(bits).collect();
        assert_eq!(py::sum(&xs).to_bits(), bits(&r[1]).to_bits(), "sum {xs:?}");
    }
}

#[test]
fn json_loads_matches_cpython() {
    let Some(v) = python(JSON, "") else { return };
    let Value::List(rows) = v else { panic!() };
    let mut bad = Vec::new();
    for r in &rows {
        let Value::List(r) = r else { panic!() };
        let doc = r[0].as_str().unwrap();
        let want = r[1].as_str().unwrap();
        let got = match py::loads(doc) {
            Ok(v) => format!("ok {}", py::dumps(&v)),
            Err(e) => format!("err {e}"),
        };
        if got != want {
            bad.push(format!("{doc:?}\n  python: {want}\n  ours:   {got}"));
        }
    }
    assert!(bad.is_empty(), "{} of {} differ:\n{}", bad.len(), rows.len(), bad[..bad.len().min(8)].join("\n"));
}

#[test]
fn strings_match_cpython() {
    let Some(v) = python(STRINGS, "") else { return };
    let Value::List(rows) = v else { panic!() };
    for r in &rows {
        let Value::List(r) = r else { panic!() };
        let s = r[0].as_str().unwrap();
        assert_eq!(ewe_theme::engine::slugify(s), r[1].as_str().unwrap(), "slugify {s:?}");
        assert_eq!(py::strip(s), r[2].as_str().unwrap(), "strip {s:?}");
        let lines: Vec<Value> = py::splitlines(s).into_iter().map(Value::from).collect();
        assert_eq!(py::dumps(&Value::List(lines)), py::dumps(&r[3]), "splitlines {s:?}");
    }
}

const NUMBERS: &str = r##"
import json, math, random, struct
rnd = random.Random(3)
def b(x): return struct.pack(">d", x).hex()
def rx():
    k = rnd.random()
    if k < 0.25: return rnd.uniform(-1, 1)
    if k < 0.5: return rnd.uniform(-400, 400)
    if k < 0.6: return round(rnd.uniform(-10, 10), rnd.randint(0, 4))
    if k < 0.7: return rnd.randint(-1000, 1000) / 8
    if k < 0.8: return rnd.choice([0.0, -0.0, 1.0, 0.5, 2.5, 1e-5, 1e16, 1e15, 123456.789, 0.0625, 4.495, 1e-300])
    return math.ldexp(rnd.uniform(-1, 1), rnd.randint(-60, 60))
rows = []
for _ in range(20000):
    x, y = rx(), rx()
    ax, ay = abs(x), abs(y)
    rows.append([b(x), b(y), repr(x), "%.2f" % x, "%.3f" % x, "%g" % x, b(math.hypot(x, y)),
                 b(ax ** (1 / 3)), b(x ** 3), b(ax ** 2.4), b(x % 360), b(math.degrees(math.atan2(y, x))),
                 b(float(round(x)))])
print(json.dumps(rows))
"##;

const SUMS: &str = r##"
import json, random, struct
rnd = random.Random(5)
def b(x): return struct.pack(">d", x).hex()
rows = []
for _ in range(3000):
    xs = [rnd.choice([rnd.uniform(0, 100), rnd.uniform(-1e-3, 1e-3), 1e16, 0.1, 99.99999]) for _ in range(rnd.randint(1, 7))]
    rows.append([[b(x) for x in xs], b(sum(xs))])
print(json.dumps(rows))
"##;

const JSON: &str = r##"
import json, random
rnd = random.Random(9)
seeds = ['{"a": [1, 2.5, -3e2, true, false, null, "x\\u00e9\\n"], "b": {"c": {}}, "d": []}',
         '{"rosewater": {"name": "Rosewater", "hex": "#f5e0dc", "rgb": {"r": 245}}, "n": 1.0}',
         '[NaN, Infinity, -Infinity, 1E400, 12345678901234567890123, 0.1, "\\ud83d\\ude00"]',
         '  {"k": "v"}  ', '"str"', '{"a": 1, "a": 2}']
alphabet = list('{}[]:,"\\ \nabcdeftrunl0123456789.-+eE')
docs = list(seeds) + ["", " ", "{", "[", '{"a"', '{"a":', '{"a": 1,}', "[1,]", "[1 2]", '{"a" 1}', "01", "1.", "-", '"\\x"', '"\\u12"', '"ab', "﻿{}"]
for s0 in seeds:
    for _ in range(300):
        s = list(s0)
        for _ in range(rnd.randint(1, 3)):
            i = rnd.randrange(len(s) + 1)
            op = rnd.random()
            if op < 0.4 and s: del s[min(i, len(s) - 1)]
            elif op < 0.8: s.insert(i, rnd.choice(alphabet))
            elif s: s[min(i, len(s) - 1)] = rnd.choice(alphabet)
        docs.append("".join(s))
rows = []
for d in docs:
    try:
        v = json.loads(d)
        if any(0xd800 <= ord(c) <= 0xdfff for c in json.dumps(v, ensure_ascii=False)): continue
        rows.append([d, "ok " + json.dumps(v)])
    except json.JSONDecodeError as e:
        rows.append([d, "err " + str(e)])
    except RecursionError:
        pass
print(json.dumps(rows))
"##;

const STRINGS: &str = r##"
import json, random
rnd = random.Random(13)
def slugify(name):
    out = "".join(c.lower() if c.isalnum() else "-" for c in str(name)).strip("-")
    while "--" in out:
        out = out.replace("--", "-")
    return out or "scheme"
pool = ("abcXYZ019 -_.,!/" + "\t\n\r\x0b\x0c\x1c\x1d\x1e\x1f\x85   　"
        + "éÄßİıΣσςДжאابকिͅⒶÅǅ½²٣中文한ー\U0001F600")
rows = []
for _ in range(4000):
    s = "".join(rnd.choice(pool) for _ in range(rnd.randint(0, 12)))
    rows.append([s, slugify(s), s.strip(), s.splitlines()])
print(json.dumps(rows))
"##;

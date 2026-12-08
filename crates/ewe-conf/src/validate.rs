//! What `set` accepts: the few typed keys are normalised (an enum's case, a
//! hex colour, a dictionary list), anything else is stored as given. A
//! refusal is an answer (`bad-value`), never a half-themed desktop.

use crate::generate as gn;
use crate::py;
use crate::schema::{self, EnumValues};
use crate::value::{PyInt, R, Value};

/// `Ok(Ok(value))` accepted (maybe normalised), `Ok(Err(message))` refused,
/// `Err` where Python raised.
pub type Verdict = R<Result<Value, String>>;

const WORDS_ON: &[&str] = &["1", "true", "yes", "on"];
const WORDS_OFF: &[&str] = &["0", "false", "no", "off"];

fn words(v: &Value) -> String {
    py::strip(&v.py_str()).to_lowercase()
}

fn bool_of(v: &Value) -> Option<bool> {
    if let Value::Bool(b) = v {
        return Some(*b);
    }
    let s = words(v);
    if WORDS_ON.contains(&s.as_str()) {
        Some(true)
    } else if WORDS_OFF.contains(&s.as_str()) {
        Some(false)
    } else {
        None
    }
}

fn ime_id_ok(s: &str) -> bool {
    let b = s.strip_suffix('\n').unwrap_or(s);
    let n = b.chars().count();
    (1..=64).contains(&n) && b.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
}

fn engines_ok(v: &Value) -> bool {
    matches!(v, Value::List(l) if l.iter().all(|e| matches!(e, Value::Str(s) if ime_id_ok(s))))
}

fn dedup(l: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for x in l {
        if !out.iter().any(|y| y == x) {
            out.push(x.clone());
        }
    }
    out
}

fn validate_ime(key: &str, value: &Value) -> Result<Value, String> {
    const ENABLED: &str = "desktop.ime.enabled must be true or false";
    const ENGINES: &str = "desktop.ime.engines must be a list of input method names";
    if key == "desktop.ime.enabled" {
        return bool_of(value).map(Value::Bool).ok_or_else(|| ENABLED.into());
    }
    if key == "desktop.ime.engines" {
        return if engines_ok(value) {
            Ok(Value::List(dedup(value.as_list().expect("checked"))))
        } else {
            Err(ENGINES.into())
        };
    }
    let Value::Table(t) = value else { return Err("desktop.ime must be a table {enabled, engines}".into()) };
    let mut out = t.clone();
    if let Some(e) = t.get("enabled") {
        out.insert("enabled".into(), Value::Bool(bool_of(e).ok_or(ENABLED)?));
    }
    if let Some(e) = t.get("engines") {
        if !engines_ok(e) {
            return Err(ENGINES.into());
        }
        out.insert("engines".into(), Value::List(dedup(e.as_list().expect("checked"))));
    }
    Ok(Value::Table(out))
}

/// `^[a-z]{2,3}(_[A-Z]{2})?(-[A-Za-z0-9]{2,12})?$` (Python's `$`).
fn dict_name_ok(s: &str) -> bool {
    let b = s.strip_suffix('\n').unwrap_or(s);
    let lang = b.chars().take_while(char::is_ascii_lowercase).count();
    if !(2..=3).contains(&lang) {
        return false;
    }
    let mut rest = &b[lang..];
    if let Some(r) = rest.strip_prefix('_') {
        let region: String = r.chars().take(2).collect();
        if region.len() != 2 || !region.chars().all(|c| c.is_ascii_uppercase()) {
            return false;
        }
        rest = &r[2..];
    }
    if let Some(r) = rest.strip_prefix('-') {
        let n = r.chars().count();
        return (2..=12).contains(&n) && r.chars().all(|c| c.is_ascii_alphanumeric());
    }
    rest.is_empty()
}

/// `re.split(r"[\s,]+", s)` with the empty pieces dropped.
fn split_names(s: &str) -> Vec<Value> {
    s.split(|c: char| py::is_space(c) || c == ',').filter(|p| !p.is_empty()).map(Value::str).collect()
}

/// Check (and normalise) a value for `set <key> <value>`.
pub fn validate(key: &str, value: &Value) -> Verdict {
    if key == "desktop.animations.detail" {
        return Ok(Ok(gn::no_overshoot(Some(value)).unwrap_or(Value::Null)));
    }
    if matches!(key, "desktop.ime" | "desktop.ime.enabled" | "desktop.ime.engines") {
        return Ok(validate_ime(key, value));
    }
    if key == "network.ssh.hosts" {
        let Value::List(hosts) = value else { return Ok(Err("network.ssh.hosts must be a list of hosts".into())) };
        let mut out = Vec::new();
        for h in hosts {
            let t = h.as_table();
            let name = t.and_then(|t| t.get("host"));
            if let Some(Value::Str(n)) = name
                && !gn::ssh_text_ok(&Value::str(n.clone()))
            {
                return Ok(Err(format!("a host name must be one plain line: {}", py::str_repr(n))));
            }
            if let Some(Value::List(opts)) = t.and_then(|t| t.get("options")).filter(|o| o.truthy()) {
                for kv in opts {
                    if let Value::List(kv) = kv
                        && kv.len() == 2
                        && !gn::ssh_text_ok(&kv[1])
                    {
                        let n = name.map_or_else(|| "None".to_string(), Value::py_str);
                        return Ok(Err(format!("{n}: the value of {} is not one plain line", kv[0].py_str())));
                    }
                }
            }
            if let Some(c) = gn::ssh_host_clean(h) {
                out.push(Value::Table(c));
            }
        }
        return Ok(Ok(Value::List(out)));
    }
    if let Some(allowed) = schema::enum_values(key) {
        return Ok(match allowed {
            EnumValues::Int(vals) => {
                let list = vals.iter().map(i64::to_string).collect::<Vec<_>>().join(", ");
                match value.py_int()? {
                    Some(PyInt::Small(v)) if vals.contains(&v) => Ok(Value::Int(v)),
                    _ => Err(format!("{key} must be one of {list}")),
                }
            }
            EnumValues::Str(vals) => {
                let v = match value {
                    Value::Str(s) => py::strip(s).to_lowercase(),
                    _ => return Ok(Err(format!("{key} must be one of {}", vals.join(", ")))),
                };
                if vals.contains(&v.as_str()) {
                    Ok(Value::Str(v))
                } else {
                    Err(format!("{key} must be one of {}", vals.join(", ")))
                }
            }
        });
    }
    if key.starts_with("desktop.accessibility.")
        && ["reduce_motion", "reduce_transparency", "increase_contrast"].contains(&key.rsplit('.').next().unwrap_or(""))
    {
        return Ok(bool_of(value).map(Value::Bool).ok_or_else(|| format!("{key} must be true or false")));
    }
    if matches!(key, "desktop.theme.app_blur" | "desktop.theme.window_transparency") && !matches!(value, Value::Bool(_))
    {
        return Ok(bool_of(value).map(Value::Bool).ok_or_else(|| format!("{key} must be true or false")));
    }
    if key == "desktop.language.check_spelling" {
        return Ok(bool_of(value)
            .map(Value::Bool)
            .ok_or_else(|| "desktop.language.check_spelling must be true or false".into()));
    }
    if key == "desktop.language.spellcheck" {
        let list = match value {
            Value::Str(s) => split_names(s),
            Value::List(l) => l.clone(),
            _ => return Ok(Err("desktop.language.spellcheck must be a list of up to 16 dictionary names".into())),
        };
        if list.len() > 16 {
            return Ok(Err("desktop.language.spellcheck must be a list of up to 16 dictionary names".into()));
        }
        let mut out: Vec<Value> = Vec::new();
        for d in &list {
            match d {
                Value::Str(s) if dict_name_ok(s) => {
                    if !out.iter().any(|x| x == d) {
                        out.push(d.clone());
                    }
                }
                other => return Ok(Err(format!("not a dictionary name: {}", other.py_repr()))),
            }
        }
        return Ok(Ok(Value::List(out)));
    }
    if key == "remote.sharing" {
        return Ok(bool_of(value).map(Value::Bool).ok_or_else(|| "remote.sharing must be true or false".into()));
    }
    if key == "remote.port" {
        return Ok(match value.py_int()? {
            Some(PyInt::Small(v)) if (1024..=65535).contains(&v) => Ok(Value::Int(v)),
            _ => Err("remote.port must be 1024-65535".into()),
        });
    }
    if key == "desktop.theme.bar_opacity" {
        return Ok(match value.py_int()? {
            Some(PyInt::Small(v)) if (0..=100).contains(&v) => Ok(Value::Int(v)),
            _ => Err(format!("{key} must be 0-100")),
        });
    }
    if key == "desktop.theme.accent" {
        let mut h = py::strip(&value.py_str()).trim_start_matches('#').to_lowercase();
        if h.chars().count() == 3 {
            h = h.chars().flat_map(|c| [c, c]).collect();
        }
        if h.chars().count() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()) {
            return Ok(Err(format!("{key} must be a hex colour")));
        }
        return Ok(Ok(Value::Str(format!("#{h}"))));
    }
    Ok(Ok(value.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    fn v(key: &str, val: &str) -> Result<Value, String> {
        validate(key, &json::loads(val).unwrap_or_else(|| Value::str(val))).unwrap()
    }

    #[test]
    fn typed_keys_normalise_or_refuse() {
        assert_eq!(v("desktop.theme.corner", "\" Large \""), Ok(Value::str("large")));
        assert!(v("desktop.theme.corner", "huge").unwrap_err().ends_with("none, small, medium, large, round"));
        assert_eq!(v("desktop.accessibility.text_scale", "\"115\""), Ok(Value::Int(115)));
        assert_eq!(v("desktop.cursor.size", "36.9"), Ok(Value::Int(36)));
        assert!(v("desktop.cursor.size", "25").is_err());
        assert_eq!(v("desktop.theme.accent", "#ABC"), Ok(Value::str("#aabbcc")));
        assert_eq!(v("desktop.theme.accent", "\"ff8800\""), Ok(Value::str("#ff8800")));
        assert!(v("desktop.theme.accent", "#ggg").is_err());
        assert_eq!(v("desktop.theme.bar_opacity", "\"80\""), Ok(Value::Int(80)));
        assert!(v("desktop.theme.bar_opacity", "101").is_err());
        assert_eq!(v("desktop.language.check_spelling", "off"), Ok(Value::Bool(false)));
        assert!(v("desktop.language.check_spelling", "maybe").is_err());
        assert_eq!(
            v("desktop.language.spellcheck", r#"["en_US", "ka_GE", "en_US", "ro_RO-ante1993", "es"]"#),
            Ok(json::loads(r#"["en_US", "ka_GE", "ro_RO-ante1993", "es"]"#).unwrap())
        );
        assert_eq!(v("desktop.language.spellcheck", "en_US, de_DE"), Ok(json::loads(r#"["en_US", "de_DE"]"#).unwrap()));
        for bad in [r#"["en_US; rm -rf /"]"#, r#"["../x"]"#, r#"["EN"]"#, r#""en_US"x"#, "[null]"] {
            assert!(v("desktop.language.spellcheck", bad).is_err(), "{bad}");
        }
        assert_eq!(v("desktop.language.spellcheck", "[null]").unwrap_err(), "not a dictionary name: None");
        assert_eq!(v("safe.place", "\"Nextcloud\""), Ok(Value::str("nextcloud")));
        assert_eq!(v("remote.port", "\"4000\""), Ok(Value::Int(4000)));
        assert!(v("remote.port", "80").is_err());
        assert_eq!(
            v("desktop.ime.engines", r#"["pinyin", "mozc", "pinyin"]"#),
            Ok(json::loads(r#"["pinyin", "mozc"]"#).unwrap())
        );
        assert!(v("desktop.ime.engines", r#"["bad name"]"#).is_err());
        assert_eq!(
            v("desktop.ime", r#"{"enabled": "yes", "engines": []}"#),
            Ok(json::loads(r#"{"enabled": true, "engines": []}"#).unwrap())
        );
        assert_eq!(v("anything.else", "[1, 2]"), Ok(json::loads("[1, 2]").unwrap()));
    }

    #[test]
    fn ssh_hosts_refuse_new_lines() {
        assert!(
            v("network.ssh.hosts", r#"[{"host":"evil\nMatch all","options":[]}]"#)
                .unwrap_err()
                .starts_with("a host name must be one plain line: 'evil\\nMatch all'")
        );
        assert!(
            v("network.ssh.hosts", r#"[{"host":"ok","options":[["User","a\nProxyCommand sh"]]}]"#)
                .unwrap_err()
                .contains("the value of User")
        );
        let ok = v(
            "network.ssh.hosts",
            r#"[{"host":"ok","options":[["HostName","10.0.0.9"],["ProxyCommand","sh -c pwned"],["Port",2222]]}]"#,
        )
        .unwrap();
        assert_eq!(ok.py_repr(), "[{'host': 'ok', 'options': [['HostName', '10.0.0.9'], ['Port', '2222']]}]");
    }
}

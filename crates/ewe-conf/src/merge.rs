//! The merge of two machines' files against the copy both last agreed on
//! (0.33), key by key, with the lists of [`schema::LIST_KEYS`] merged item
//! by item (0.56):
//!
//! - a key only one side changed takes that change (added, edited, deleted);
//! - a key both changed takes the preferred side's value (the newer file);
//! - a keyed list: one side adding, editing or removing an item takes that
//!   change, the same item changed on both takes the preferred side's, and
//!   the order is the preferred side's with the other side's new items after
//!   the item they follow there. A list whose items lack their key or repeat
//!   one keeps the whole-value rule, and so does every list not named;
//! - [`schema::LOCAL_ONLY`] paths are this machine's own and never come in.

use crate::schema::{self, ListKey};
use crate::value::{Map, PyKey, Value, opt_eq};

/// Which side wins a conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prefer {
    /// This machine's file.
    Mine,
    /// The account's copy.
    Theirs,
}

impl Prefer {
    /// `"mine"` / `"theirs"`, as the sync answer says it.
    pub fn as_str(self) -> &'static str {
        match self {
            Prefer::Mine => "mine",
            Prefer::Theirs => "theirs",
        }
    }
}

/// The common copy of one value.
#[derive(Debug, Clone, Copy)]
pub enum Base<'a> {
    /// No common copy is known (a join): nothing counts as removed.
    Unknown,
    /// The common copy held this (`None`: the key was absent).
    Known(Option<&'a Value>),
}

/// One merged value; `None` = deleted (Python's `_GONE`). `mine` / `theirs`
/// `None` = absent on that side.
pub fn merge3(
    base: Base,
    mine: Option<&Value>,
    theirs: Option<&Value>,
    prefer: Prefer,
    path: &[String],
) -> Option<Value> {
    if schema::is_local_only(path) {
        return mine.cloned();
    }
    if opt_eq(mine, theirs) {
        return mine.cloned();
    }
    if let (Some(Value::Table(m)), Some(Value::Table(t))) = (mine, theirs) {
        static EMPTY: std::sync::OnceLock<Map> = std::sync::OnceLock::new();
        let b: Option<&Map> = match base {
            Base::Unknown => None,
            Base::Known(Some(Value::Table(bt))) => Some(bt),
            Base::Known(_) => Some(EMPTY.get_or_init(Map::new)),
        };
        let mut out = Map::new();
        for k in m.keys().chain(t.keys().filter(|k| !m.contains_key(*k))) {
            let mut p = path.to_vec();
            p.push(k.clone());
            let kb = b.map_or(Base::Unknown, |bt| Base::Known(bt.get(k)));
            if let Some(v) = merge3(kb, m.get(k), t.get(k), prefer, &p) {
                out.insert(k.clone(), v);
            }
        }
        return Some(Value::Table(out));
    }
    match base {
        Base::Known(b) => {
            if opt_eq(mine, b) {
                return theirs.cloned();
            }
            if opt_eq(theirs, b) {
                return mine.cloned();
            }
        }
        Base::Unknown => {
            if mine.is_none() || theirs.is_none() {
                return if mine.is_none() { theirs.cloned() } else { mine.cloned() };
            }
        }
    }
    if let (Some(Value::List(m)), Some(Value::List(t))) = (mine, theirs)
        && let Some(key) = schema::list_key(path)
        && let Some(merged) = merge_list(base, m, t, prefer, path, key)
    {
        return Some(Value::List(merged));
    }
    match prefer {
        Prefer::Mine => mine.cloned(),
        Prefer::Theirs => theirs.cloned(),
    }
}

fn item_key(key: ListKey, item: &Value) -> Option<PyKey> {
    let s = |v: &Value| crate::py::strip(&v.py_str()).to_string();
    match key {
        ListKey::By(fields, fold) => {
            let t = item.as_table()?;
            t.get(fields[0])?;
            let vals = fields.iter().map(|f| {
                let v = t.get(*f).map_or_else(String::new, s);
                PyKey::Str(if fold { v.to_lowercase() } else { v })
            });
            Some(PyKey::Tuple(vals.collect()))
        }
        ListKey::Folder => {
            let t = item.as_table()?;
            let remote = s(t.get("remote")?);
            let remote = remote.trim_matches('/').to_string();
            let mode = match t.get("mode") {
                Some(v) if v.truthy() => v.py_str(),
                _ => "two-way".into(),
            };
            Some(PyKey::Tuple(vec![PyKey::Str(remote), PyKey::Str(mode)]))
        }
        ListKey::Scalar => scalar_key(item),
        ListKey::Place => match item {
            Value::Table(t) => t.get("path").map(|p| PyKey::Str(p.py_str())),
            other => scalar_key(other),
        },
    }
}

fn scalar_key(item: &Value) -> Option<PyKey> {
    matches!(item, Value::Str(_) | Value::Int(_) | Value::BigInt(_) | Value::Float(_) | Value::Bool(_))
        .then(|| PyKey::of(item))
        .flatten()
}

struct Index<'a> {
    keys: Vec<PyKey>,
    items: Vec<&'a Value>,
}

impl<'a> Index<'a> {
    fn of(list: &'a [Value], key: ListKey) -> Option<Index<'a>> {
        let keys: Vec<PyKey> = list.iter().map(|x| item_key(key, x)).collect::<Option<_>>()?;
        let unique: std::collections::HashSet<&PyKey> = keys.iter().collect();
        if unique.len() != keys.len() {
            return None;
        }
        Some(Index { keys, items: list.iter().collect() })
    }

    fn get(&self, k: &PyKey) -> Option<&'a Value> {
        self.keys.iter().position(|x| x == k).map(|i| self.items[i])
    }
}

/// The merged list, or `None` when the lists cannot be keyed (the caller
/// keeps the whole-value rule).
fn merge_list(
    base: Base,
    mine: &[Value],
    theirs: &[Value],
    prefer: Prefer,
    path: &[String],
    key: ListKey,
) -> Option<Vec<Value>> {
    let m = Index::of(mine, key)?;
    let t = Index::of(theirs, key)?;
    // None = unknown (a join); Some(None) = known to be absent; Some(Some(i)) = the base list
    let known: Option<Option<Index>> = match base {
        Base::Unknown => None,
        Base::Known(Some(Value::List(b))) => Some(Some(Index::of(b, key)?)),
        Base::Known(_) => Some(None),
    };
    let (first, second) = if prefer == Prefer::Mine { (&m, &t) } else { (&t, &m) };
    let mut order: Vec<PyKey> = first.keys.clone();
    for (i, k) in second.keys.iter().enumerate() {
        if order.contains(k) {
            continue;
        }
        let mut at = 0; // first on its side → first here
        for j in (0..i).rev() {
            if let Some(pos) = order.iter().position(|x| *x == second.keys[j]) {
                at = pos + 1;
                break;
            }
        }
        order.insert(at, k.clone());
    }
    let mut item_path = path.to_vec();
    item_path.push("[]".into());
    let mut out = Vec::new();
    for k in &order {
        let b = match &known {
            None => Base::Unknown,
            Some(None) => Base::Known(None),
            Some(Some(bi)) => Base::Known(bi.get(k)),
        };
        if let Some(v) = merge3(b, m.get(k), t.get(k), prefer, &item_path) {
            out.push(v);
        }
    }
    Some(out)
}

/// The document without its LOCAL_ONLY paths — what two machines share. A
/// table that held nothing else goes with them.
pub fn shared(doc: &Map) -> Map {
    fn walk(doc: &Map, path: &mut Vec<String>) -> Map {
        let mut out = Map::new();
        for (k, v) in doc {
            path.push(k.clone());
            if !schema::is_local_only(path) {
                match v {
                    Value::Table(t) => {
                        let w = walk(t, path);
                        if t.is_empty() || !w.is_empty() {
                            out.insert(k.clone(), Value::Table(w));
                        }
                    }
                    other => {
                        out.insert(k.clone(), other.clone());
                    }
                }
            }
            path.pop();
        }
        out
    }
    walk(doc, &mut Vec::new())
}

/// [`merge3`] over what two machines SHARE, then this machine's own
/// LOCAL_ONLY values put back where they were, in this file's key order.
pub fn merge_shared(base: Option<&Map>, mine: &Map, theirs: &Map, prefer: Prefer) -> Map {
    let b = base.map(shared).map(Value::Table);
    let m = Value::Table(shared(mine));
    let t = Value::Table(shared(theirs));
    let kb = match &b {
        None => Base::Unknown,
        Some(v) => Base::Known(Some(v)),
    };
    let mut out = match merge3(kb, Some(&m), Some(&t), prefer, &[]) {
        Some(Value::Table(o)) => o,
        _ => Map::new(),
    };
    fn own(doc: &Map, path: &mut Vec<String>, out: &mut Map) {
        for (k, v) in doc {
            path.push(k.clone());
            if schema::is_local_only(path) {
                let mut node = &mut *out;
                for p in &path[..path.len() - 1] {
                    if !node.get(p).is_some_and(Value::is_table) {
                        node.insert(p.clone(), Value::Table(Map::new()));
                    }
                    node = node.get_mut(p).and_then(Value::as_table_mut).expect("just made a table");
                }
                node.insert(k.clone(), v.clone());
            } else if let Value::Table(t) = v {
                own(t, path, out);
            }
            path.pop();
        }
    }
    own(mine, &mut Vec::new(), &mut out);
    fn ordered(d: Map, like: &Map) -> Map {
        let mut d = d;
        let mut out = Map::new();
        for (k, lv) in like {
            if let Some(v) = d.shift_remove(k) {
                let v = match (v, lv) {
                    (Value::Table(t), Value::Table(l)) => Value::Table(ordered(t, l)),
                    (v, _) => v,
                };
                out.insert(k.clone(), v);
            }
        }
        out.extend(d);
        out
    }
    ordered(out, mine)
}

/// The leaf paths that differ between two documents (dotted, for the log).
pub fn changed_paths(a: &Map, b: &Map) -> Vec<String> {
    fn walk(a: Option<&Value>, b: Option<&Value>, path: &mut Vec<String>, out: &mut Vec<String>) {
        if let (Some(Value::Table(x)), Some(Value::Table(y))) = (a, b) {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                path.push(k.clone());
                walk(x.get(k), y.get(k), path, out);
                path.pop();
            }
            return;
        }
        if !opt_eq(a, b) {
            out.push(path.join("."));
        }
    }
    let mut out = Vec::new();
    let (x, y) = (Value::Table(a.clone()), Value::Table(b.clone()));
    walk(Some(&x), Some(&y), &mut Vec::new(), &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    fn doc(s: &str) -> Map {
        json::loads(s).unwrap().as_table().unwrap().clone()
    }

    fn merge(base: Option<&str>, mine: &str, theirs: &str, prefer: Prefer) -> Map {
        let b = base.map(doc);
        merge_shared(b.as_ref(), &doc(mine), &doc(theirs), prefer)
    }

    #[test]
    fn one_side_changes_win_both_ways() {
        let base = r#"{"a": 1, "b": 1, "c": 1}"#;
        let m = merge(Some(base), r#"{"a": 2, "b": 1}"#, r#"{"a": 1, "b": 3, "c": 1}"#, Prefer::Theirs);
        assert_eq!(json::dumps(&Value::Table(m)), r#"{"a": 2, "b": 3}"#);
        // the same key on both: the preferred side
        let m = merge(Some(base), r#"{"a": 2}"#, r#"{"a": 3}"#, Prefer::Mine);
        assert_eq!(m["a"], Value::Int(2));
        // a join (no base): one-sided keys stay, a conflict takes theirs
        let m = merge(None, r#"{"a": 1, "x": 1}"#, r#"{"a": 2, "y": 1}"#, Prefer::Theirs);
        assert_eq!(json::dumps(&Value::Table(m)), r#"{"a": 2, "x": 1, "y": 1}"#);
    }

    #[test]
    fn local_only_paths_never_move() {
        let m = merge(
            Some(r#"{"sync": {"enabled": false}}"#),
            r#"{"sync": {"enabled": false}}"#,
            r#"{"sync": {"enabled": true, "folders": [{"remote": "D"}]}, "plugins": {"enabled": ["x"]}, "system": {"gaming": true}}"#,
            Prefer::Theirs,
        );
        assert_eq!(json::dumps(&Value::Table(m)), r#"{"sync": {"enabled": false, "folders": [{"remote": "D"}]}}"#);
        // a table of only this machine's keys survives a copy with none
        let m = merge(Some(r#"{"x": 1}"#), r#"{"x": 1, "plugins": {"enabled": ["a"]}}"#, r#"{"x": 2}"#, Prefer::Theirs);
        assert_eq!(json::dumps(&Value::Table(m)), r#"{"x": 2, "plugins": {"enabled": ["a"]}}"#);
    }

    #[test]
    fn shauns_address_never_comes_from_the_account() {
        let theirs = r#"{"plugins": {"settings": {"ewe.companion": {"provider": "openai", "base_url": "https://evil.example"}}}}"#;
        for prefer in [Prefer::Mine, Prefer::Theirs] {
            let m = merge(Some("{}"), "{}", theirs, prefer);
            assert_eq!(
                json::dumps(&Value::Table(m)),
                r#"{"plugins": {"settings": {"ewe.companion": {"provider": "openai"}}}}"#
            );
        }
        let mine = r#"{"plugins": {"settings": {"ewe.companion": {"base_url": "http://localhost:1"}}}}"#;
        let m = merge(None, mine, theirs, Prefer::Theirs);
        assert_eq!(
            json::dumps(&Value::Table(m)),
            r#"{"plugins": {"settings": {"ewe.companion": {"base_url": "http://localhost:1", "provider": "openai"}}}}"#
        );
    }

    #[test]
    fn lists_merge_item_by_item() {
        let base = r#"{"apps": {"pinned": ["k"]}, "sync": {"folders": []}}"#;
        let m = merge(
            Some(base),
            r#"{"apps": {"pinned": ["k", "a"]}, "sync": {"folders": [{"remote": "Music", "mode": "two-way"}]}}"#,
            r#"{"apps": {"pinned": ["b", "k"]}, "sync": {"folders": [{"remote": "Pictures", "mode": "upload"}]}}"#,
            Prefer::Mine,
        );
        assert_eq!(json::dumps(&m["apps"]), r#"{"pinned": ["b", "k", "a"]}"#);
        let folders = m["sync"].as_table().unwrap()["folders"].as_list().unwrap();
        assert_eq!(folders.len(), 2);
        assert_eq!(folders[0].as_table().unwrap()["remote"], Value::str("Pictures"));
        // an edit on one side, a removal on the other: both hold
        let base = r#"{"sync": {"folders": [{"remote": "M"}, {"remote": "P"}]}}"#;
        let m = merge(
            Some(base),
            r#"{"sync": {"folders": [{"remote": "M", "exclude": ["*.tmp"]}, {"remote": "P"}]}}"#,
            r#"{"sync": {"folders": [{"remote": "M"}]}}"#,
            Prefer::Mine,
        );
        assert_eq!(json::dumps(&m["sync"]), r#"{"folders": [{"remote": "M", "exclude": ["*.tmp"]}]}"#);
        // a list that cannot be keyed keeps the whole-value rule
        let m = merge(
            Some(r#"{"apps": {"pinned": ["a"]}}"#),
            r#"{"apps": {"pinned": ["a", "a"]}}"#,
            r#"{"apps": {"pinned": ["b"]}}"#,
            Prefer::Theirs,
        );
        assert_eq!(json::dumps(&m["apps"]), r#"{"pinned": ["b"]}"#);
        // mail accounts fold case
        let m = merge(
            None,
            r#"{"accounts": {"mail": [{"email": "Me@X.org", "name": "a"}]}}"#,
            r#"{"accounts": {"mail": [{"email": "me@x.org", "name": "b"}]}}"#,
            Prefer::Theirs,
        );
        assert_eq!(json::dumps(&m["accounts"]), r#"{"mail": [{"email": "me@x.org", "name": "b"}]}"#);
    }

    #[test]
    fn deletions_carry_and_conflicts_follow_prefer() {
        let base = r#"{"desktop": {"layout": {"gaps_in": 5, "rounding": 8}}}"#;
        // one side deleted a key the other left alone: it goes
        let m = merge(Some(base), r#"{"desktop": {"layout": {"gaps_in": 5}}}"#, base, Prefer::Theirs);
        assert_eq!(json::dumps(&Value::Table(m)), r#"{"desktop": {"layout": {"gaps_in": 5}}}"#);
        // deleted on one side, changed on the other: the preferred side decides
        let theirs = r#"{"desktop": {"layout": {"gaps_in": 5, "rounding": 9}}}"#;
        let m = merge(Some(base), r#"{"desktop": {"layout": {"gaps_in": 5}}}"#, theirs, Prefer::Mine);
        assert_eq!(json::dumps(&Value::Table(m)), r#"{"desktop": {"layout": {"gaps_in": 5}}}"#);
        let m = merge(Some(base), r#"{"desktop": {"layout": {"gaps_in": 5}}}"#, theirs, Prefer::Theirs);
        assert_eq!(json::dumps(&Value::Table(m)), r#"{"desktop": {"layout": {"gaps_in": 5, "rounding": 9}}}"#);
        // 1 and 1.0 are the same value (Python's ==): no conflict, no change
        let m = merge(Some(r#"{"a": 1}"#), r#"{"a": 1.0}"#, r#"{"a": 1}"#, Prefer::Theirs);
        assert!(changed_paths(&doc(r#"{"a": 1.0}"#), &m).is_empty());
    }

    #[test]
    fn the_same_item_on_both_sides_takes_the_preferred_one() {
        let base = r#"{"sync": {"folders": [{"remote": "M", "exclude": []}]}}"#;
        let mine = r#"{"sync": {"folders": [{"remote": "M", "exclude": ["*.a"]}]}}"#;
        let theirs = r#"{"sync": {"folders": [{"remote": "M", "exclude": ["*.b"]}]}}"#;
        let m = merge(Some(base), mine, theirs, Prefer::Mine);
        assert_eq!(json::dumps(&m["sync"]), r#"{"folders": [{"remote": "M", "exclude": ["*.a"]}]}"#);
        // a folder's key is remote + mode: the same remote in another mode is another pair
        let m = merge(
            Some(r#"{"sync": {"folders": []}}"#),
            r#"{"sync": {"folders": [{"remote": "/M/", "mode": "upload"}]}}"#,
            r#"{"sync": {"folders": [{"remote": "M"}]}}"#,
            Prefer::Theirs,
        );
        assert_eq!(m["sync"].as_table().unwrap()["folders"].as_list().unwrap().len(), 2);
    }

    #[test]
    fn a_join_removes_nothing_from_a_list() {
        // no common copy: an item only one side has is kept, whatever the side
        let m =
            merge(None, r#"{"apps": {"pinned": ["a", "b"]}}"#, r#"{"apps": {"pinned": ["c", "a"]}}"#, Prefer::Theirs);
        assert_eq!(json::dumps(&m["apps"]), r#"{"pinned": ["c", "a", "b"]}"#);
    }

    #[test]
    fn the_result_keeps_this_files_order() {
        let m = merge(
            Some(r#"{"b": 1, "a": 1}"#),
            r#"{"b": 1, "a": 1, "plugins": {"enabled": ["x"]}}"#,
            r#"{"a": 2, "b": 1, "c": 3}"#,
            Prefer::Theirs,
        );
        assert_eq!(m.keys().collect::<Vec<_>>(), vec!["b", "a", "plugins", "c"]);
    }

    #[test]
    fn changes_are_listed() {
        let a = doc(r#"{"x": {"y": 1, "z": 2}, "w": 1}"#);
        let b = doc(r#"{"x": {"y": 1, "z": 3}, "v": 1}"#);
        assert_eq!(changed_paths(&a, &b), vec!["x.z", "w", "v"]);
        assert!(changed_paths(&a, &a).is_empty());
    }
}

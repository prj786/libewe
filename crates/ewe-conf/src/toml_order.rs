//! The order Python's `tomllib` gives a document's keys: each table's keys
//! in the order they were first CREATED — by a key line, a dotted key, or a
//! header that passes through the table. The `toml` crate instead moves a
//! table that gets its own header late (`[[apps.startup]]` … `[apps]`) to
//! that header's place. The file's key order is the order every write keeps,
//! so a hand-edited file must read the way it always did: the values and
//! the validation come from the `toml` crate, the order from this one pass
//! over the parser's events.

use std::collections::HashMap;

use toml_parser::decoder::Encoding;
use toml_parser::parser::EventReceiver;
use toml_parser::{ErrorSink, Raw, Source, Span};

use crate::value::{Map, Value};

/// One step to a table: a key, or an element of an array of tables.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Seg {
    Key(String),
    Idx(usize),
}

#[derive(Default)]
struct Rx<'s> {
    text: &'s str,
    depth: usize,
    header: Option<bool>,
    keys: Vec<String>,
    cur: Vec<Seg>,
    orders: HashMap<Vec<Seg>, Vec<String>>,
    aot: HashMap<Vec<Seg>, usize>,
}

impl Rx<'_> {
    fn touch(&mut self, table: &[Seg], key: &str) {
        let o = self.orders.entry(table.to_vec()).or_default();
        if !o.iter().any(|k| k == key) {
            o.push(key.to_string());
        }
    }

    /// Walk `keys` from the root, touching each table on the way; an array
    /// of tables on the way means its last element.
    fn walk_header(&mut self, keys: &[String]) -> Vec<Seg> {
        let mut path = Vec::new();
        for k in keys {
            self.touch(&path.clone(), k);
            path.push(Seg::Key(k.clone()));
            if let Some(n) = self.aot.get(&path) {
                path.push(Seg::Idx(n.saturating_sub(1)));
            }
        }
        path
    }
}

impl EventReceiver for Rx<'_> {
    fn std_table_open(&mut self, _: Span, _: &mut dyn ErrorSink) {
        self.header = Some(false);
        self.keys.clear();
    }

    fn std_table_close(&mut self, _: Span, _: &mut dyn ErrorSink) {
        let keys = std::mem::take(&mut self.keys);
        self.cur = self.walk_header(&keys);
        self.header = None;
    }

    fn array_table_open(&mut self, _: Span, _: &mut dyn ErrorSink) {
        self.header = Some(true);
        self.keys.clear();
    }

    fn array_table_close(&mut self, _: Span, _: &mut dyn ErrorSink) {
        let mut keys = std::mem::take(&mut self.keys);
        self.header = None;
        let Some(last) = keys.pop() else { return };
        let mut path = self.walk_header(&keys);
        self.touch(&path.clone(), &last);
        path.push(Seg::Key(last));
        let n = self.aot.entry(path.clone()).or_default();
        *n += 1;
        let i = *n - 1;
        path.push(Seg::Idx(i));
        self.cur = path;
    }

    fn inline_table_open(&mut self, _: Span, _: &mut dyn ErrorSink) -> bool {
        self.depth += 1;
        true
    }

    fn inline_table_close(&mut self, _: Span, _: &mut dyn ErrorSink) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn array_open(&mut self, _: Span, _: &mut dyn ErrorSink) -> bool {
        self.depth += 1;
        true
    }

    fn array_close(&mut self, _: Span, _: &mut dyn ErrorSink) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn simple_key(&mut self, span: Span, kind: Option<Encoding>, _: &mut dyn ErrorSink) {
        if self.header.is_none() && self.depth > 0 {
            return;
        }
        let raw = Raw::new_unchecked(&self.text[span.start()..span.end()], kind, span);
        let mut key = String::new();
        raw.decode_key(&mut key, &mut ());
        self.keys.push(key);
    }

    fn key_val_sep(&mut self, _: Span, _: &mut dyn ErrorSink) {
        if self.depth > 0 || self.header.is_some() {
            return;
        }
        let keys = std::mem::take(&mut self.keys);
        let mut path = self.cur.clone();
        for k in &keys {
            self.touch(&path.clone(), k);
            path.push(Seg::Key(k.clone()));
        }
    }
}

/// Re-order a parsed document (`toml` crate) into tomllib's order. Tables
/// the pass did not see (inline tables) keep the order they have, which is
/// already the written one.
pub fn tomllib_order(text: &str, doc: Map) -> Map {
    let source = Source::new(text);
    let tokens: Vec<_> = source.lex().collect();
    let mut rx = Rx { text, ..Rx::default() };
    let mut errors: Vec<toml_parser::ParseError> = Vec::new();
    toml_parser::parser::parse_document(&tokens, &mut rx, &mut errors);
    reorder(doc, &mut Vec::new(), &rx.orders)
}

fn reorder(mut t: Map, path: &mut Vec<Seg>, orders: &HashMap<Vec<Seg>, Vec<String>>) -> Map {
    let mut out = Map::new();
    if let Some(order) = orders.get(path.as_slice()) {
        for k in order {
            if let Some(v) = t.shift_remove(k) {
                out.insert(k.clone(), v);
            }
        }
    }
    out.extend(t);
    for (k, v) in out.iter_mut() {
        path.push(Seg::Key(k.clone()));
        match v {
            Value::Table(sub) => *sub = reorder(std::mem::take(sub), path, orders),
            Value::List(items) => {
                for (i, item) in items.iter_mut().enumerate() {
                    if let Value::Table(sub) = item {
                        path.push(Seg::Idx(i));
                        *sub = reorder(std::mem::take(sub), path, orders);
                        path.pop();
                    }
                }
            }
            _ => {}
        }
        path.pop();
    }
    out
}

//! DBusMenu (`com.canonical.dbusmenu`), the client side: what a tray item's
//! menu says, as a plain tree.
//!
//! A layout is `(ia{sv}av)`: an id, properties, children (each the same
//! struct in a variant). The properties the spec defines, with its defaults:
//! `type` ("standard" | "separator"), `label` (with `_` mnemonics), `enabled`
//! (true), `visible` (true), `icon-name`, `icon-data` (PNG bytes), `shortcut`
//! (`aas`), `toggle-type` ("checkmark" | "radio" | ""), `toggle-state` (0
//! off, 1 on, else indeterminate), `children-display` ("submenu").

use std::sync::Arc;

use serde::Serialize;

/// The DBusMenu interface.
pub const IFACE: &str = "com.canonical.dbusmenu";

/// One item of a menu, and its children (a submenu).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct MenuNode {
    /// The app's id for it: what the menu actions take.
    pub id: i32,
    /// A separator line.
    pub separator: bool,
    /// Mnemonics removed ("_Quit" → "Quit", "__" → "_").
    pub label: String,
    /// Can be chosen.
    pub enabled: bool,
    /// Shown at all.
    pub visible: bool,
    /// A theme icon name, or empty.
    pub icon_name: String,
    /// A PNG, when the app sends its own pixels instead of a name
    /// (serialized as its length).
    #[serde(serialize_with = "png_len")]
    pub icon_data: Option<Arc<[u8]>>,
    /// A check or radio mark.
    pub toggle: Toggle,
    /// Opens more items (`children-display` = "submenu", or it has any).
    pub submenu: bool,
    /// Key combinations ("Control", "Q"), each a list of keys.
    pub shortcut: Vec<Vec<String>>,
    /// The submenu's items.
    pub children: Vec<MenuNode>,
}

fn png_len<S: serde::Serializer>(v: &Option<Arc<[u8]>>, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Some(b) => s.serialize_some(&b.len()),
        None => s.serialize_none(),
    }
}

/// A check or radio mark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "kind", content = "on")]
pub enum Toggle {
    /// None.
    #[default]
    None,
    /// A checkmark, on or off.
    Check(bool),
    /// A radio dot, on or off.
    Radio(bool),
}

impl MenuNode {
    /// The node with this id, anywhere under (and including) this one.
    pub fn find(&self, id: i32) -> Option<&MenuNode> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(id))
    }

    /// The children the menu shows: visible ones, without separators at
    /// either end or two in a row.
    pub fn shown_children(&self) -> Vec<&MenuNode> {
        let mut out: Vec<&MenuNode> = Vec::new();
        for c in self.children.iter().filter(|c| c.visible) {
            if c.separator && out.last().is_none_or(|l| l.separator) {
                continue;
            }
            out.push(c);
        }
        while out.last().is_some_and(|l| l.separator) {
            out.pop();
        }
        out
    }

    /// The shortcut as text ("Ctrl+Q"), the first combination only.
    pub fn shortcut_text(&self) -> Option<String> {
        let keys = self.shortcut.first()?;
        let names: Vec<&str> = keys.iter().map(|k| if k == "Control" { "Ctrl" } else { k.as_str() }).collect();
        (!names.is_empty()).then(|| names.join("+"))
    }
}

/// "_File" → "File"; "__" → "_" (a literal underscore).
pub fn strip_mnemonic(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '_' {
            if chars.peek() == Some(&'_') {
                out.push('_');
                chars.next();
            }
            continue;
        }
        out.push(c);
    }
    out
}

#[cfg(feature = "tray")]
pub(crate) use parse::node;

#[cfg(feature = "tray")]
mod parse {
    use std::collections::HashMap;
    use std::sync::Arc;

    use zbus::zvariant::{OwnedValue, Value};

    use super::{MenuNode, Toggle, strip_mnemonic};
    use crate::bus::{v_bool, v_bytes, v_i64, v_str};

    /// One node from its id, properties and children (each a `(ia{sv}av)`
    /// in a variant). Children that don't parse are left out.
    pub(crate) fn node(id: i32, props: &HashMap<String, OwnedValue>, children: &[OwnedValue]) -> MenuNode {
        let mut n = from_props(id, |key| props.get(key).map(|v| &**v));
        n.children = children.iter().filter_map(|c| parse(c)).collect();
        n.submenu |= !n.children.is_empty();
        n
    }

    /// A `(ia{sv}av)` value (or one in a variant) → a node.
    pub(crate) fn parse(value: &Value<'_>) -> Option<MenuNode> {
        let value = match value {
            Value::Value(inner) => &**inner,
            v => v,
        };
        let Value::Structure(s) = value else { return None };
        let [id, props, children] = s.fields() else { return None };
        let id = v_i64(id)? as i32;
        let Value::Dict(dict) = props else { return None };
        let props: HashMap<String, &Value<'_>> = dict.iter().filter_map(|(k, v)| Some((v_str(k)?, v))).collect();
        let mut n = from_props(id, |key| props.get(key).copied());
        if let Value::Array(items) = children {
            n.children = items.iter().filter_map(parse).collect();
        }
        n.submenu |= !n.children.is_empty();
        Some(n)
    }

    fn from_props<'a>(id: i32, get: impl Fn(&str) -> Option<&'a Value<'a>>) -> MenuNode {
        let s = |k: &str| get(k).and_then(v_str).unwrap_or_default();
        let on = get("toggle-state").and_then(v_i64) == Some(1);
        MenuNode {
            id,
            separator: s("type") == "separator",
            label: strip_mnemonic(&s("label")),
            enabled: get("enabled").and_then(v_bool).unwrap_or(true),
            visible: get("visible").and_then(v_bool).unwrap_or(true),
            icon_name: s("icon-name"),
            icon_data: get("icon-data").and_then(v_bytes).filter(|b| !b.is_empty()).map(Arc::from),
            toggle: match s("toggle-type").as_str() {
                "checkmark" => Toggle::Check(on),
                "radio" => Toggle::Radio(on),
                _ => Toggle::None,
            },
            submenu: s("children-display") == "submenu",
            shortcut: get("shortcut").map(shortcut).unwrap_or_default(),
            children: Vec::new(),
        }
    }

    fn shortcut(v: &Value<'_>) -> Vec<Vec<String>> {
        match v {
            Value::Array(a) => a
                .iter()
                .map(|combo| match combo {
                    Value::Array(keys) => keys.iter().filter_map(v_str).collect(),
                    Value::Value(inner) => match &**inner {
                        Value::Array(keys) => keys.iter().filter_map(v_str).collect(),
                        _ => Vec::new(),
                    },
                    _ => Vec::new(),
                })
                .filter(|k: &Vec<String>| !k.is_empty())
                .collect(),
            Value::Value(inner) => shortcut(inner),
            _ => Vec::new(),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use zbus::zvariant::{Array, Dict, Signature, StructureBuilder};

        /// A layout node as an app sends it: `(ia{sv}av)`.
        fn layout(id: i32, props: Vec<(&str, Value<'static>)>, children: Vec<Value<'static>>) -> Value<'static> {
            let mut dict = Dict::new(&Signature::Str, &Signature::Variant);
            for (k, v) in props {
                dict.append(Value::from(k.to_owned()), Value::Value(Box::new(v))).unwrap();
            }
            let mut array = Array::new(&Signature::Variant);
            for c in children {
                array.append(Value::Value(Box::new(c))).unwrap();
            }
            StructureBuilder::new()
                .add_field(id)
                .append_field(Value::Dict(dict))
                .append_field(Value::Array(array))
                .build()
                .unwrap()
                .into()
        }

        #[test]
        fn mnemonics_are_removed() {
            assert_eq!(strip_mnemonic("_Quit"), "Quit");
            assert_eq!(strip_mnemonic("Send _Files…"), "Send Files…");
            assert_eq!(strip_mnemonic("snake__case"), "snake_case");
        }

        #[test]
        fn a_layout_parses_with_the_specs_defaults() {
            let sep = || layout(0, vec![("type", Value::from("separator"))], vec![]);
            let tree = layout(
                0,
                vec![("children-display", Value::from("submenu"))],
                vec![
                    layout(
                        1,
                        vec![("label", Value::from("_Turn Bluetooth Off")), ("icon-name", Value::from("bt"))],
                        vec![],
                    ),
                    layout(2, vec![("type", Value::from("separator"))], vec![]),
                    layout(
                        3,
                        vec![
                            ("label", Value::from("Show _icon")),
                            ("toggle-type", Value::from("checkmark")),
                            ("toggle-state", Value::I32(1)),
                        ],
                        vec![],
                    ),
                    layout(4, vec![("label", Value::from("Hidden")), ("visible", Value::Bool(false))], vec![]),
                    layout(5, vec![("label", Value::from("Disabled")), ("enabled", Value::Bool(false))], vec![]),
                    layout(
                        6,
                        vec![("label", Value::from("Recent")), ("children-display", Value::from("submenu"))],
                        vec![layout(
                            7,
                            vec![
                                ("label", Value::from("Phone")),
                                ("toggle-type", Value::from("radio")),
                                ("toggle-state", Value::I32(0)),
                            ],
                            vec![],
                        )],
                    ),
                    layout(8, vec![("type", Value::from("separator"))], vec![]),
                    layout(
                        9,
                        vec![
                            ("label", Value::from("_Quit")),
                            ("shortcut", Value::from(vec![vec!["Control", "Q"]])),
                            ("icon-data", Value::from(vec![0x89u8, b'P', b'N', b'G'])),
                        ],
                        vec![],
                    ),
                ],
            );
            let root = parse(&tree).unwrap();
            assert!(root.submenu && root.children.len() == 8);
            let c = &root.children;
            assert_eq!((c[0].id, c[0].label.as_str(), c[0].icon_name.as_str()), (1, "Turn Bluetooth Off", "bt"));
            assert!(c[1].separator);
            assert_eq!(c[2].toggle, Toggle::Check(true));
            assert!(!c[3].visible && !c[4].enabled);
            assert!(c[5].submenu && c[5].children[0].toggle == Toggle::Radio(false));
            assert_eq!(c[7].shortcut_text().as_deref(), Some("Ctrl+Q"));
            assert_eq!(c[7].icon_data.as_deref(), Some(&[0x89u8, b'P', b'N', b'G'][..]));
            assert_eq!(root.find(7).map(|n| n.label.as_str()), Some("Phone"));
            let shown: Vec<i32> = root.shown_children().iter().map(|n| n.id).collect();
            assert_eq!(shown, [1, 2, 3, 5, 6, 8, 9]);
            let lead =
                parse(&layout(0, vec![], vec![sep(), layout(2, vec![("label", Value::from("a"))], vec![]), sep()]))
                    .unwrap();
            assert_eq!(lead.shown_children().iter().map(|n| n.id).collect::<Vec<_>>(), [2]);
            assert!(parse(&Value::from("nope")).is_none());
            // the icon's bytes serialize as their count
            let j = serde_json::to_value(root.find(9).unwrap()).unwrap();
            assert_eq!(j["icon_data"], 4);
            assert_eq!(
                serde_json::to_value(Toggle::Check(true)).unwrap(),
                serde_json::json!({"kind": "check", "on": true})
            );
        }
    }
}

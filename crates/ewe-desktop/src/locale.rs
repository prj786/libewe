//! The messages locale and the language list, the way glibc reads them.
//!
//! In ewe the display language is the **machine's locale** (`LANG`, set by
//! `localectl` from ewe Settings → Language), never a key in `ewe.conf` —
//! a synced file must not push one computer's language onto another
//! (decision 66, "Language lives in two places"). So an app's language comes
//! from the environment only: `LANGUAGE` (a colon list of preferences), then
//! `LC_ALL`, `LC_MESSAGES`, `LANG`.

/// A POSIX locale name split up: `ka_GE.UTF-8@latin`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Locale {
    /// `ka`
    pub lang: String,
    /// `GE`
    pub country: Option<String>,
    /// `UTF-8`
    pub encoding: Option<String>,
    /// `latin`
    pub modifier: Option<String>,
}

impl Locale {
    /// Parse `lang[_COUNTRY][.ENCODING][@MODIFIER]`. `C`, `POSIX` and `C.UTF-8`
    /// are no language at all: `None`. A BCP-47 tag (`pt-BR`) is accepted too.
    pub fn parse(s: &str) -> Option<Locale> {
        let s = s.trim();
        if s.is_empty() {
            return None;
        }
        let (rest, modifier) = match s.split_once('@') {
            Some((r, m)) => (r, Some(m.to_string()).filter(|m| !m.is_empty())),
            None => (s, None),
        };
        let (rest, encoding) = match rest.split_once('.') {
            Some((r, e)) => (r, Some(e.to_string()).filter(|e| !e.is_empty())),
            None => (rest, None),
        };
        let (lang, country) = match rest.split_once(['_', '-']) {
            Some((l, c)) => (l, Some(c.to_string()).filter(|c| !c.is_empty())),
            None => (rest, None),
        };
        if lang.eq_ignore_ascii_case("c") || lang.eq_ignore_ascii_case("posix") {
            return None;
        }
        if lang.len() < 2 || lang.len() > 3 || !lang.chars().all(|c| c.is_ascii_alphabetic()) {
            return None;
        }
        Some(Locale { lang: lang.to_ascii_lowercase(), country, encoding, modifier })
    }

    /// Desktop-entry locale keys to try, best first (the Desktop Entry spec):
    /// `lang_COUNTRY@MODIFIER`, `lang_COUNTRY`, `lang@MODIFIER`, `lang`.
    pub fn entry_keys(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(4);
        if let (Some(c), Some(m)) = (&self.country, &self.modifier) {
            out.push(format!("{}_{c}@{m}", self.lang));
        }
        if let Some(c) = &self.country {
            out.push(format!("{}_{c}", self.lang));
        }
        if let Some(m) = &self.modifier {
            out.push(format!("{}@{m}", self.lang));
        }
        out.push(self.lang.clone());
        out
    }

    /// The BCP-47 tag: `ka-GE`, `sr-RS` (a modifier is dropped).
    pub fn bcp47(&self) -> String {
        match &self.country {
            Some(c) => format!("{}-{}", self.lang, c.to_ascii_uppercase()),
            None => self.lang.clone(),
        }
    }
}

/// The locale for messages from an environment lookup: `LC_ALL`, else
/// `LC_MESSAGES`, else `LANG` (the first one that is set and not empty).
pub fn messages_from(get: impl Fn(&str) -> Option<String>) -> Option<Locale> {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| get(k).filter(|v| !v.trim().is_empty()))
        .and_then(|v| Locale::parse(&v))
}

/// The preferred languages from an environment lookup, best first, without
/// duplicates: `LANGUAGE` (honoured, as glibc does, only when the messages
/// locale is not `C`), then the messages locale.
pub fn languages_from(get: impl Fn(&str) -> Option<String>) -> Vec<Locale> {
    let messages = messages_from(&get);
    let mut out: Vec<Locale> = Vec::new();
    if messages.is_some()
        && let Some(list) = get("LANGUAGE")
    {
        for part in list.split(':') {
            if let Some(l) = Locale::parse(part)
                && !out.contains(&l)
            {
                out.push(l);
            }
        }
    }
    if let Some(m) = messages
        && !out.contains(&m)
    {
        out.push(m);
    }
    out
}

fn env(k: &str) -> Option<String> {
    std::env::var(k).ok()
}

/// This process's messages locale (`None` = `C` / unset → English).
pub fn messages() -> Option<Locale> {
    messages_from(env)
}

/// This process's preferred languages, best first (empty = English).
pub fn languages() -> Vec<Locale> {
    languages_from(env)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let m: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |k| m.get(k).cloned()
    }

    #[test]
    fn parses_posix_names() {
        let l = Locale::parse("ka_GE.UTF-8").unwrap();
        assert_eq!((l.lang.as_str(), l.country.as_deref(), l.encoding.as_deref()), ("ka", Some("GE"), Some("UTF-8")));
        assert_eq!(l.bcp47(), "ka-GE");
        let s = Locale::parse("sr_RS@latin").unwrap();
        assert_eq!(s.entry_keys(), vec!["sr_RS@latin", "sr_RS", "sr@latin", "sr"]);
        assert_eq!(Locale::parse("de").unwrap().entry_keys(), vec!["de"]);
        assert_eq!(Locale::parse("pt-BR").unwrap().bcp47(), "pt-BR");
        assert!(Locale::parse("C").is_none());
        assert!(Locale::parse("C.UTF-8").is_none());
        assert!(Locale::parse("POSIX").is_none());
        assert!(Locale::parse("").is_none());
        assert!(Locale::parse("../../etc").is_none());
    }

    #[test]
    fn precedence_is_glibcs() {
        let e = env_of(&[("LANG", "en_US.UTF-8"), ("LC_MESSAGES", "ka_GE.UTF-8")]);
        assert_eq!(messages_from(&e).unwrap().lang, "ka");
        let e = env_of(&[("LANG", "en_US.UTF-8"), ("LC_MESSAGES", "ka_GE.UTF-8"), ("LC_ALL", "de_DE.UTF-8")]);
        assert_eq!(messages_from(&e).unwrap().lang, "de");
        let e = env_of(&[("LANG", "ka_GE.UTF-8"), ("LANGUAGE", "ka:en_US:ka")]);
        let langs: Vec<String> = languages_from(&e).iter().map(Locale::bcp47).collect();
        assert_eq!(langs, vec!["ka", "en-US", "ka-GE"]);
        // LANGUAGE is ignored under the C locale
        let e = env_of(&[("LANG", "C"), ("LANGUAGE", "ka")]);
        assert!(languages_from(&e).is_empty());
        assert!(languages_from(env_of(&[])).is_empty());
    }
}

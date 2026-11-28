//! Translations. All texts live in `assets/strings.json` (generated from the Python
//! `imprimo/i18n.py`; SK and EN key sets are equal). `t("key")` or `tf("key", &[..])`.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

#[derive(serde::Deserialize)]
struct Table {
    languages: HashMap<String, String>,
    strings: HashMap<String, HashMap<String, String>>,
}

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| serde_json::from_str(include_str!("../assets/strings.json")).expect("strings.json"))
}

fn lang_cell() -> &'static RwLock<String> {
    static L: OnceLock<RwLock<String>> = OnceLock::new();
    L.get_or_init(|| RwLock::new("sk".into()))
}

pub fn languages() -> Vec<(String, String)> {
    let mut v: Vec<_> = table().languages.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    v.sort();
    v
}

pub fn set_language(lang: &str) {
    let l = if table().languages.contains_key(lang) { lang } else { "en" };
    *lang_cell().write().unwrap() = l.to_string();
}

pub fn get_language() -> String {
    lang_cell().read().unwrap().clone()
}

fn raw(key: &str) -> String {
    let lang = get_language();
    let s = &table().strings;
    s.get(&lang)
        .and_then(|m| m.get(key))
        .filter(|v| !v.is_empty())
        .or_else(|| s.get("en").and_then(|m| m.get(key)))
        .cloned()
        .unwrap_or_else(|| key.to_string())
}

pub fn t(key: &str) -> String {
    raw(key)
}

/// Text with `{name}` placeholders filled in.
pub fn tf(key: &str, params: &[(&str, &dyn std::fmt::Display)]) -> String {
    let mut s = raw(key);
    for (k, v) in params {
        s = s.replace(&format!("{{{k}}}"), &v.to_string());
    }
    s
}

pub fn has_key(key: &str) -> bool {
    table().strings.get("en").is_some_and(|m| m.contains_key(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_keys() {
        let s = &table().strings;
        let sk: std::collections::BTreeSet<_> = s["sk"].keys().collect();
        let en: std::collections::BTreeSet<_> = s["en"].keys().collect();
        assert_eq!(sk, en);
    }
}

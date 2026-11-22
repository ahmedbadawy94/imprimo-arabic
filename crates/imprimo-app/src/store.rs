//! App settings (like QSettings): one JSON file in the user's config folder.

use std::path::PathBuf;

use serde_json::{Map, Value};

pub struct Store {
    path: Option<PathBuf>,
    data: Map<String, Value>,
}

impl Store {
    pub fn open() -> Store {
        let path = directories::ProjectDirs::from("sk", "Imprimo", "Imprimo").map(|d| d.config_dir().join("settings.json"));
        let data = path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| match v {
                Value::Object(m) => Some(m),
                _ => None,
            })
            .unwrap_or_default();
        Store { path, data }
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.data.get(key)
    }

    pub fn str(&self, key: &str, default: &str) -> String {
        self.data.get(key).and_then(|v| v.as_str()).unwrap_or(default).to_string()
    }

    pub fn bool(&self, key: &str, default: bool) -> bool {
        self.data.get(key).and_then(|v| v.as_bool()).unwrap_or(default)
    }

    pub fn strings(&self, key: &str) -> Vec<String> {
        match self.data.get(key) {
            Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
            _ => vec![],
        }
    }

    pub fn set(&mut self, key: &str, v: impl Into<Value>) {
        self.data.insert(key.to_string(), v.into());
        self.save();
    }

    fn save(&self) {
        let Some(p) = &self.path else { return };
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(t) = serde_json::to_string_pretty(&Value::Object(self.data.clone())) {
            let tmp = p.with_extension("json.tmp");
            if std::fs::write(&tmp, t).is_ok() {
                let _ = std::fs::rename(&tmp, p);
            }
        }
    }
}

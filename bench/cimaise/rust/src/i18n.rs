//! `TranslationService`: `storage/translations/{lang}[_admin].json` (English as
//! fallback), overlaid with the editable `frontend_texts` rows; the scope is
//! admin for `/admin` routes and frontend otherwise.

use crate::db::{Db, Object};
use crate::settings::{self, Settings};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    Frontend,
    Admin,
}

/// Parsed language files, by file name.
#[derive(Default)]
pub struct Files {
    dir: PathBuf,
    cache: Mutex<HashMap<String, Arc<Object>>>,
}

impl Files {
    pub fn new(root: &Path) -> Files {
        Files { dir: root.join("storage/translations"), cache: Mutex::default() }
    }

    /// `loadFromJsonFile`: the language's file, else the English one, flattened.
    fn load(&self, language: &str, scope: Scope) -> Arc<Object> {
        let suffix = if scope == Scope::Admin { "_admin" } else { "" };
        let language: String = language.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
        let language = if language.is_empty() { "en".to_owned() } else { language.to_ascii_lowercase() };
        let name = format!("{language}{suffix}.json");
        if let Some(found) = self.cache.lock().unwrap_or_else(|e| e.into_inner()).get(&name) {
            return found.clone();
        }
        let path = self.dir.join(&name);
        let path = if path.exists() { path } else { self.dir.join(format!("en{suffix}.json")) };
        let mut out = Object::new();
        if let Some(Value::Object(groups)) = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
            for (group, entries) in groups {
                if group == "_meta" {
                    continue;
                }
                if let Value::Object(entries) = entries {
                    out.extend(entries.into_iter().filter(|(_, v)| v.is_string()));
                }
            }
        }
        let out = Arc::new(out);
        // ponytail: files are read once per process; PHP re-reads them when their mtime changes.
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).insert(name, out.clone());
        out
    }
}

/// `TranslationService::all()` for the scope's configured language.
pub async fn all(files: &Files, db: &Db, st: &Settings, scope: Scope) -> slim::Result<Object> {
    let key = if scope == Scope::Admin { "admin.language" } else { "site.language" };
    let mut map = (*files.load(&settings::string(st, key, "en"), scope)).clone();
    for mut row in db.all("SELECT text_key, text_value FROM frontend_texts", &[]).await? {
        let value = row.remove("text_value").unwrap_or(Value::Null);
        map.insert(crate::page::field(&row, "text_key"), value);
    }
    Ok(map)
}

/// `TranslationService::get` / `trans()`: the text, `{name}` placeholders replaced.
pub fn trans(map: &Object, key: &str, params: &[(&str, &str)]) -> String {
    let mut value = match map.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => key.to_owned(),
        Some(other) => crate::page::text(other),
    };
    for (name, replacement) in params {
        value = value.replace(&format!("{{{name}}}"), replacement);
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC: CIM-9
    #[test]
    fn substitutes_named_placeholders() {
        let mut map = Object::new();
        map.insert("a".into(), "Hello {name}, {name}!".into());
        assert_eq!(trans(&map, "a", &[("name", "Ada")]), "Hello Ada, Ada!");
        assert_eq!(trans(&map, "missing.key", &[]), "missing.key");
    }
}

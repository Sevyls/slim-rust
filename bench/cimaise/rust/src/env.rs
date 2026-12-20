//! The installation's `.env`, read as `bootstrap.php` does: `Dotenv::createImmutable`
//! never overrides a variable the process already has, and `envv()` reads the
//! process environment first.

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

static GLOBAL: OnceLock<Env> = OnceLock::new();

/// The installation's environment, for code that PHP lets read `$_ENV` directly.
pub fn global() -> &'static Env {
    GLOBAL.get_or_init(Env::default)
}

/// Sets [`global`] once at startup.
pub fn install(env: Env) {
    let _ = GLOBAL.set(env);
}

#[derive(Clone, Debug, Default)]
pub struct Env {
    file: HashMap<String, String>,
}

impl Env {
    pub fn load(root: &Path) -> Env {
        let text = std::fs::read_to_string(root.join(".env")).unwrap_or_default();
        Env { file: parse(&text) }
    }

    /// `envv($key)`: the process environment, then the `.env` file.
    pub fn get(&self, key: &str) -> Option<String> {
        std::env::var(key).ok().or_else(|| self.file.get(key).cloned())
    }

    pub fn get_or(&self, key: &str, default: &str) -> String {
        self.get(key).unwrap_or_else(|| default.to_owned())
    }

    /// `filter_var(envv($key, false), FILTER_VALIDATE_BOOLEAN)`.
    pub fn flag(&self, key: &str) -> bool {
        self.get(key).is_some_and(|v| {
            matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes")
        })
    }
}

// ponytail: covers the installer's output (KEY=value, quoted values, comments,
// `export`); no variable interpolation or multi-line values. Port vlucas/phpdotenv's
// parser if an installation needs those.
fn parse(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((key, value)) = line.split_once('=') else { continue };
        let value = value.trim();
        let value = match value.chars().next() {
            Some(q @ ('"' | '\'')) => {
                let inner = &value[1..];
                let end = inner.rfind(q).unwrap_or(inner.len());
                let inner = &inner[..end];
                if q == '"' {
                    inner.replace("\\\"", "\"").replace("\\n", "\n").replace("\\\\", "\\")
                } else {
                    inner.to_owned()
                }
            }
            _ => value.split(" #").next().unwrap_or("").trim_end().to_owned(),
        };
        out.insert(key.trim().to_owned(), value);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC: CIM-8
    #[test]
    fn parses_installer_env_files() {
        let env = parse("# c\nAPP_URL=http://x.test\nexport DB_CONNECTION=mysql\nDB_PASSWORD=\"p#w \\\"q\\\"\"\nA='s q' \nB=v # note\n");
        assert_eq!(env["APP_URL"], "http://x.test");
        assert_eq!(env["DB_CONNECTION"], "mysql");
        assert_eq!(env["DB_PASSWORD"], "p#w \"q\"");
        assert_eq!(env["A"], "s q");
        assert_eq!(env["B"], "v");
    }
}

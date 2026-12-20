//! The Cimaise template environment: the original `app/Views` templates
//! plus ports of the app's Twig extensions. Per-request inputs travel as
//! reserved context variables (`__nonce`, `__t`, `__hints`).

use crate::twig::{self, php_str};
use minijinja::value::{Rest, Value, ValueKind};
use minijinja::{Environment, Error, State};
use serde_json::Map;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

/// The flattened translation file (`TranslationService::loadFromJsonFile`):
/// every group except `_meta`, later keys overriding earlier ones.
pub fn load_translations(
    root: &Path,
    language: &str,
) -> std::io::Result<Map<String, serde_json::Value>> {
    let dir = root.join("storage/translations");
    let path = dir.join(format!("{language}.json"));
    let path = if path.exists() {
        path
    } else {
        dir.join("en.json")
    };
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)?;
    let mut out = Map::new();
    if let serde_json::Value::Object(groups) = data {
        for (group, entries) in groups {
            if group == "_meta" {
                continue;
            }
            if let serde_json::Value::Object(entries) = entries {
                for (k, v) in entries {
                    if v.is_string() {
                        out.insert(k, v);
                    }
                }
            }
        }
    }
    Ok(out)
}

/// `ViteTwigExtension::getAssetPath`.
fn vite_asset(manifest: &Option<HashMap<String, String>>, base_path: &str, entry: &str) -> String {
    let normalize = |e: &str| {
        let e = e.trim_start_matches('/');
        let e = e.strip_prefix("resources/").unwrap_or(e);
        if !e.contains('.') && e.starts_with("js/") {
            format!("{e}.js")
        } else {
            e.to_owned()
        }
    };
    let Some(manifest) = manifest else {
        return format!("{base_path}/assets/{}", normalize(entry));
    };
    if let Some(file) = manifest.get(entry) {
        return format!("{base_path}/assets/{file}");
    }
    if let Some(file) = manifest.get(&format!("resources/{}", entry.trim_start_matches('/'))) {
        return format!("{base_path}/assets/{file}");
    }
    let wanted = normalize(entry);
    // PHP iterates the manifest in file order; keys are unique after normalizing in practice.
    if let Some((_, file)) = manifest.iter().find(|(k, _)| normalize(k) == wanted) {
        return format!("{base_path}/assets/{file}");
    }
    format!("{base_path}/assets/{wanted}")
}

/// `DateHelper::format` for the `Y-m-d`/`d-m-Y` display formats. `None`
/// when PHP's `new DateTime()` would not parse the value either.
// ponytail: only date and date-time literals parse; PHP also accepts relative formats.
fn format_date(s: &str, eu: bool) -> Option<String> {
    let date = chrono::NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok()?;
    let rest = &s[10..];
    if !(rest.is_empty()
        || chrono::NaiveTime::parse_from_str(rest.trim_start_matches([' ', 'T']), "%H:%M:%S")
            .is_ok())
    {
        return None;
    }
    Some(
        date.format(if eu { "%d-%m-%Y" } else { "%Y-%m-%d" })
            .to_string(),
    )
}

const LATIN1_ENTITIES: [&str; 96] = [
    "nbsp", "iexcl", "cent", "pound", "curren", "yen", "brvbar", "sect", "uml", "copy", "ordf",
    "laquo", "not", "shy", "reg", "macr", "deg", "plusmn", "sup2", "sup3", "acute", "micro",
    "para", "middot", "cedil", "sup1", "ordm", "raquo", "frac14", "frac12", "frac34", "iquest",
    "Agrave", "Aacute", "Acirc", "Atilde", "Auml", "Aring", "AElig", "Ccedil", "Egrave", "Eacute",
    "Ecirc", "Euml", "Igrave", "Iacute", "Icirc", "Iuml", "ETH", "Ntilde", "Ograve", "Oacute",
    "Ocirc", "Otilde", "Ouml", "times", "Oslash", "Ugrave", "Uacute", "Ucirc", "Uuml", "Yacute",
    "THORN", "szlig", "agrave", "aacute", "acirc", "atilde", "auml", "aring", "aelig", "ccedil",
    "egrave", "eacute", "ecirc", "euml", "igrave", "iacute", "icirc", "iuml", "eth", "ntilde",
    "ograve", "oacute", "ocirc", "otilde", "ouml", "divide", "oslash", "ugrave", "uacute", "ucirc",
    "uuml", "yacute", "thorn", "yuml",
];

/// libxml's HTML text serialization: `&`, `<`, `>` escaped, Latin-1 as named
/// entities, other non-ASCII as decimal references.
// ponytail: entities in the input other than &amp; &lt; &gt; &nbsp; &quot; are
// kept verbatim, and HTML 4 names beyond Latin-1 (&mdash; …) become numeric.
fn libxml_text(text: &str, out: &mut String) {
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c == '&' {
            let entity = rest[1..]
                .find(';')
                .map(|e| &rest[1..=e])
                .filter(|e| e.chars().all(|c| c.is_ascii_alphanumeric() || c == '#'));
            match entity {
                Some("nbsp") => out.push_str("&nbsp;"),
                Some("quot") => out.push('"'),
                Some(e) if !e.is_empty() => {
                    out.push('&');
                    out.push_str(e);
                    out.push(';');
                }
                _ => {
                    out.push_str("&amp;");
                    rest = &rest[1..];
                    continue;
                }
            }
            rest = &rest[entity.unwrap().len() + 2..];
            continue;
        }
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\u{a0}'..='\u{ff}' => {
                out.push('&');
                out.push_str(LATIN1_ENTITIES[c as usize - 0xa0]);
                out.push(';');
            }
            c if !c.is_ascii() => {
                let _ = write!(out, "&#{};", c as u32);
            }
            c => out.push(c),
        }
        rest = &rest[c.len_utf8()..];
    }
}

/// `SecurityTwigExtension::sanitizeHtml` as it behaves in this revision: the
/// prepended `<meta>` makes the DOM walk skip the content, so no element or
/// attribute is removed; only libxml's re-serialization remains. Top-level
/// text runs are wrapped in `<p>`, whitespace between top-level elements is
/// dropped, and a newline is appended.
// ponytail: assumes well-formed markup; libxml's error recovery (unclosed or
// misnested tags) is not reproduced.
pub fn safe_html(html: &str) -> String {
    if html.is_empty() {
        return String::new();
    }
    const VOID: &[&str] = &[
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source",
        "track", "wbr",
    ];
    let mut out = String::with_capacity(html.len() + 16);
    let mut depth = 0usize;
    let mut raw_until: Option<String> = None;
    let mut rest = html;
    while !rest.is_empty() {
        if let Some(end_tag) = &raw_until {
            let end = rest
                .to_ascii_lowercase()
                .find(end_tag.as_str())
                .unwrap_or(rest.len());
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            raw_until = None;
            continue;
        }
        if rest.starts_with('<') {
            let end = rest.find('>').map(|i| i + 1).unwrap_or(rest.len());
            let tag = &rest[..end];
            let name: String = tag
                .trim_start_matches(['<', '/'])
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect::<String>()
                .to_ascii_lowercase();
            out.push_str(tag);
            if tag.starts_with("</") {
                depth = depth.saturating_sub(1);
            } else if !VOID.contains(&name.as_str()) && !tag.ends_with("/>") {
                depth += 1;
                if name == "script" || name == "style" {
                    raw_until = Some(format!("</{name}"));
                }
            }
            rest = &rest[end..];
            continue;
        }
        let end = rest.find('<').unwrap_or(rest.len());
        let text = &rest[..end];
        if depth == 0 {
            if !text.trim_matches([' ', '\t', '\n', '\r']).is_empty() {
                out.push_str("<p>");
                libxml_text(text, &mut out);
                out.push_str("</p>");
            }
        } else {
            libxml_text(text, &mut out);
        }
        rest = &rest[end..];
    }
    out.push('\n');
    out
}

fn lookup(state: &State, name: &str) -> Value {
    state.lookup(name).unwrap_or_default()
}

pub fn environment(root: &Path) -> std::io::Result<Environment<'static>> {
    let mut env = twig::environment(root.join("app/Views"));
    let manifest: Option<HashMap<String, String>> =
        std::fs::read(root.join("public/assets/.vite/manifest.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<HashMap<String, serde_json::Value>>(&b).ok())
            .map(|m| {
                m.into_iter()
                    .filter_map(|(k, v)| {
                        v.get("file")
                            .and_then(|f| f.as_str())
                            .map(|f| (k, f.to_owned()))
                    })
                    .collect()
            });
    let manifest = Arc::new(manifest);

    // TranslationTwigExtension: trans(key, params = {}, default = null).
    let trans = |state: &State,
                 key: String,
                 params: Option<Value>,
                 default: Option<Value>|
     -> Result<String, Error> {
        let t = lookup(state, "__t");
        let found = t
            .get_attr(&key)
            .ok()
            .filter(|v| !v.is_undefined() && !v.is_none());
        let mut value = match (found, default) {
            (Some(v), _) => php_str(&v).into_owned(),
            (None, Some(d)) if !d.is_none() && !d.is_undefined() => php_str(&d).into_owned(),
            _ => key,
        };
        if let Some(params) = params.filter(|p| p.kind() == ValueKind::Map) {
            for k in params.try_iter()? {
                let v = params.get_item(&k)?;
                value = value.replace(&format!("{{{}}}", php_str(&k)), &php_str(&v));
            }
        }
        Ok(value)
    };
    env.add_function("trans", trans);
    env.add_function("__", trans);
    // SecurityTwigExtension
    env.add_function("csp_nonce", |state: &State| {
        php_str(&lookup(state, "__nonce")).into_owned()
    });
    // HooksTwigExtension: no active bundled plugin renders at these hooks.
    // ponytail: hook output is empty; port a plugin's renderer if one is enabled.
    env.add_function("do_action", |_name: String, _args: Rest<Value>| {
        Value::from_safe_string(String::new())
    });
    env.add_function("hook", |_name: String, _args: Rest<Value>| {
        Value::from_safe_string(String::new())
    });
    env.add_function("has_hook", |_name: String| false);
    env.add_function(
        "apply_filter",
        |_name: String, v: Value, _args: Rest<Value>| v,
    );
    // PerformanceTwigExtension
    env.add_function("resource_hints", |state: &State| lookup(state, "__hints"));
    // ViteTwigExtension
    let m = manifest.clone();
    env.add_function("vite_asset", move |state: &State, entry: String| {
        vite_asset(&m, &php_str(&lookup(state, "base_path")), &entry)
    });
    env.add_filter("safe_html", |v: Value| {
        Value::from_safe_string(safe_html(&php_str(&v)))
    });
    env.add_filter("replace_year", |v: Value| -> Result<String, Error> {
        // DateTwigExtension::replaceYear: "{year}" → current year.
        let year = chrono::Utc::now().format("%Y").to_string();
        Ok(php_str(&v).replace("{year}", &year))
    });
    // DateTwigExtension::formatDate → DateHelper::format($date, false). PHP
    // ignores the filter's arguments: the site's display format applies.
    env.add_filter(
        "date_format",
        |state: &State, v: Value, _ignored: Rest<Value>| -> Value {
            let s = php_str(&v);
            if s.is_empty() {
                return Value::from(());
            }
            let eu = php_str(&lookup(state, "date_format")) == "d-m-Y";
            format_date(&s, eu).map(Value::from).unwrap_or(v)
        },
    );
    Ok(env)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Renders a template against a context dumped from PHP. Development aid:
    /// `CIMAISE_ROOT=… TWIG_TEMPLATE=frontend/home.twig TWIG_CONTEXT=ctx.json
    /// TWIG_NONCE=… TWIG_OUT=out.html cargo test render_dump -- --ignored`.
    #[test]
    #[ignore]
    fn render_dump() {
        let var = |k: &str| std::env::var(k).unwrap();
        let root = std::path::PathBuf::from(var("CIMAISE_ROOT"));
        let env = environment(&root).unwrap();
        let mut ctx: Map<String, serde_json::Value> =
            serde_json::from_slice(&std::fs::read(var("TWIG_CONTEXT")).unwrap()).unwrap();
        ctx.insert("__nonce".into(), var("TWIG_NONCE").into());
        ctx.insert(
            "__t".into(),
            serde_json::Value::Object(load_translations(&root, "en").unwrap()),
        );
        ctx.insert(
            "__hints".into(),
            serde_json::json!({"dns-prefetch": [], "preconnect": [{"href": "", "crossorigin": false}], "preload": [{"href": "/assets/app.css", "as": "style", "type": "text/css"}]}),
        );
        let out = env
            .get_template(&var("TWIG_TEMPLATE"))
            .and_then(|t| t.render(minijinja::value::Value::from(minijinja::value::Serde(&ctx))))
            .unwrap_or_else(|e| {
                let mut msg = format!("{e:#}");
                let mut src = std::error::Error::source(&e);
                while let Some(s) = src {
                    msg.push_str(&format!("\ncaused by: {s:#}"));
                    src = s.source();
                }
                panic!("{msg}")
            });
        std::fs::write(var("TWIG_OUT"), out).unwrap();
        // TWIG_REPEAT=n times the render (for profiling the template layer).
        let repeat: u32 = std::env::var("TWIG_REPEAT")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(0);
        let template = env.get_template(&var("TWIG_TEMPLATE")).unwrap();
        let start = std::time::Instant::now();
        for _ in 0..repeat {
            template
                .render(minijinja::value::Value::from(minijinja::value::Serde(&ctx)))
                .unwrap();
        }
        if repeat > 0 {
            eprintln!("render: {:?} per page", start.elapsed() / repeat);
        }
    }

    // SPEC: CIM-5
    #[test]
    fn safe_html_matches_php() {
        // Expected values are PHP 8.6 / libxml output for the same inputs.
        assert_eq!(
            safe_html("<p>Shot over <em>early</em>.</p>"),
            "<p>Shot over <em>early</em>.</p>\n"
        );
        assert_eq!(
            safe_html("a & b <div class=\"x\">t</div><br>é"),
            "<p>a &amp; b </p><div class=\"x\">t</div><br><p>&eacute;</p>\n"
        );
        assert_eq!(safe_html("<p>x</p>\n<p>y</p>"), "<p>x</p><p>y</p>\n");
        assert_eq!(
            safe_html("<p><script>x</script>y</p>"),
            "<p><script>x</script>y</p>\n"
        );
        assert_eq!(safe_html("<p>a</p> tail"), "<p>a</p><p> tail</p>\n");
        assert_eq!(
            safe_html("<p>&nbsp;&amp;&lt;😀 ü</p>"),
            "<p>&nbsp;&amp;&lt;&#128512; &uuml;</p>\n"
        );
        assert_eq!(safe_html(""), "");
    }

    // SPEC: CIM-5
    #[test]
    fn every_template_translates() {
        let views = Path::new(env!("CARGO_MANIFEST_DIR")).join("../php/app/Views");
        let mut failures = Vec::new();
        let mut stack = vec![views.clone()];
        let mut count = 0;
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "twig")
                    && !path.starts_with(views.join("installer"))
                {
                    // The installer is out of scope (its layout uses `block()`).
                    count += 1;
                    let name = path
                        .strip_prefix(&views)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned();
                    let src = std::fs::read_to_string(&path).unwrap();
                    match crate::twig::translate::translate(&name, &src) {
                        Ok(out) => {
                            let mut env = Environment::new();
                            if let Err(e) = env.add_template_owned(name.clone(), out) {
                                failures.push(format!("{name}: minijinja: {e}"));
                            }
                        }
                        Err(e) => failures.push(e),
                    }
                }
            }
        }
        assert!(count > 150);
        assert!(
            failures.is_empty(),
            "{} of {count} failed:\n{}",
            failures.len(),
            failures.join("\n")
        );
    }
}

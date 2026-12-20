//! Ports of the PHP standard-library functions whose exact semantics Slim relies on.

use percent_encoding::percent_decode;
use serde_json::{Map, Value};

/// PHP `rawurldecode`: decodes `%XX`, leaves `+` alone. Invalid UTF-8 is replaced lossily.
pub fn rawurldecode(s: &str) -> String {
    percent_decode(s.as_bytes()).decode_utf8_lossy().into_owned()
}

/// PHP `urldecode`: like [`rawurldecode`] but `+` becomes a space.
pub fn urldecode(s: &str) -> String {
    rawurldecode(&s.replace('+', " "))
}

/// PHP `urlencode`: alphanumerics and `-_.` stay, space becomes `+`, everything else `%XX`.
pub fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// PHP `htmlspecialchars($s, ENT_QUOTES | ENT_SUBSTITUTE)`.
pub fn htmlspecialchars(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#039;"),
            _ => out.push(c),
        }
    }
    out
}

/// PHP `parse_str`: parses a query string into a nested object, honoring `a[b][]=c` brackets.
/// Values are always strings. Dots and spaces in the top-level key become `_`, like PHP.
pub fn parse_str(query: &str) -> Value {
    let mut root = Value::Object(Map::new());
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let key = urldecode(k);
        let value = Value::String(urldecode(v));
        let (base, segments) = split_key(&key);
        if base.is_empty() {
            continue;
        }
        let mut path = vec![Some(base)];
        path.extend(segments.into_iter().map(|s| if s.is_empty() { None } else { Some(s) }));
        insert(&mut root, &path, value);
    }
    root
}

fn split_key(key: &str) -> (String, Vec<String>) {
    let Some(open) = key.find('[') else {
        return (mangle(key), vec![]);
    };
    let mut segments = Vec::new();
    let mut rest = &key[open..];
    while let Some(stripped) = rest.strip_prefix('[') {
        let Some(close) = stripped.find(']') else { break };
        segments.push(stripped[..close].to_string());
        rest = &stripped[close + 1..];
    }
    if segments.is_empty() {
        // An unbalanced '[' is part of the name (PHP turns it into '_').
        return (mangle(key).replacen('[', "_", 1), vec![]);
    }
    (mangle(&key[..open]), segments)
}

fn mangle(s: &str) -> String {
    s.replace(['.', ' '], "_")
}

fn insert(node: &mut Value, path: &[Option<String>], value: Value) {
    let (head, rest) = (&path[0], &path[1..]);
    // Arrays that receive a named key turn into objects (PHP arrays are ordered maps).
    if let (Value::Array(items), Some(_)) = (&*node, head) {
        let map = items.iter().enumerate().map(|(i, v)| (i.to_string(), v.clone())).collect();
        *node = Value::Object(map);
    }
    if !node.is_object() && !node.is_array() {
        *node = if head.is_some() { Value::Object(Map::new()) } else { Value::Array(vec![]) };
    }
    let slot: &mut Value = match (node, head) {
        (Value::Array(items), None) => {
            items.push(Value::Null);
            items.last_mut().unwrap()
        }
        (Value::Object(map), None) => {
            let next = map.keys().filter_map(|k| k.parse::<u64>().ok()).max().map_or(0, |n| n + 1);
            map.entry(next.to_string()).or_insert(Value::Null)
        }
        (Value::Object(map), Some(k)) => map.entry(k.clone()).or_insert(Value::Null),
        _ => unreachable!(),
    };
    if rest.is_empty() {
        *slot = value;
    } else {
        insert(slot, rest, value);
    }
}

/// PHP `http_build_query` with default arguments (`&` separator, RFC 1738 encoding).
/// `null` values are skipped, booleans become `1`/`0`.
pub fn http_build_query(data: &Value) -> String {
    let mut parts = Vec::new();
    match data {
        Value::Object(map) => {
            for (k, v) in map {
                build(&urlencode(k), v, &mut parts);
            }
        }
        Value::Array(items) => {
            for (i, v) in items.iter().enumerate() {
                build(&i.to_string(), v, &mut parts);
            }
        }
        _ => {}
    }
    parts.join("&")
}

fn build(prefix: &str, value: &Value, parts: &mut Vec<String>) {
    match value {
        Value::Null => {}
        Value::Bool(b) => parts.push(format!("{prefix}={}", u8::from(*b))),
        Value::Number(n) => parts.push(format!("{prefix}={}", urlencode(&n.to_string()))),
        Value::String(s) => parts.push(format!("{prefix}={}", urlencode(s))),
        Value::Array(items) => {
            for (i, v) in items.iter().enumerate() {
                build(&format!("{prefix}%5B{i}%5D"), v, parts);
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                build(&format!("{prefix}%5B{}%5D", urlencode(k)), v, parts);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_str_matches_php() {
        // SPEC: BP-2
        assert_eq!(parse_str("a=1&b=two+words"), json!({"a": "1", "b": "two words"}));
        assert_eq!(parse_str("a[]=1&a[]=2"), json!({"a": ["1", "2"]}));
        assert_eq!(parse_str("a[x][y]=1&a[x][z]=2"), json!({"a": {"x": {"y": "1", "z": "2"}}}));
        assert_eq!(parse_str("a[]=1&a[k]=2"), json!({"a": {"0": "1", "k": "2"}}));
        assert_eq!(parse_str("a.b=1&c d=2"), json!({"a_b": "1", "c_d": "2"}));
        assert_eq!(parse_str("a=1&a=2"), json!({"a": "2"}));
        assert_eq!(parse_str("=x&&"), json!({}));
        assert_eq!(parse_str("q=%2F%20"), json!({"q": "/ "}));
    }

    #[test]
    fn http_build_query_matches_php() {
        // SPEC: URL-2
        let q = json!({"a": "x y", "b": null, "c": true, "d": false, "e": {"f": [1, 2]}, "g": 1.5});
        assert_eq!(http_build_query(&q), "a=x+y&c=1&d=0&e%5Bf%5D%5B0%5D=1&e%5Bf%5D%5B1%5D=2&g=1.5");
    }

    #[test]
    fn encoders() {
        assert_eq!(rawurldecode("a%2Fb+c"), "a/b+c");
        assert_eq!(urlencode("a b&ü"), "a+b%26%C3%BC");
        assert_eq!(htmlspecialchars("<a href=\"x\">'&"), "&lt;a href=&quot;x&quot;&gt;&#039;&amp;");
    }
}

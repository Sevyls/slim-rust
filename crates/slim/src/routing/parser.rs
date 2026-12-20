use super::fastroute::{Part, parse};
use crate::error::{Error, Result};
use crate::php;
use http::Uri;
use serde_json::{Map, Value};
use std::collections::HashMap;

/// URL generation for named routes (Slim `RouteParser`).
#[derive(Debug, Clone, Default)]
pub struct RouteParser {
    named: HashMap<String, String>,
    base_path: String,
}

impl RouteParser {
    pub(crate) fn new(routes: impl Iterator<Item = (String, String)>, base_path: String) -> Self {
        let mut named = HashMap::new();
        for (name, pattern) in routes {
            named.entry(name).or_insert(pattern);
        }
        Self { named, base_path }
    }

    pub fn base_path(&self) -> &str {
        &self.base_path
    }

    /// URL path without the base path. Values are inserted as given (no encoding or
    /// validation). `query` is appended with `http_build_query` semantics.
    pub fn relative_url_for(&self, name: &str, data: &[(&str, &str)], query: &[(&str, &str)]) -> Result<String> {
        let pattern = self
            .named
            .get(name)
            .ok_or_else(|| Error::msg(format!("Named route does not exist for name: {name}")))?;
        let mut url: Option<String> = None;
        let mut missing = String::new();
        // Most specific variant first.
        'variants: for variant in parse(pattern)?.iter().rev() {
            let mut out = String::new();
            for part in variant {
                match part {
                    Part::Static(s) => out.push_str(s),
                    Part::Var { name, .. } => match data.iter().find(|(k, _)| k == name) {
                        Some((_, v)) => out.push_str(v),
                        None => {
                            missing = name.clone();
                            continue 'variants;
                        }
                    },
                }
            }
            url = Some(out);
            break;
        }
        let mut url = url.ok_or_else(|| Error::msg(format!("Missing data for URL segment: {missing}")))?;
        if !query.is_empty() {
            let q: Map<String, Value> = query.iter().map(|(k, v)| (k.to_string(), Value::from(*v))).collect();
            url.push('?');
            url.push_str(&php::http_build_query(&Value::Object(q)));
        }
        Ok(url)
    }

    /// [`relative_url_for`](Self::relative_url_for) with the base path.
    pub fn url_for(&self, name: &str, data: &[(&str, &str)], query: &[(&str, &str)]) -> Result<String> {
        Ok(format!("{}{}", self.base_path, self.relative_url_for(name, data, query)?))
    }

    /// Absolute URL: scheme and authority of `uri` + [`url_for`](Self::url_for).
    pub fn full_url_for(&self, uri: &Uri, name: &str, data: &[(&str, &str)], query: &[(&str, &str)]) -> Result<String> {
        let mut out = String::new();
        if let Some(scheme) = uri.scheme_str() {
            out.push_str(scheme);
            out.push(':');
        }
        if let Some(authority) = uri.authority() {
            let default_port = match uri.scheme_str() {
                Some("http") => Some(80),
                Some("https") => Some(443),
                _ => None,
            };
            out.push_str("//");
            match authority.port_u16() {
                Some(p) if Some(p) == default_port => out.push_str(authority.host()),
                _ => out.push_str(authority.as_str()),
            }
        }
        out.push_str(&self.url_for(name, data, query)?);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parser(base: &str) -> RouteParser {
        let routes = [
            ("foo", "/hello/{first:\\w+}/{last}"),
            ("opt", "/archive/{year}[/{month:[\\d:{}]+}[/d/{day}]]"),
            ("foo", "/duplicate-ignored"),
        ];
        RouteParser::new(routes.iter().map(|(n, p)| (n.to_string(), p.to_string())), base.into())
    }

    #[test]
    fn url_generation() {
        // SPEC: URL-1
        let p = parser("/app");
        assert_eq!(p.relative_url_for("foo", &[("first", "josh"), ("last", "lockhart"), ("x", "y")], &[]).unwrap(), "/hello/josh/lockhart");
        assert_eq!(p.relative_url_for("opt", &[("year", "2015")], &[]).unwrap(), "/archive/2015");
        assert_eq!(p.relative_url_for("opt", &[("year", "2015"), ("month", "07")], &[]).unwrap(), "/archive/2015/07");
        assert_eq!(p.relative_url_for("opt", &[("year", "2015"), ("month", "07"), ("day", "19")], &[]).unwrap(), "/archive/2015/07/d/19");
        assert_eq!(p.relative_url_for("foo", &[("first", "a b"), ("last", "%")], &[]).unwrap(), "/hello/a b/%");
        assert_eq!(p.relative_url_for("opt", &[("month", "1")], &[]).unwrap_err().to_string(), "Missing data for URL segment: year");
        assert_eq!(p.url_for("nope", &[], &[]).unwrap_err().to_string(), "Named route does not exist for name: nope");
        // SPEC: URL-2
        assert_eq!(p.relative_url_for("opt", &[("year", "1")], &[("a", "b c"), ("d", "e")]).unwrap(), "/archive/1?a=b+c&d=e");
        // SPEC: URL-3
        assert_eq!(p.url_for("opt", &[("year", "1")], &[]).unwrap(), "/app/archive/1");
        let uri: Uri = "http://example.com:80/x?y".parse().unwrap();
        assert_eq!(p.full_url_for(&uri, "opt", &[("year", "1")], &[]).unwrap(), "http://example.com/app/archive/1");
        let uri: Uri = "https://u:p@example.com:8443/".parse().unwrap();
        assert_eq!(p.full_url_for(&uri, "opt", &[("year", "1")], &[]).unwrap(), "https://u:p@example.com:8443/app/archive/1");
    }
}

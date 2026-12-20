//! Port of nikic/FastRoute v1.3: the `Std` route parser, the `GroupCountBased` data generator
//! checks, and Slim's `FastRouteDispatcher` fallbacks (HEAD → GET → `*`).

use crate::error::{Error, Result};
use regex::{Regex, RegexSet};
use std::collections::HashMap;

/// One part of a parsed route variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Static(String),
    Var { name: String, regex: String },
}

pub const DEFAULT_DISPATCH_REGEX: &str = "[^/]+";

#[derive(Debug)]
enum Tok {
    Lit(char),
    Var(String, Option<String>),
    Open,
    Close,
}

/// Tries to read `{name}` / `{name:regex}` at the start of `s`. Returns the placeholder and its byte length.
fn placeholder(s: &str) -> Option<(String, Option<String>, usize)> {
    let b = s.as_bytes();
    let mut i = 1;
    let skip_ws = |i: &mut usize| {
        while *i < b.len() && b[*i].is_ascii_whitespace() {
            *i += 1;
        }
    };
    skip_ws(&mut i);
    let start = i;
    if i >= b.len() || !(b[i].is_ascii_alphabetic() || b[i] == b'_') {
        return None;
    }
    while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'-') {
        i += 1;
    }
    let name = s[start..i].to_string();
    skip_ws(&mut i);
    match b.get(i)? {
        b'}' => Some((name, None, i + 1)),
        b':' => {
            let rstart = i + 1;
            let mut depth = 0usize;
            for (off, c) in s[rstart..].char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' if depth == 0 => {
                        let regex = s[rstart..rstart + off].trim().to_string();
                        return Some((name, Some(regex), rstart + off + 1));
                    }
                    '}' => depth -= 1,
                    _ => {}
                }
            }
            None
        }
        _ => None,
    }
}

fn tokenize(s: &str) -> Vec<Tok> {
    let mut toks = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let c = s[i..].chars().next().unwrap();
        if c == '{'
            && let Some((name, regex, len)) = placeholder(&s[i..])
        {
            toks.push(Tok::Var(name, regex));
            i += len;
            continue;
        }
        toks.push(match c {
            '[' => Tok::Open,
            ']' => Tok::Close,
            c => Tok::Lit(c),
        });
        i += c.len_utf8();
    }
    toks
}

/// `FastRoute\RouteParser\Std::parse`: one part list per optional-segment variant, least specific first.
pub fn parse(route: &str) -> Result<Vec<Vec<Part>>> {
    let trimmed = route.trim_end_matches(']');
    let num_optionals = route.len() - trimmed.len();
    let toks = tokenize(trimmed);
    let mut segments: Vec<Vec<&Tok>> = vec![vec![]];
    for t in &toks {
        match t {
            Tok::Open => segments.push(vec![]),
            t => segments.last_mut().unwrap().push(t),
        }
    }
    if num_optionals != segments.len() - 1 {
        return Err(if toks.iter().any(|t| matches!(t, Tok::Close)) {
            Error::msg("Optional segments can only occur at the end of a route")
        } else {
            Error::msg("Number of opening '[' and closing ']' does not match")
        });
    }
    let mut current: Vec<&Tok> = Vec::new();
    let mut datas = Vec::new();
    for (n, segment) in segments.into_iter().enumerate() {
        if segment.is_empty() && n != 0 {
            return Err(Error::msg("Empty optional part"));
        }
        current.extend(segment);
        datas.push(to_parts(&current));
    }
    Ok(datas)
}

fn to_parts(toks: &[&Tok]) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut lit = String::new();
    for t in toks {
        match t {
            Tok::Lit(c) => lit.push(*c),
            Tok::Close => lit.push(']'),
            Tok::Open => lit.push('['),
            Tok::Var(name, regex) => {
                if !lit.is_empty() {
                    parts.push(Part::Static(std::mem::take(&mut lit)));
                }
                let regex = regex.clone().unwrap_or_else(|| DEFAULT_DISPATCH_REGEX.into());
                parts.push(Part::Var { name: name.clone(), regex });
            }
        }
    }
    if !lit.is_empty() || parts.is_empty() {
        parts.push(Part::Static(lit));
    }
    parts
}

struct VarRoute {
    source: String,
    regex: Regex,
    vars: Vec<String>,
    route: usize,
}

/// Collects routes and validates them like FastRoute's `RegexBasedAbstract` generator.
#[derive(Default)]
pub struct RouterBuilder {
    statics: Vec<(String, HashMap<String, usize>)>,
    vars: Vec<(String, Vec<VarRoute>)>,
}

fn slot<'a, T: Default>(list: &'a mut Vec<(String, T)>, method: &str) -> &'a mut T {
    let pos = list.iter().position(|(m, _)| m == method).unwrap_or_else(|| {
        list.push((method.to_string(), T::default()));
        list.len() - 1
    });
    &mut list[pos].1
}

impl RouterBuilder {
    /// Registers `pattern` for every method, pointing at route index `route`.
    pub fn add(&mut self, methods: &[String], pattern: &str, route: usize) -> Result<()> {
        let datas = parse(pattern)?;
        for method in methods {
            for data in &datas {
                match data.as_slice() {
                    [Part::Static(s)] => self.add_static(method, s, route)?,
                    _ => self.add_variable(method, data, route)?,
                }
            }
        }
        Ok(())
    }

    fn add_static(&mut self, method: &str, path: &str, route: usize) -> Result<()> {
        if self.statics.iter().any(|(m, map)| m == method && map.contains_key(path)) {
            return Err(Error::msg(format!("Cannot register two routes matching \"{path}\" for method \"{method}\"")));
        }
        if let Some((_, vars)) = self.vars.iter().find(|(m, _)| m == method)
            && let Some(v) = vars.iter().find(|v| v.regex.is_match(path))
        {
            return Err(Error::msg(format!(
                "Static route \"{path}\" is shadowed by previously defined variable route \"{}\" for method \"{method}\"",
                v.source
            )));
        }
        slot(&mut self.statics, method).insert(path.to_string(), route);
        Ok(())
    }

    fn add_variable(&mut self, method: &str, parts: &[Part], route: usize) -> Result<()> {
        let mut source = String::new();
        let mut vars: Vec<String> = Vec::new();
        for part in parts {
            match part {
                Part::Static(s) => source.push_str(&regex::escape(s)),
                Part::Var { name, regex } => {
                    if vars.contains(name) {
                        return Err(Error::msg(format!("Cannot use the same placeholder \"{name}\" twice")));
                    }
                    let compiled = Regex::new(regex)
                        .map_err(|e| Error::msg(format!("Invalid regex \"{regex}\" for parameter \"{name}\": {e}")))?;
                    if compiled.captures_len() > 1 {
                        return Err(Error::msg(format!(
                            "Regex \"{regex}\" for parameter \"{name}\" contains a capturing group"
                        )));
                    }
                    vars.push(name.clone());
                    source.push_str(&format!("({regex})"));
                }
            }
        }
        let list = slot(&mut self.vars, method);
        if list.iter().any(|v| v.source == source) {
            return Err(Error::msg(format!("Cannot register two routes matching \"{source}\" for method \"{method}\"")));
        }
        let regex = Regex::new(&format!("^(?:{source})$")).map_err(Error::new)?;
        list.push(VarRoute { source, regex, vars, route });
        Ok(())
    }

    pub fn build(self) -> Result<Router> {
        let vars = self
            .vars
            .into_iter()
            .map(|(m, routes)| {
                let set = RegexSet::new(routes.iter().map(|r| r.regex.as_str())).map_err(Error::new)?;
                Ok((m, VarGroup { set, routes }))
            })
            .collect::<Result<_>>()?;
        Ok(Router { statics: self.statics, vars })
    }
}

struct VarGroup {
    set: RegexSet,
    routes: Vec<VarRoute>,
}

/// Result of [`Router::dispatch`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dispatch {
    Found(usize, Vec<(String, String)>),
    NotFound,
    MethodNotAllowed,
}

/// The compiled dispatcher.
pub struct Router {
    statics: Vec<(String, HashMap<String, usize>)>,
    vars: Vec<(String, VarGroup)>,
}

impl Router {
    fn routing_results(&self, method: &str, uri: &str) -> Option<(usize, Vec<(String, String)>)> {
        if let Some(route) = self.statics.iter().find(|(m, _)| m == method).and_then(|(_, map)| map.get(uri)) {
            return Some((*route, vec![]));
        }
        let (_, group) = self.vars.iter().find(|(m, _)| m == method)?;
        Self::match_variable(group, uri)
    }

    fn match_variable(group: &VarGroup, uri: &str) -> Option<(usize, Vec<(String, String)>)> {
        let idx = group.set.matches(uri).iter().next()?;
        let route = &group.routes[idx];
        let caps = route.regex.captures(uri)?;
        let args = route
            .vars
            .iter()
            .enumerate()
            .map(|(i, name)| (name.clone(), caps.get(i + 1).map_or("", |m| m.as_str()).to_string()))
            .collect();
        Some((route.route, args))
    }

    /// Slim's `FastRouteDispatcher::dispatch`: exact method, then HEAD→GET, then `*`.
    pub fn dispatch(&self, method: &str, uri: &str) -> Dispatch {
        let found = self
            .routing_results(method, uri)
            .or_else(|| if method == "HEAD" { self.routing_results("GET", uri) } else { None })
            .or_else(|| self.routing_results("*", uri));
        match found {
            Some((route, args)) => Dispatch::Found(route, args),
            None if !self.allowed_methods(uri).is_empty() => Dispatch::MethodNotAllowed,
            None => Dispatch::NotFound,
        }
    }

    /// Methods with a route matching `uri`: static matches first, then variable, deduplicated.
    pub fn allowed_methods(&self, uri: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let statics = self.statics.iter().filter(|(_, map)| map.contains_key(uri)).map(|(m, _)| m);
        let vars = self.vars.iter().filter(|(_, g)| Self::match_variable(g, uri).is_some()).map(|(m, _)| m);
        for m in statics.chain(vars) {
            if !out.contains(m) {
                out.push(m.clone());
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(x: &str) -> Part {
        Part::Static(x.into())
    }
    fn v(n: &str, r: &str) -> Part {
        Part::Var { name: n.into(), regex: r.into() }
    }

    #[test]
    fn std_parser_cases_from_fastroute() {
        // SPEC: FR-1
        assert_eq!(parse("/test").unwrap(), vec![vec![s("/test")]]);
        assert_eq!(parse("/test/{param}").unwrap(), vec![vec![s("/test/"), v("param", "[^/]+")]]);
        assert_eq!(parse("/te{ param }st").unwrap(), vec![vec![s("/te"), v("param", "[^/]+"), s("st")]]);
        assert_eq!(parse("/test/{param:\\d+}").unwrap(), vec![vec![s("/test/"), v("param", "\\d+")]]);
        assert_eq!(parse("/test/{ param : \\d{1,9} }").unwrap(), vec![vec![s("/test/"), v("param", "\\d{1,9}")]]);
        assert_eq!(parse("/{path:.*}").unwrap(), vec![vec![s("/"), v("path", ".*")]]);
        assert_eq!(parse("/{param-name}").unwrap(), vec![vec![s("/"), v("param-name", "[^/]+")]]);
        assert_eq!(parse("").unwrap(), vec![vec![s("")]]);
        // SPEC: FR-2
        assert_eq!(parse("/test[opt]").unwrap(), vec![vec![s("/test")], vec![s("/testopt")]]);
        assert_eq!(
            parse("/test[/{param}[/{id:[0-9]+}]]").unwrap(),
            vec![
                vec![s("/test")],
                vec![s("/test/"), v("param", "[^/]+")],
                vec![s("/test/"), v("param", "[^/]+"), s("/"), v("id", "[0-9]+")],
            ]
        );
        assert_eq!(parse("[test]").unwrap(), vec![vec![s("")], vec![s("test")]]);
        assert_eq!(parse("/{foo-bar}[/{baz}]").unwrap().len(), 2);
    }

    #[test]
    fn std_parser_errors() {
        // SPEC: FR-2
        let err = |r: &str| parse(r).unwrap_err().to_string();
        assert_eq!(err("/test[opt"), "Number of opening '[' and closing ']' does not match");
        assert_eq!(err("/test[opt[opt2]"), "Number of opening '[' and closing ']' does not match");
        assert_eq!(err("/testopt]"), "Number of opening '[' and closing ']' does not match");
        assert_eq!(err("/test[]"), "Empty optional part");
        assert_eq!(err("/test[[opt]]"), "Empty optional part");
        assert_eq!(err("[[test]]"), "Empty optional part");
        assert_eq!(err("/test[/opt]/required"), "Optional segments can only occur at the end of a route");
    }

    fn router(routes: &[(&[&str], &str)]) -> Result<Router> {
        let mut b = RouterBuilder::default();
        for (i, (methods, pattern)) in routes.iter().enumerate() {
            let methods: Vec<String> = methods.iter().map(|m| m.to_string()).collect();
            b.add(&methods, pattern, i)?;
        }
        b.build()
    }

    fn found(id: usize, args: &[(&str, &str)]) -> Dispatch {
        Dispatch::Found(id, args.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect())
    }

    #[test]
    fn dispatch_found_cases() {
        // SPEC: FR-4
        let r = router(&[
            (&["GET"], "/resource/123/456"),
            (&["GET"], "/handler0/{name}"),
            (&["GET"], "/user/{id:[0-9]+}"),
            (&["GET"], "/user/{name}"),
            (&["GET"], "/opt[/{a}[/{b}]]"),
            (&["GET"], "/files/{path:.*}"),
        ])
        .unwrap();
        assert_eq!(r.dispatch("GET", "/resource/123/456"), found(0, &[]));
        assert_eq!(r.dispatch("GET", "/handler0/rdlowrey"), found(1, &[("name", "rdlowrey")]));
        assert_eq!(r.dispatch("GET", "/user/42"), found(2, &[("id", "42")]));
        assert_eq!(r.dispatch("GET", "/user/bob"), found(3, &[("name", "bob")]));
        assert_eq!(r.dispatch("GET", "/opt"), found(4, &[]));
        assert_eq!(r.dispatch("GET", "/opt/x"), found(4, &[("a", "x")]));
        assert_eq!(r.dispatch("GET", "/opt/x/y"), found(4, &[("a", "x"), ("b", "y")]));
        assert_eq!(r.dispatch("GET", "/files/a/b.txt"), found(5, &[("path", "a/b.txt")]));
        assert_eq!(r.dispatch("GET", "/user/"), Dispatch::NotFound);
        assert_eq!(r.dispatch("GET", "/resource/123/456/"), Dispatch::NotFound);
        assert_eq!(r.dispatch("GET", "/RESOURCE/123/456"), Dispatch::NotFound);
    }

    #[test]
    fn dispatch_fallbacks_and_allowed_methods() {
        // SPEC: FR-5
        let r = router(&[
            (&["GET"], "/a"),
            (&["POST", "PUT"], "/a"),
            (&["DELETE"], "/a/{x}"),
            (&["*"], "/any"),
            (&["HEAD"], "/head"),
            (&["GET"], "/head"),
        ])
        .unwrap();
        assert_eq!(r.dispatch("HEAD", "/a"), found(0, &[]));
        assert_eq!(r.dispatch("head", "/a"), Dispatch::MethodNotAllowed);
        assert_eq!(r.dispatch("HEAD", "/head"), found(4, &[]));
        assert_eq!(r.dispatch("PATCH", "/any"), found(3, &[]));
        assert_eq!(r.dispatch("PATCH", "/a"), Dispatch::MethodNotAllowed);
        assert_eq!(r.dispatch("PATCH", "/nope"), Dispatch::NotFound);
        // SPEC: FR-6
        assert_eq!(r.allowed_methods("/a"), ["GET", "POST", "PUT"]);
        assert_eq!(r.allowed_methods("/a/1"), ["DELETE"]);
        assert_eq!(r.allowed_methods("/any"), ["*"]);
    }

    #[test]
    fn registration_errors() {
        // SPEC: FR-3
        let err = |routes: &[(&[&str], &str)]| router(routes).err().unwrap().to_string();
        assert_eq!(err(&[(&["GET"], "/a"), (&["GET"], "/a")]), "Cannot register two routes matching \"/a\" for method \"GET\"");
        assert_eq!(
            err(&[(&["GET"], "/u/{x}"), (&["GET"], "/u/{y}")]),
            "Cannot register two routes matching \"/u/([^/]+)\" for method \"GET\""
        );
        assert_eq!(
            err(&[(&["GET"], "/u/{x}"), (&["GET"], "/u/me")]),
            "Static route \"/u/me\" is shadowed by previously defined variable route \"/u/([^/]+)\" for method \"GET\""
        );
        assert_eq!(err(&[(&["GET"], "/{x}/{x}")]), "Cannot use the same placeholder \"x\" twice");
        assert_eq!(
            err(&[(&["GET"], "/{x:(en|de)}")]),
            "Regex \"(en|de)\" for parameter \"x\" contains a capturing group"
        );
        // Static before variable is fine.
        assert!(router(&[(&["GET"], "/u/me"), (&["GET"], "/u/{x}")]).is_ok());
        assert!(router(&[(&["GET"], "/{x:(?:en|de)}")]).is_ok());
    }
}

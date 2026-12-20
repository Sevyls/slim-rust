//! # slim-view
//!
//! Templates for slim apps, inspired by `slim/twig-view`, built on
//! [MiniJinja](https://docs.rs/minijinja) (similar syntax, but not a complete Twig port).
//! It is an optional integration: `slim` itself does not depend on this crate.
//!
//! The [templates and views chapter](https://github.com/Sevyls/slim-rust/blob/main/docs/VIEWS.md)
//! explains setup, rendering, URL helpers, and differences from Twig. See also the
//! [getting-started guide](https://github.com/Sevyls/slim-rust/blob/main/docs/GUIDE.md#7-html-templates)
//! for adding `slim-view` to an application.
//!
//! ```
//! use slim::prelude::*;
//! use slim_view::{View, ViewMiddleware};
//!
//! let mut view = View::new();
//! view.env_mut().add_template("hello.html", "Hello {{ name }} from {{ url_for('hello', {'name': name}) }}").unwrap();
//!
//! let mut app = App::new();
//! app.get("/hello/{name}", |req: Request, res: Response, args: RouteArgs| async move {
//!     View::from_request(&req)?.render(res, "hello.html", json!({"name": &args["name"]}))
//! })
//! .set_name("hello");
//! app.add(ViewMiddleware::new(view));
//! ```
//!
//! Template functions (as in Twig-View): `url_for`, `full_url_for`, `is_current_url`,
//! `current_url`, `get_uri`, `base_path`.

use minijinja::value::{Object, Serde, Value, merge_maps};
use minijinja::{AutoEscape, Environment, ErrorKind, State, context};
use serde::Serialize;
use slim::{Middleware, Next, Request, Response, RouteParser, Uri};
use std::path::Path;
use std::sync::Arc;

/// The request attribute holding the request-bound view.
pub const ATTRIBUTE: &str = "view";

const RUNTIME: &str = "__slim_view_runtime";

/// Per-request data the template functions need.
#[derive(Debug)]
struct Runtime {
    parser: Arc<RouteParser>,
    uri: Uri,
    base_path: String,
}

impl Object for Runtime {}

/// A template environment (Twig-View's `Twig`). Cheap to clone.
#[derive(Clone)]
pub struct View {
    env: Arc<Environment<'static>>,
    runtime: Option<Value>,
}

impl Default for View {
    fn default() -> Self {
        Self::from_env(Environment::new())
    }
}

impl View {
    /// An empty environment (add templates with `env_mut().add_template`).
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads templates from a directory (`Twig::create($path)`).
    pub fn create(dir: impl AsRef<Path>) -> Self {
        let mut env = Environment::new();
        env.set_loader(minijinja::path_loader(dir.as_ref()));
        Self::from_env(env)
    }

    /// Wraps a configured environment and registers the Slim template functions.
    pub fn from_env(mut env: Environment<'static>) -> Self {
        env.add_function("url_for", url_for);
        env.add_function("full_url_for", full_url_for);
        env.add_function("is_current_url", is_current_url);
        env.add_function("current_url", current_url);
        env.add_function("get_uri", get_uri);
        env.add_function("base_path", base_path);
        Self { env: Arc::new(env), runtime: None }
    }

    /// The minijinja environment, to add templates, filters, functions or globals.
    pub fn env_mut(&mut self) -> &mut Environment<'static> {
        Arc::make_mut(&mut self.env)
    }

    pub fn env(&self) -> &Environment<'static> {
        &self.env
    }

    /// The request-bound view stored by [`ViewMiddleware`] (`Twig::fromRequest`).
    pub fn from_request(req: &Request) -> slim::Result<View> {
        req.attribute::<View>(ATTRIBUTE)
            .cloned()
            .ok_or_else(|| slim::Error::msg("Could not find a View in the request attributes"))
    }

    fn context(&self, data: impl Serialize) -> Value {
        let data = Value::from(Serde(data));
        match &self.runtime {
            Some(rt) => merge_maps([data, context! { __slim_view_runtime => rt.clone() }]),
            None => data,
        }
    }

    /// Renders a template to a string.
    pub fn fetch(&self, template: &str, data: impl Serialize) -> slim::Result<String> {
        Ok(self.env.get_template(template)?.render(self.context(data))?)
    }

    /// Renders one block of a template.
    pub fn fetch_block(&self, template: &str, block: &str, data: impl Serialize) -> slim::Result<String> {
        let mut captured = self.env.get_template(template)?.render_captured(self.context(data))?;
        Ok(captured.with_state_mut(|state| state.render_block(block))?)
    }

    /// Renders a template given as a string.
    pub fn fetch_from_string(&self, source: &str, data: impl Serialize) -> slim::Result<String> {
        Ok(self.env.render_str(source, self.context(data))?)
    }

    /// Writes the rendered template into the response and sets `text/html`.
    pub fn render(&self, mut res: Response, template: &str, data: impl Serialize) -> slim::Result<Response> {
        res.write(self.fetch(template, data)?);
        Ok(res.with_header("Content-Type", "text/html; charset=utf-8"))
    }
}

/// Makes the view available to handlers as [`View::from_request`], bound to the request so the
/// URL functions work (Twig-View's `TwigMiddleware`).
#[derive(Clone)]
pub struct ViewMiddleware {
    view: View,
}

impl ViewMiddleware {
    pub fn new(view: View) -> Self {
        Self { view }
    }
}

impl Middleware for ViewMiddleware {
    async fn process(&self, req: Request, next: Next) -> slim::Result<Response> {
        let parser = req.route_parser().cloned().ok_or_else(|| slim::Error::msg("ViewMiddleware needs App::handle"))?;
        let runtime = Runtime { base_path: parser.base_path().to_string(), parser, uri: req.uri().clone() };
        let view = View { env: self.view.env.clone(), runtime: Some(Value::from_object(runtime)) };
        next.handle(req.with_attribute(ATTRIBUTE, view)).await
    }
}

// --- Template functions --------------------------------------------------------------------------

fn runtime(state: &State) -> Result<Arc<Runtime>, minijinja::Error> {
    state
        .lookup(RUNTIME)
        .and_then(|v| v.downcast_object::<Runtime>())
        .ok_or_else(|| minijinja::Error::new(ErrorKind::InvalidOperation, "URL functions need ViewMiddleware"))
}

fn pairs(v: Option<Value>) -> Result<Vec<(String, String)>, minijinja::Error> {
    let Some(v) = v.filter(|v| !v.is_undefined() && !v.is_none()) else { return Ok(vec![]) };
    let mut out = Vec::new();
    for key in v.try_iter()? {
        let value = v.get_item(&key)?;
        let value = value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string());
        out.push((key.to_string(), value));
    }
    Ok(out)
}

fn as_refs(pairs: &[(String, String)]) -> Vec<(&str, &str)> {
    pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect()
}

fn slim_err(e: slim::Error) -> minijinja::Error {
    minijinja::Error::new(ErrorKind::InvalidOperation, e.to_string())
}

/// URLs are escaped like Twig does (`htmlspecialchars`, which leaves `/` alone) instead of
/// minijinja's HTML escaping, which also escapes `/`.
fn url(state: &State, url: String) -> Value {
    match state.auto_escape() {
        AutoEscape::Html => Value::from_safe_string(slim::php::htmlspecialchars(&url)),
        _ => Value::from(url),
    }
}

fn url_for(state: &State, name: &str, data: Option<Value>, query: Option<Value>) -> Result<Value, minijinja::Error> {
    let (data, query) = (pairs(data)?, pairs(query)?);
    let u = runtime(state)?.parser.url_for(name, &as_refs(&data), &as_refs(&query)).map_err(slim_err)?;
    Ok(url(state, u))
}

fn full_url_for(state: &State, name: &str, data: Option<Value>, query: Option<Value>) -> Result<Value, minijinja::Error> {
    let rt = runtime(state)?;
    let (data, query) = (pairs(data)?, pairs(query)?);
    let u = rt.parser.full_url_for(&rt.uri, name, &as_refs(&data), &as_refs(&query)).map_err(slim_err)?;
    Ok(url(state, u))
}

fn is_current_url(state: &State, name: &str, data: Option<Value>) -> Result<bool, minijinja::Error> {
    let rt = runtime(state)?;
    let data = pairs(data)?;
    let url = rt.parser.url_for(name, &as_refs(&data), &[]).map_err(slim_err)?;
    Ok(url == format!("{}{}", rt.base_path, rt.uri.path()))
}

fn current_url(state: &State, with_query_string: Option<bool>) -> Result<Value, minijinja::Error> {
    let rt = runtime(state)?;
    let mut url = format!("{}{}", rt.base_path, rt.uri.path());
    if let Some(q) = rt.uri.query().filter(|q| with_query_string.unwrap_or(false) && !q.is_empty()) {
        url.push('?');
        url.push_str(q);
    }
    Ok(self::url(state, url))
}

fn get_uri(state: &State) -> Result<Value, minijinja::Error> {
    Ok(url(state, runtime(state)?.uri.to_string()))
}

fn base_path(state: &State) -> Result<Value, minijinja::Error> {
    Ok(url(state, runtime(state)?.base_path.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use slim::prelude::*;

    fn app() -> App {
        let mut view = View::new();
        let env = view.env_mut();
        env.add_template("page.html", "{% block title %}T:{{ title }}{% endblock %}|{% block body %}B{% endblock %}").unwrap();
        env.add_template(
            "urls.html",
            "{{ url_for('user', {'id': 5}, {'tab': 'a b'}) }}|{{ full_url_for('user', {'id': 5}) }}|\
             {% if is_current_url('user', {'id': 7}) %}yes{% endif %}|{% if not is_current_url('user', {'id': 5}) %}no{% endif %}|\
             {{ current_url() }}|{{ current_url(true) }}|{{ get_uri() }}|{{ base_path() }}",
        )
        .unwrap();
        let mut app = App::new();
        app.get("/users/{id}", |req: Request, res: Response| async move {
            View::from_request(&req)?.render(res, "urls.html", ())
        })
        .set_name("user");
        app.get("/page", |req: Request| async move {
            let view = View::from_request(&req)?;
            Ok::<_, slim::Error>(format!(
                "{}#{}#{}",
                view.fetch("page.html", json!({"title": "x"}))?,
                view.fetch_block("page.html", "title", json!({"title": "y"}))?,
                view.fetch_from_string("{{ 1 + 1 }}", ())?
            ))
        });
        app.add(ViewMiddleware::new(view));
        app
    }

    #[tokio::test]
    async fn fetch_render_and_blocks() {
        // SPEC: VIEW-1
        // SPEC: VIEW-2
        let res = app().handle(Request::get("/page")).await.unwrap();
        assert_eq!(res.text(), "T:x|B#T:y#2");
        assert!(View::from_request(&Request::get("/")).is_err());
    }

    #[tokio::test]
    async fn url_functions() {
        // SPEC: VIEW-3
        let res = app().handle(Request::get("http://example.com/users/7?q=1")).await.unwrap();
        assert_eq!(res.header_line("Content-Type"), "text/html; charset=utf-8");
        assert_eq!(
            res.text(),
            "/users/5?tab=a+b|http://example.com/users/5|yes|no|/users/7|/users/7?q=1|http://example.com/users/7?q=1|"
        );
    }

    #[test]
    fn functions_need_middleware() {
        let view = View::new();
        assert!(view.fetch_from_string("{{ url_for('x') }}", ()).is_err());
    }
}

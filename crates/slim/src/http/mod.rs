//! HTTP message types: Rust's PSR-7-inspired requests, responses, bodies, and uploads.
//!
//! The [HTTP requests and responses chapter](https://github.com/Sevyls/slim-rust/blob/main/docs/HTTP.md)
//! describes extractors, body parsing, uploads, response helpers, and server behavior.
//! Handler signatures and route inputs are covered in the
//! [routing chapter](https://github.com/Sevyls/slim-rust/blob/main/docs/ROUTING.md).

mod body;
mod request;
mod response;

pub use body::{Body, DEFAULT_BODY_LIMIT, UploadedFile};
pub use request::Request;
pub use response::{IntoStatusCode, Response};

use http::header::{HeaderName, HeaderValue};
use http::{HeaderMap, Version};
use std::any::Any;
use std::collections::HashMap;
use std::sync::Arc;

/// String-keyed request attributes (PSR-7 `getAttribute`/`withAttribute`) holding any value.
#[derive(Clone, Default)]
pub struct Attributes(HashMap<String, Arc<dyn Any + Send + Sync>>);

impl Attributes {
    pub fn get<T: 'static>(&self, name: &str) -> Option<&T> {
        self.0.get(name)?.downcast_ref()
    }

    pub fn insert<T: Send + Sync + 'static>(&mut self, name: &str, value: T) {
        self.0.insert(name.to_string(), Arc::new(value));
    }

    pub fn remove(&mut self, name: &str) {
        self.0.remove(name);
    }

    pub fn contains(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }
}

impl std::fmt::Debug for Attributes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}

fn header_name(name: &str) -> HeaderName {
    HeaderName::from_bytes(name.as_bytes()).unwrap_or_else(|_| panic!("invalid header name: {name:?}"))
}

fn header_value(value: &str) -> HeaderValue {
    HeaderValue::from_str(value).unwrap_or_else(|_| panic!("invalid header value: {value:?}"))
}

fn header_values<'a>(headers: &'a HeaderMap, name: &str) -> Vec<&'a str> {
    headers.get_all(name).iter().filter_map(|v| v.to_str().ok()).collect()
}

fn protocol_version(v: Version) -> &'static str {
    match v {
        Version::HTTP_09 => "0.9",
        Version::HTTP_10 => "1.0",
        Version::HTTP_2 => "2",
        Version::HTTP_3 => "3",
        _ => "1.1",
    }
}

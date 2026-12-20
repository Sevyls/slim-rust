use super::{Middleware, Next};
use crate::error::{Error, Result};
use crate::http::{DEFAULT_BODY_LIMIT, Request, Response};
use crate::php;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

/// A body parser: raw bytes → parsed body (`None` when the body cannot be parsed).
/// It must return an object, an array or `None`.
pub type BodyParser = Arc<dyn Fn(&[u8]) -> Option<Value> + Send + Sync>;

/// Parses JSON, form and (with features) XML and multipart bodies into `parsed_body`
/// (Slim `BodyParsingMiddleware`).
#[derive(Clone)]
pub struct BodyParsingMiddleware {
    parsers: HashMap<String, BodyParser>,
    limit: usize,
}

impl Default for BodyParsingMiddleware {
    fn default() -> Self {
        let mut m = Self { parsers: HashMap::new(), limit: DEFAULT_BODY_LIMIT };
        m.register_body_parser("application/json", parse_json);
        m.register_body_parser("application/x-www-form-urlencoded", parse_form);
        #[cfg(feature = "xml")]
        {
            m.register_body_parser("application/xml", xml::parse);
            m.register_body_parser("text/xml", xml::parse);
        }
        m
    }
}

fn parse_json(bytes: &[u8]) -> Option<Value> {
    serde_json::from_slice::<Value>(bytes).ok().filter(|v| v.is_object() || v.is_array())
}

fn parse_form(bytes: &[u8]) -> Option<Value> {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    Some(php::parse_str(&String::from_utf8_lossy(&bytes[..end])))
}

fn is_empty(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => true,
        Some(Value::Object(m)) => m.is_empty(),
        Some(Value::Array(a)) => a.is_empty(),
        _ => false,
    }
}

impl BodyParsingMiddleware {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds or replaces the parser for a media type.
    pub fn register_body_parser(&mut self, media_type: &str, parser: impl Fn(&[u8]) -> Option<Value> + Send + Sync + 'static) -> &mut Self {
        self.parsers.insert(media_type.to_string(), Arc::new(parser));
        self
    }

    pub fn has_body_parser(&self, media_type: &str) -> bool {
        self.parsers.contains_key(media_type)
    }

    pub fn body_parser(&self, media_type: &str) -> Result<BodyParser> {
        self.parsers.get(media_type).cloned().ok_or_else(|| Error::msg(format!("No parser for type {media_type}")))
    }

    /// Maximum body size buffered for parsing (default 8 MiB). Larger bodies get 413.
    pub fn set_body_limit(&mut self, bytes: usize) -> &mut Self {
        self.limit = bytes;
        self
    }

    fn parser_for(&self, media_type: &str) -> Option<&BodyParser> {
        self.parsers.get(media_type).or_else(|| {
            let (_, suffix) = media_type.rsplit_once('+')?;
            self.parsers.get(&format!("application/{suffix}"))
        })
    }

    async fn parse_body(&self, req: &mut Request) -> Result<Option<Value>> {
        let Some(media_type) = req.media_type() else { return Ok(None) };
        #[cfg(feature = "multipart")]
        if media_type == "multipart/form-data" {
            return multipart::parse(req, self.limit).await;
        }
        let Some(parser) = self.parser_for(&media_type).cloned() else { return Ok(None) };
        let parsed = parser(req.body_mut().collect(self.limit).await?);
        match parsed {
            Some(v) if !(v.is_object() || v.is_array()) => {
                Err(Error::msg("Request body media type parser return value must be an array, an object, or null"))
            }
            other => Ok(other),
        }
    }
}

impl Middleware for BodyParsingMiddleware {
    async fn process(&self, mut req: Request, next: Next) -> Result<Response> {
        if is_empty(req.parsed_body()) {
            let parsed = self.parse_body(&mut req).await?;
            if parsed.is_some() {
                req = req.with_parsed_body(parsed);
            }
        }
        next.handle(req).await
    }
}

#[cfg(feature = "xml")]
mod xml {
    use quick_xml::events::{BytesStart, Event};
    use serde_json::{Map, Value};

    type Frame = (String, Map<String, Value>, String);

    fn start(e: &BytesStart<'_>) -> Option<Frame> {
        let name = e.name().as_ref().to_string();
        let mut attrs = Map::new();
        for a in e.attributes() {
            let a = a.ok()?;
            let key = format!("@{}", a.key.as_ref());
            let value = a.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok()?;
            attrs.insert(key, Value::String(value.into_owned()));
        }
        Some((name, attrs, String::new()))
    }

    fn finish((name, mut map, text): Frame) -> (String, Value) {
        let text = text.trim().to_string();
        if map.is_empty() {
            return (name, Value::String(text));
        }
        if !text.is_empty() {
            map.insert("#text".into(), Value::String(text));
        }
        (name, Value::Object(map))
    }

    fn attach(stack: &mut [Frame], root: &mut Option<Value>, (name, value): (String, Value)) {
        let Some(parent) = stack.last_mut() else {
            *root = Some(value);
            return;
        };
        match parent.1.get_mut(&name) {
            Some(Value::Array(items)) => items.push(value),
            Some(existing) => *existing = Value::Array(vec![existing.take(), value]),
            None => {
                parent.1.insert(name, value);
            }
        }
    }

    fn entity(name: &str) -> Option<String> {
        Some(match name {
            "amp" => "&".into(),
            "lt" => "<".into(),
            "gt" => ">".into(),
            "quot" => "\"".into(),
            "apos" => "'".into(),
            n if n.starts_with("#x") => char::from_u32(u32::from_str_radix(&n[2..], 16).ok()?)?.to_string(),
            n if n.starts_with('#') => char::from_u32(n[1..].parse().ok()?)?.to_string(),
            _ => return None,
        })
    }

    /// XML → JSON value: elements become objects keyed by child name (repeated children become
    /// arrays), attributes `@name`, text-only elements strings. Undefined entities fail, so no
    /// entity is ever expanded from a DTD.
    pub fn parse(bytes: &[u8]) -> Option<Value> {
        let mut reader = quick_xml::Reader::from_reader(bytes);
        let mut stack: Vec<Frame> = Vec::new();
        let mut root = None;
        let mut buf = Vec::new();
        loop {
            match reader.read_event_into(&mut buf).ok()? {
                Event::Start(e) => stack.push(start(&e)?),
                Event::Empty(e) => {
                    let frame = start(&e)?;
                    attach(&mut stack, &mut root, finish(frame));
                }
                Event::End(_) => {
                    let frame = stack.pop()?;
                    attach(&mut stack, &mut root, finish(frame));
                }
                Event::Text(t) => stack.last_mut()?.2.push_str(&t.xml10_content()),
                Event::CData(c) => stack.last_mut()?.2.push_str(c.as_ref()),
                Event::GeneralRef(r) => {
                    let resolved = entity(r.as_ref())?;
                    stack.last_mut()?.2.push_str(&resolved);
                }
                Event::Eof => break,
                _ => {}
            }
            buf.clear();
        }
        if !stack.is_empty() {
            return None;
        }
        Some(match root? {
            Value::String(s) if s.is_empty() => Value::Object(Map::new()),
            Value::String(s) => Value::Object(Map::from_iter([("#text".to_string(), Value::String(s))])),
            v => v,
        })
    }
}

#[cfg(feature = "multipart")]
mod multipart {
    use crate::error::{HttpError, Result};
    use crate::http::{Request, UploadedFile};
    use crate::php;
    use serde_json::Value;

    /// `multipart/form-data` → fields as parsed body (PHP `$_POST` bracket rules), files as uploaded files.
    pub async fn parse(req: &mut Request, limit: usize) -> Result<Option<Value>> {
        let boundary = multer::parse_boundary(req.content_type().unwrap_or(""))
            .map_err(|e| HttpError::bad_request().with_message(e.to_string()))?;
        let bytes = bytes::Bytes::copy_from_slice(req.body_mut().collect(limit).await?);
        let stream = futures_util::stream::once(async move { Ok::<_, std::convert::Infallible>(bytes) });
        let mut multipart = multer::Multipart::new(stream, boundary);
        let mut fields = Vec::new();
        let mut files = Vec::new();
        let bad = |e: multer::Error| HttpError::bad_request().with_message(e.to_string());
        while let Some(field) = multipart.next_field().await.map_err(bad)? {
            let name = field.name().unwrap_or_default().to_string();
            match field.file_name().map(str::to_string) {
                Some(filename) => {
                    let media_type = field.content_type().map(|m| m.to_string());
                    let data = field.bytes().await.map_err(bad)?;
                    files.push(UploadedFile { field_name: name, client_filename: Some(filename), client_media_type: media_type, data });
                }
                None => {
                    let text = field.text().await.map_err(bad)?;
                    fields.push(format!("{}={}", php::urlencode(&name), php::urlencode(&text)));
                }
            }
        }
        let taken = std::mem::take(req);
        *req = taken.with_uploaded_files(files);
        Ok(Some(php::parse_str(&fields.join("&"))))
    }
}

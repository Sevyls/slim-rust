//! Slim's four error renderers, output-compatible with `HtmlErrorRenderer`, `JsonErrorRenderer`,
//! `XmlErrorRenderer` and `PlainTextErrorRenderer`.

use super::Error;
use crate::php::htmlspecialchars;
use std::backtrace::BacktraceStatus;
use std::error::Error as StdError;

const DEFAULT_TITLE: &str = "Slim Application Error";
const DEFAULT_DESCRIPTION: &str = "A website error has occurred. Sorry for the temporary inconvenience.";

/// Error title: the [`HttpError`](super::HttpError)'s title, otherwise Slim's default.
pub fn error_title(e: &Error) -> &str {
    e.http().map_or(DEFAULT_TITLE, |h| h.title())
}

/// Error description: the [`HttpError`](super::HttpError)'s description, otherwise Slim's default.
pub fn error_description(e: &Error) -> &str {
    e.http().map_or(DEFAULT_DESCRIPTION, |h| h.description())
}

/// One entry of the error chain, as shown with `displayErrorDetails`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fragment {
    pub r#type: String,
    pub code: u16,
    pub message: String,
    pub file: String,
    pub line: u32,
    pub trace: String,
}

/// The error and its `source()` chain (PHP's `getPrevious()` chain).
pub fn fragments(e: &Error) -> Vec<Fragment> {
    let trace = match e.backtrace().status() {
        BacktraceStatus::Captured => e.backtrace().to_string(),
        _ => "(set RUST_BACKTRACE=1 to capture a backtrace)".to_string(),
    };
    let mut out = vec![Fragment {
        r#type: e.type_name().to_string(),
        code: e.http().map_or(0, |h| h.status().as_u16()),
        message: e.to_string(),
        file: e.location().file().to_string(),
        line: e.location().line(),
        trace,
    }];
    let mut source: Option<&dyn StdError> = e.inner().source();
    while let Some(s) = source {
        out.push(Fragment {
            r#type: debug_type_name(s),
            code: 0,
            message: s.to_string(),
            file: String::new(),
            line: 0,
            trace: String::new(),
        });
        source = s.source();
    }
    out
}

/// Best effort type name for a `dyn Error`: the leading identifier of its `Debug` output.
fn debug_type_name(e: &dyn StdError) -> String {
    let debug = format!("{e:?}");
    let name: String = debug.chars().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == ':').collect();
    if name.is_empty() { "Error".into() } else { name }
}

/// `HtmlErrorRenderer`.
pub fn html(e: &Error, display_error_details: bool) -> String {
    let html = if display_error_details {
        let f = &fragments(e)[0];
        format!(
            "<p>The application could not run because of the following error:</p><h2>Details</h2>\
             <div><strong>Type:</strong> {}</div><div><strong>Code:</strong> {}</div>\
             <div><strong>Message:</strong> {}</div><div><strong>File:</strong> {}</div>\
             <div><strong>Line:</strong> {}</div><h2>Trace</h2><pre>{}</pre>",
            htmlspecialchars(&f.r#type),
            f.code,
            htmlspecialchars(&f.message),
            htmlspecialchars(&f.file),
            f.line,
            htmlspecialchars(&f.trace),
        )
    } else {
        format!("<p>{}</p>", htmlspecialchars(error_description(e)))
    };
    render_html_body(error_title(e), &html)
}

/// The HTML page frame used by `HtmlErrorRenderer::renderHtmlBody`.
pub fn render_html_body(title: &str, html: &str) -> String {
    let title = htmlspecialchars(title);
    format!(
        "<!doctype html><html lang=\"en\">    <head>        <meta charset=\"utf-8\">        \
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">        \
         <title>{title}</title>        <style>            \
         body{{margin:0;padding:30px;font:12px/1.5 Helvetica,Arial,Verdana,sans-serif}}            \
         h1{{margin:0;font-size:48px;font-weight:normal;line-height:48px}}            \
         strong{{display:inline-block;width:65px}}        </style>    </head>    <body>        \
         <h1>{title}</h1>        <div>{html}</div>        \
         <a href=\"#\" onclick=\"window.history.go(-1)\">Go Back</a>    </body></html>"
    )
}

/// `JsonErrorRenderer` (pretty printed with 4 spaces, slashes not escaped).
pub fn json(e: &Error, display_error_details: bool) -> String {
    let mut error = serde_json::Map::new();
    error.insert("message".into(), error_title(e).into());
    if display_error_details {
        let chain = fragments(e)
            .into_iter()
            .map(|f| serde_json::json!({"type": f.r#type, "code": f.code, "message": f.message, "file": f.file, "line": f.line}))
            .collect();
        error.insert("exception".into(), serde_json::Value::Array(chain));
    }
    let mut out = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut out, serde_json::ser::PrettyFormatter::with_indent(b"    "));
    serde::Serialize::serialize(&error, &mut ser).expect("serializing a JSON map cannot fail");
    String::from_utf8(out).expect("serde_json writes UTF-8")
}

fn cdata(s: &str) -> String {
    format!("<![CDATA[{}]]>", s.replace("]]>", "]]]]><![CDATA[>"))
}

/// `XmlErrorRenderer`.
pub fn xml(e: &Error, display_error_details: bool) -> String {
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
    xml.push_str(&format!("<error>\n  <message>{}</message>\n", cdata(error_title(e))));
    if display_error_details {
        for f in fragments(e) {
            xml.push_str(&format!(
                "  <exception>\n    <type>{}</type>\n    <code>{}</code>\n    <message>{}</message>\n    <file>{}</file>\n    <line>{}</line>\n  </exception>\n",
                f.r#type,
                f.code,
                cdata(&f.message),
                f.file,
                f.line
            ));
        }
    }
    xml.push_str("</error>");
    xml
}

/// `PlainTextErrorRenderer`.
pub fn plain_text(e: &Error, display_error_details: bool) -> String {
    let mut text = format!("{}\n", error_title(e));
    if display_error_details {
        for (i, f) in fragments(e).iter().enumerate() {
            if i > 0 {
                text.push_str("\nPrevious Error:\n");
            }
            text.push_str(&format!(
                "Type: {}\nCode: {}\nMessage: {}\nFile: {}\nLine: {}\nTrace: {}",
                f.r#type, f.code, f.message, f.file, f.line, f.trace
            ));
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::{HttpError, RuntimeError};

    #[test]
    fn titles_and_descriptions() {
        // SPEC: REN-1
        let e = Error::from(HttpError::not_found());
        assert_eq!(error_title(&e), "404 Not Found");
        let e = Error::msg("boom");
        assert_eq!(error_title(&e), "Slim Application Error");
        assert_eq!(error_description(&e), "A website error has occurred. Sorry for the temporary inconvenience.");
    }

    #[test]
    fn html_renderer() {
        // SPEC: REN-2
        let e = Error::from(HttpError::new(400, "<b>\"quoted\"</b>"));
        let out = html(&e, false);
        assert!(out.starts_with("<!doctype html><html lang=\"en\">    <head>"));
        assert!(out.contains("<div><p></p></div>"));
        let out = html(&e, true);
        assert!(out.contains("<div><strong>Type:</strong> slim::error::HttpError</div>"));
        assert!(out.contains("<div><strong>Code:</strong> 400</div>"));
        assert!(out.contains("&lt;b&gt;&quot;quoted&quot;&lt;/b&gt;"));
        assert!(out.contains(&format!("<div><strong>File:</strong> {}</div>", file!())));
        let out = html(&Error::from(HttpError::forbidden()), false);
        assert!(out.contains("<title>403 Forbidden</title>"));
        assert!(out.contains("<h1>403 Forbidden</h1>"));
        assert!(out.contains("<p>You are not permitted to perform the requested operation.</p>"));
    }

    #[test]
    fn json_renderer() {
        // SPEC: REN-3
        let e = Error::from(HttpError::not_found().with_source(RuntimeError("inner/cause".into())));
        assert_eq!(json(&e, false), "{\n    \"message\": \"404 Not Found\"\n}");
        let out: serde_json::Value = serde_json::from_str(&json(&e, true)).unwrap();
        assert_eq!(out["exception"][0]["type"], "slim::error::HttpError");
        assert_eq!(out["exception"][0]["code"], 404);
        assert_eq!(out["exception"][1]["type"], "RuntimeError");
        assert_eq!(out["exception"][1]["message"], "inner/cause");
        assert!(json(&e, true).contains("inner/cause"));
    }

    #[test]
    fn xml_renderer() {
        // SPEC: REN-4
        let e = Error::msg("a ]]> b");
        assert_eq!(
            xml(&e, false),
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<error>\n  <message><![CDATA[Slim Application Error]]></message>\n</error>"
        );
        let out = xml(&e, true);
        assert!(out.contains("    <message><![CDATA[a ]]]]><![CDATA[> b]]></message>\n"));
        assert!(out.contains("    <type>slim::error::RuntimeError</type>\n    <code>0</code>\n"));
    }

    #[test]
    fn plain_text_renderer() {
        // SPEC: REN-5
        let e = Error::from(HttpError::bad_request().with_source(RuntimeError("cause".into())));
        assert_eq!(plain_text(&e, false), "400 Bad Request\n");
        let out = plain_text(&e, true);
        assert!(out.starts_with("400 Bad Request\nType: slim::error::HttpError\nCode: 400\nMessage: Bad request.\nFile: "));
        assert!(out.contains("\nPrevious Error:\nType: RuntimeError\nCode: 0\nMessage: cause\n"));
    }
}

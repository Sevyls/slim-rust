use crate::error::{BoxError, HttpError, Result};
use bytes::{Bytes, BytesMut};
use http_body::{Frame, SizeHint};
use http_body_util::BodyExt;
use http_body_util::combinators::BoxBody;
use std::pin::Pin;
use std::task::{Context, Poll};

/// Default limit when buffering a request body (PHP's `post_max_size` default is 8M).
pub const DEFAULT_BODY_LIMIT: usize = 8 * 1024 * 1024;

/// A message body (PSR-7 `StreamInterface`): either an in-memory buffer that can be
/// written to, or a stream (for example the incoming request body).
pub struct Body(Inner);

enum Inner {
    Full(BytesMut),
    Stream(BoxBody<Bytes, BoxError>),
}

impl Body {
    pub fn empty() -> Self {
        Self(Inner::Full(BytesMut::new()))
    }

    /// Wraps any `http_body::Body`.
    pub fn wrap<B>(body: B) -> Self
    where
        B: http_body::Body<Data = Bytes> + Send + Sync + 'static,
        B::Error: Into<BoxError>,
    {
        Self(Inner::Stream(body.map_err(Into::into).boxed()))
    }

    /// The buffered bytes, or `None` for a stream that has not been collected yet.
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match &self.0 {
            Inner::Full(b) => Some(b),
            Inner::Stream(_) => None,
        }
    }

    /// Size in bytes, if known.
    pub fn size(&self) -> Option<u64> {
        match &self.0 {
            Inner::Full(b) => Some(b.len() as u64),
            Inner::Stream(s) => http_body::Body::size_hint(s).exact(),
        }
    }

    /// True for an empty buffer or a finished stream.
    pub fn is_empty(&self) -> bool {
        match &self.0 {
            Inner::Full(b) => b.is_empty(),
            Inner::Stream(s) => http_body::Body::is_end_stream(s),
        }
    }

    /// Appends to the buffer (PSR-7 `$body->write()`).
    ///
    /// # Panics
    /// If the body is a stream.
    pub fn write(&mut self, data: impl AsRef<[u8]>) {
        match &mut self.0 {
            Inner::Full(b) => b.extend_from_slice(data.as_ref()),
            Inner::Stream(_) => panic!("cannot write to a streaming body"),
        }
    }

    /// Reads a stream fully into memory (at most `limit` bytes, else 413) and returns the bytes.
    /// The body keeps the buffered bytes, so it can be read again.
    pub async fn collect(&mut self, limit: usize) -> Result<&[u8]> {
        if let Inner::Stream(stream) = &mut self.0 {
            let mut buf = BytesMut::new();
            while let Some(frame) = stream.frame().await {
                if let Ok(data) = frame.map_err(crate::Error::from_boxed_error)?.into_data() {
                    if buf.len() + data.len() > limit {
                        return Err(HttpError::payload_too_large().into());
                    }
                    buf.extend_from_slice(&data);
                }
            }
            self.0 = Inner::Full(buf);
        }
        let Inner::Full(b) = &self.0 else { unreachable!() };
        if b.len() > limit {
            return Err(HttpError::payload_too_large().into());
        }
        Ok(b)
    }

    /// Body text (lossy UTF-8).
    ///
    /// # Panics
    /// If the body is a stream that has not been collected.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(self.as_bytes().expect("body is a stream; collect it first")).into_owned()
    }
}

impl Default for Body {
    fn default() -> Self {
        Self::empty()
    }
}

impl std::fmt::Debug for Body {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Inner::Full(b) => write!(f, "Body({} bytes)", b.len()),
            Inner::Stream(_) => f.write_str("Body(stream)"),
        }
    }
}

macro_rules! from_bytes {
    ($($t:ty),*) => {$(
        impl From<$t> for Body {
            fn from(v: $t) -> Self {
                Self(Inner::Full(BytesMut::from(&v[..])))
            }
        }
    )*};
}
from_bytes!(String, &str, Vec<u8>, &[u8], Bytes);

impl From<BytesMut> for Body {
    fn from(v: BytesMut) -> Self {
        Self(Inner::Full(v))
    }
}

impl From<()> for Body {
    fn from(_: ()) -> Self {
        Self::empty()
    }
}

impl http_body::Body for Body {
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, BoxError>>> {
        match &mut self.0 {
            Inner::Full(b) if b.is_empty() => Poll::Ready(None),
            Inner::Full(b) => Poll::Ready(Some(Ok(Frame::data(std::mem::take(b).freeze())))),
            Inner::Stream(s) => Pin::new(s).poll_frame(cx),
        }
    }

    fn is_end_stream(&self) -> bool {
        self.is_empty()
    }

    fn size_hint(&self) -> SizeHint {
        match &self.0 {
            Inner::Full(b) => SizeHint::with_exact(b.len() as u64),
            Inner::Stream(s) => s.size_hint(),
        }
    }
}

/// An uploaded file (PSR-7 `UploadedFileInterface`), held in memory.
#[derive(Debug, Clone)]
pub struct UploadedFile {
    /// Form field name.
    pub field_name: String,
    pub client_filename: Option<String>,
    pub client_media_type: Option<String>,
    pub data: Bytes,
}

impl UploadedFile {
    pub fn size(&self) -> usize {
        self.data.len()
    }

    /// Writes the file to `path` (PSR-7 `moveTo`).
    pub async fn move_to(&self, path: impl AsRef<std::path::Path>) -> std::io::Result<()> {
        tokio::fs::write(path, &self.data).await
    }
}

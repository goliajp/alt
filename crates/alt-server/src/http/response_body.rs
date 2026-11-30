//! The body of a response, of whatever kind its handler answers with.
use super::*;
use hyper::body::{Frame, SizeHint};
use std::{
    io,
    pin::Pin,
    task::{Context, Poll},
};

/// Every body a handler answers with, so that a response is boxed once, with its
/// observation, when it is handed to the router.
pub(super) enum ResponseBody {
    Full(Full<Bytes>),
    File(file_body::FileBody<tokio::fs::File>),
    Pack(pack_body::PackBody),
    Raw(raw_body::RawBody),
}
impl hyper::body::Body for ResponseBody {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, io::Error>>> {
        match self.get_mut() {
            Self::Full(body) => Pin::new(body)
                .poll_frame(cx)
                .map_err(|never| match never {}),
            Self::File(body) => Pin::new(body).poll_frame(cx),
            Self::Pack(body) => Pin::new(body).poll_frame(cx),
            Self::Raw(body) => Pin::new(body).poll_frame(cx),
        }
    }
    fn is_end_stream(&self) -> bool {
        match self {
            Self::Full(body) => body.is_end_stream(),
            Self::File(body) => body.is_end_stream(),
            Self::Pack(body) => body.is_end_stream(),
            Self::Raw(body) => body.is_end_stream(),
        }
    }
    fn size_hint(&self) -> SizeHint {
        match self {
            Self::Full(body) => body.size_hint(),
            Self::File(body) => body.size_hint(),
            Self::Pack(body) => body.size_hint(),
            Self::Raw(body) => body.size_hint(),
        }
    }
}
pub(super) fn full(bytes: impl Into<Bytes>) -> ResponseBody {
    ResponseBody::Full(Full::new(bytes.into()))
}

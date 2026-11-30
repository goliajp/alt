//! One accepted connection: bounded HTTP/1 framing around the router.
use super::{App, sources::Place};
use axum::{
    Router,
    body::Body,
    extract::ConnectInfo,
    http::{HeaderValue, Method, Request, Response, header},
};
use bytes::Bytes;
use hyper::{
    body::{Body as _, Frame, Incoming, SizeHint},
    server::conn::http1,
    service::{Service, service_fn},
};
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use std::{
    net::SocketAddr,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};
use tokio::net::TcpStream;

/// Marks a response whose handler wrote the Content-Length header itself.
#[derive(Clone)]
pub(super) struct DeclaredLength;

/// Marks a response whose connection is closed this long after it is answered.
#[derive(Clone)]
pub(super) struct Within(pub(super) Duration);

/// How long a connection lives: the time a connection is given, counted again
/// from every piece of a request body that comes on it, from everything that is
/// sent on it, and from the answer to a request of it. A connection on which a
/// body is sent or a response is read slowly and goes on is not over while it
/// does, nor is one whose request is being answered; one on which nothing moves
/// and nothing is asked is over when its time is.
pub(super) struct Life {
    each: Duration,
    until: Mutex<tokio::time::Instant>,
    /// the requests of the connection that have no answer yet
    asked: AtomicUsize,
    /// What is sent waits for the peer to take more, and the peer takes enough:
    /// whether it goes on taking is looked at window by window where it is sent
    pub(super) taken: AtomicBool,
    /// when the answer being sent is given up, where it has a time in all
    ends: Mutex<Option<tokio::time::Instant>>,
    /// told when that time is set
    set: tokio::sync::Notify,
}
impl Life {
    fn of(each: Duration) -> Self {
        Life {
            each,
            until: Mutex::new(tokio::time::Instant::now() + each),
            asked: AtomicUsize::new(0),
            taken: AtomicBool::new(false),
            ends: Mutex::new(None),
            set: tokio::sync::Notify::new(),
        }
    }
    fn ends(&self) -> Option<tokio::time::Instant> {
        *self.ends.lock().expect("connection")
    }
    pub(super) fn moved(&self) {
        *self.until.lock().expect("connection") = tokio::time::Instant::now() + self.each;
    }
    fn until(&self) -> tokio::time::Instant {
        *self.until.lock().expect("connection")
    }
}

/// A request from when it is handed to its handler to when the handler answers.
struct Asked(Arc<Life>);
impl Asked {
    fn of(life: &Arc<Life>) -> Self {
        life.asked.fetch_add(1, Ordering::AcqRel);
        Asked(life.clone())
    }
}
impl Drop for Asked {
    fn drop(&mut self) {
        self.0.asked.fetch_sub(1, Ordering::AcqRel);
        self.0.moved();
    }
}

/// An answer that has a time in all, until it is sent or given up.
struct Ending(Arc<Life>);
impl Ending {
    fn within(life: &Arc<Life>, time: Duration) -> Self {
        *life.ends.lock().expect("connection") = Some(tokio::time::Instant::now() + time);
        life.set.notify_one();
        Ending(life.clone())
    }
}
impl Drop for Ending {
    fn drop(&mut self) {
        *self.0.ends.lock().expect("connection") = None;
    }
}

/// The connection that is `serving`, for as long as it lives: to its end, to
/// when nothing moved on it and nothing was asked for its time, or to when
/// the answer being sent on it has had the time it has in all.
async fn lived(serving: impl Future, life: &Life) {
    tokio::pin!(serving);
    loop {
        let ends = life.ends();
        tokio::select! {
            _ = &mut serving => break,
            _ = life.set.notified() => {}
            _ = tokio::time::sleep_until(ends.unwrap_or_else(tokio::time::Instant::now)), if ends.is_some() => {
                if life.ends().is_some_and(|ends| ends <= tokio::time::Instant::now()) {
                    break;
                }
            }
            _ = tokio::time::sleep_until(life.until()) => {
                // how long a request is answered for is its handler's to bound
                let taken = life.taken.load(Ordering::Acquire);
                if life.asked.load(Ordering::Acquire) > 0 || taken {
                    life.moved();
                } else if life.until() <= tokio::time::Instant::now() {
                    break;
                }
            }
        }
    }
}

pub(super) async fn serve(socket: TcpStream, peer: SocketAddr, router: Router, state: &Arc<App>) {
    let (options, sources) = (&state.options, state.sources.clone());
    let life = Arc::new(Life::of(options.connection_timeout));
    let lives = life.clone();
    let mut builder = http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        .header_read_timeout(options.header_timeout)
        .max_headers(options.headers)
        .max_buf_size(options.header_bytes);
    let router = TowerToHyperService::new(router);
    let service = service_fn(move |request: Request<Incoming>| {
        let bodiless = request.body().is_end_stream();
        // of the address the request is from, where a proxy says whose it is
        let asked = sources.asked(peer, request.headers()).map(|place| {
            let (parts, body) = request.into_parts();
            let ended = Arc::new(AtomicBool::new(body.is_end_stream()));
            let life = lives.clone();
            let received = Received {
                body,
                ended: ended.clone(),
                life: life.clone(),
            };
            let mut request = Request::from_parts(parts, received);
            request.extensions_mut().insert(ConnectInfo(peer));
            let head = request.method() == Method::HEAD;
            (router.call(request), Asked::of(&life), (head, ended), place)
        });
        let lives = lives.clone();
        async move {
            let Ok((response, asked, (head, ended), place)) = asked else {
                let refused = crowded().map(Body::new);
                return Ok(outgoing(false, bodiless, refused, None, &lives));
            };
            let response = response.await?;
            drop(asked);
            let ended = ended.load(Ordering::Acquire);
            Ok::<_, std::convert::Infallible>(outgoing(head, ended, response, place, &lives))
        }
    });
    let socket = super::paced::Paced::new(socket, life.clone(), options.body_timeout);
    let serving = builder.serve_connection(TokioIo::new(socket), service);
    lived(serving, &life).await;
}

/// The request body as the handler receives it; notes that it was read to its end.
struct Received {
    body: Incoming,
    ended: Arc<AtomicBool>,
    life: Arc<Life>,
}
impl hyper::body::Body for Received {
    type Data = Bytes;
    type Error = hyper::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, hyper::Error>>> {
        let this = self.get_mut();
        let frame = Pin::new(&mut this.body).poll_frame(cx);
        if matches!(frame, Poll::Ready(Some(Ok(_)))) {
            this.life.moved();
        }
        if matches!(frame, Poll::Ready(None)) || this.body.is_end_stream() {
            this.ended.store(true, Ordering::Release);
        }
        frame
    }
    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }
    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

/// The router writes the length of every sized body into the headers and answers
/// HEAD with an empty one. The connection writes that length itself, after its own
/// headers, so only a length the handler declared stays in the header map.
///
/// A response to a request whose body was not read to its end is the last one on
/// its connection: the unread rest cannot be told apart from a next request. The
/// response says so, or the client sends its next request into a closed connection.
/// A request that is refused unread and brought no body leaves nothing behind: its
/// connection, which is a proxy's, goes on for the next caller.
fn outgoing(
    head: bool,
    ended: bool,
    response: Response<Body>,
    place: Option<Place>,
    life: &Arc<Life>,
) -> Response<Outgoing> {
    let (mut parts, body) = response.into_parts();
    if !ended {
        parts
            .headers
            .insert(header::CONNECTION, HeaderValue::from_static("close"));
    }
    let mut length = None;
    if parts.extensions.get::<DeclaredLength>().is_none() {
        let written = parts.headers.remove(header::CONTENT_LENGTH);
        if head {
            length = written.and_then(|value| value.to_str().ok()?.parse().ok());
        }
    }
    let within = parts.extensions.get::<Within>();
    let _ending = within.map(|within| Ending::within(life, within.0));
    let body = Outgoing {
        body,
        length,
        _place: place,
        _ending,
    };
    Response::from_parts(parts, body)
}

struct Outgoing {
    body: Body,
    /// the length of the body a HEAD request did not get
    length: Option<u64>,
    /// what the request has of its address's, to the end of its response
    _place: Option<Place>,
    /// the time the response has in all, where it has one
    _ending: Option<Ending>,
}
impl hyper::body::Body for Outgoing {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        Pin::new(&mut self.get_mut().body).poll_frame(cx)
    }
    fn is_end_stream(&self) -> bool {
        self.length.is_none() && self.body.is_end_stream()
    }
    fn size_hint(&self) -> SizeHint {
        match self.length {
            Some(length) => SizeHint::with_exact(length),
            None => self.body.size_hint(),
        }
    }
}

/// the answer to a request of an address that has as many under way as one may
fn crowded() -> Response<super::ResponseBody> {
    let mut output = super::respond::failure(
        429,
        alt_remote_protocol::ErrorCode::TemporarilyUnavailable,
        "Too many requests of this address are under way",
        None,
        alt_remote_protocol::Retry::SameRequest,
    );
    // a place is there again when any request of the address ends, and most
    // end within the second
    let soon = header::HeaderValue::from_static("1");
    output.headers_mut().insert(header::RETRY_AFTER, soon);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a connection that sends a piece every five milliseconds, four hundred in all
    async fn sending(life: Arc<Life>, sent: Arc<AtomicUsize>, within: Option<Duration>) {
        let _ending = within.map(|within| Ending::within(&life, within));
        for _ in 0..400 {
            tokio::time::sleep(Duration::from_millis(5)).await;
            life.moved();
            sent.fetch_add(1, Ordering::AcqRel);
        }
    }

    #[tokio::test]
    async fn an_answer_with_a_time_in_all_is_given_up_when_that_is_over_though_it_moves() {
        let life = Arc::new(Life::of(Duration::from_secs(3600)));
        let sent = Arc::new(AtomicUsize::new(0));
        let within = Some(Duration::from_millis(50));
        lived(sending(life.clone(), sent.clone(), within), &life).await;
        // it had two seconds of pieces to send and was let go of before
        assert!(sent.load(Ordering::Acquire) < 400);
        // what it held went with it
        assert!(life.ends().is_none());
    }

    #[tokio::test]
    async fn a_response_marked_with_a_time_in_all_has_it_from_when_it_is_answered_until_it_is_dropped()
     {
        let life = Arc::new(Life::of(Duration::from_secs(3600)));
        let plain = outgoing(false, true, Response::new(Body::empty()), None, &life);
        assert!(life.ends().is_none());
        drop(plain);
        let mut marked = Response::new(Body::empty());
        marked
            .extensions_mut()
            .insert(Within(Duration::from_secs(60)));
        let before = tokio::time::Instant::now();
        let marked = outgoing(false, true, marked, None, &life);
        let ends = life.ends().expect("a time in all");
        assert!(ends >= before + Duration::from_secs(60));
        assert!(ends <= tokio::time::Instant::now() + Duration::from_secs(60));
        drop(marked);
        assert!(life.ends().is_none());
    }

    #[tokio::test]
    async fn an_answer_without_one_and_a_connection_whose_answer_was_sent_in_time_go_on() {
        let life = Arc::new(Life::of(Duration::from_secs(3600)));
        let sent = Arc::new(AtomicUsize::new(0));
        lived(sending(life.clone(), sent.clone(), None), &life).await;
        assert_eq!(sent.load(Ordering::Acquire), 400);
        // sent within its time, and the connection is there past that time
        let (lives, sent) = (life.clone(), Arc::new(AtomicUsize::new(0)));
        let count = sent.clone();
        let serving = async move {
            drop(Ending::within(&lives, Duration::from_millis(20)));
            tokio::time::sleep(Duration::from_millis(100)).await;
            count.fetch_add(1, Ordering::AcqRel);
        };
        lived(serving, &life).await;
        assert_eq!(sent.load(Ordering::Acquire), 1);
    }
}

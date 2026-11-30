//! The bytes of a file of a repository, sent as they are read from where
//! they are stored: what is held of the file at once is one frame of it. A
//! frame is read and inflated on a thread that may wait for the disk, as a
//! file sent from the disk is: the thread that serves connections waits for
//! none of it.
use bytes::Bytes;
use hyper::body::{Body, Frame, SizeHint};
use std::{
    future::Future,
    io::{self, Read},
    pin::Pin,
    task::{Context, Poll, ready},
};
use tokio::task::JoinHandle;

/// the most bytes of one frame
const FRAME: usize = 65536;

type Rest = Box<dyn Read + Send + Sync>;

pub(super) struct RawBody {
    head: Vec<u8>,
    rest: Option<Rest>,
    /// the frame being read, with what it is read from
    reading: Option<JoinHandle<(Rest, io::Result<Vec<u8>>)>>,
    remaining: u64,
    /// the place of a large file, until it is sent or given up
    _place: Option<crate::browse::Place>,
}

impl RawBody {
    pub(super) fn new(body: crate::browse::RawBody, place: Option<crate::browse::Place>) -> Self {
        RawBody {
            head: body.head,
            rest: body.rest,
            reading: None,
            remaining: body.len,
            _place: place,
        }
    }

    /// the next bytes of the file: none where it ends before its length
    fn poll_next(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<Vec<u8>>> {
        if !self.head.is_empty() {
            return Poll::Ready(Ok(std::mem::take(&mut self.head)));
        }
        if self.reading.is_none() {
            let Some(mut rest) = self.rest.take() else {
                return Poll::Ready(Ok(Vec::new()));
            };
            let most = self.remaining.min(FRAME as u64);
            self.reading = Some(tokio::task::spawn_blocking(move || {
                let mut frame = Vec::new();
                let read = (&mut rest).take(most).read_to_end(&mut frame);
                (rest, read.map(|_| frame))
            }));
        }
        let reading = self.reading.as_mut().expect("a frame being read");
        let read = ready!(Pin::new(reading).poll(cx));
        self.reading = None;
        let (rest, frame) = read.map_err(io::Error::other)?;
        self.rest = Some(rest);
        Poll::Ready(frame)
    }
}

impl Body for RawBody {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, io::Error>>> {
        let this = self.get_mut();
        if this.remaining == 0 {
            return Poll::Ready(None);
        }
        let frame = match ready!(this.poll_next(cx)) {
            Ok(frame) if !frame.is_empty() => {
                this.remaining -= (frame.len() as u64).min(this.remaining);
                Ok(Frame::data(Bytes::from(frame)))
            }
            Ok(_) => Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "file ended before its declared length",
            )),
            Err(error) => Err(error),
        };
        if frame.is_err() {
            this.remaining = 0;
        }
        Poll::Ready(Some(frame))
    }

    fn is_end_stream(&self) -> bool {
        self.remaining == 0
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.remaining)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;

    /// a file that says how much of it was asked for at once
    struct Counted(
        io::Cursor<Vec<u8>>,
        std::sync::Arc<std::sync::atomic::AtomicUsize>,
    );
    impl Read for Counted {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            let read = self.0.read(into)?;
            self.1.fetch_max(read, std::sync::atomic::Ordering::Relaxed);
            Ok(read)
        }
    }

    /// a file that says on which threads it was read
    struct Threads(
        io::Cursor<Vec<u8>>,
        std::sync::Arc<std::sync::Mutex<Vec<std::thread::ThreadId>>>,
    );
    impl Read for Threads {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            self.1.lock().unwrap().push(std::thread::current().id());
            self.0.read(into)
        }
    }

    #[tokio::test]
    async fn no_frame_is_read_on_the_thread_that_serves_the_connection() {
        let threads = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let file = vec![7u8; 3 * FRAME + 9];
        let body = crate::browse::RawBody {
            head: file[..9].to_vec(),
            rest: Some(Box::new(Threads(
                io::Cursor::new(file[9..].to_vec()),
                threads.clone(),
            ))),
            len: file.len() as u64,
        };
        let sent = RawBody::new(body, None).collect().await.unwrap().to_bytes();
        assert_eq!(sent, file);
        let threads = threads.lock().unwrap();
        // this test is polled on one thread, which is the one that serves here
        assert!(threads.len() >= 3);
        assert!(!threads.contains(&std::thread::current().id()));
    }

    #[tokio::test]
    async fn a_file_is_sent_frame_by_frame_to_its_length_and_one_that_ends_early_fails() {
        let most = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let file: Vec<u8> = (0..300_000u32).map(|at| at as u8).collect();
        for declared in [300_000u64, 299_990, 300_010] {
            let rest = Counted(io::Cursor::new(file[10..].to_vec()), most.clone());
            let body = crate::browse::RawBody {
                head: file[..10].to_vec(),
                rest: Some(Box::new(rest)),
                len: declared,
            };
            let mut body = RawBody::new(body, None);
            let (mut sent, mut frames, mut failed) = (Vec::new(), 0, false);
            while !body.is_end_stream() {
                assert_eq!(body.size_hint().exact(), Some(declared - sent.len() as u64));
                match body.frame().await.unwrap() {
                    Ok(frame) => {
                        let data = frame.into_data().unwrap();
                        assert!(data.len() <= FRAME);
                        sent.extend_from_slice(&data);
                        frames += 1;
                    }
                    Err(error) => {
                        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
                        failed = true;
                    }
                }
            }
            assert_eq!(failed, declared > 300_000, "{declared}");
            let told = (declared as usize).min(file.len());
            assert_eq!(sent, file[..told], "{declared}");
            assert!(frames >= 5, "{frames}");
        }
        // no more of the file was asked for at once than a frame holds
        assert!(most.load(std::sync::atomic::Ordering::Relaxed) <= FRAME);
    }
}

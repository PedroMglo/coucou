//! Provider port. Admission, credentials and durable accounting belong to the host.
//!
//! A request is prepared for one exact destination before entering this port.
//! Starting it never grants authority. Dropping a pending future/stream cancels
//! its transport; a shared cancellation flag also interrupts a stalled stream.
//! EOF and protocol completion are different facts. Neither verifies a goal.

use std::future::Future;
use std::pin::Pin;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

pub type ProviderFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, ProviderError>> + Send + 'a>>;

#[derive(Clone, Default)]
pub struct Cancellation(Arc<AtomicBool>);

impl Cancellation {
    pub fn from_flag(flag: Arc<AtomicBool>) -> Self {
        Self(flag)
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
    pub fn check(&self) -> Result<(), ProviderError> {
        if self.is_cancelled() {
            Err(ProviderError::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// Transport is deliberately opaque here (e.g. an already-built HTTP request).
/// No Debug/serialization: it can contain private text and credentials.
pub struct Request<T> {
    pub model: String,
    pub max_output_bytes: usize,
    pub transport: T,
}

/// Server snapshots, never estimates made from text. None means unavailable.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TokenUsage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ProviderError {
    InvalidRequest,
    Cancelled,
    Transport,
    /// Capped error body, for the host's existing private error/accounting path.
    Http {
        status: u16,
        body: Vec<u8>,
    },
    ResponseTooLarge,
    Provider(String),
    ContentAfterEnd,
}

/// Frames are transient evidence for the host ledger, never durable prompts.
/// WireFrame is emitted before validation errors/text, preserving accounting
/// even if an otherwise invalid provider response includes counters.
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    WireFrame(Vec<u8>),
    Usage(TokenUsage),
    TextDelta(String),
}

pub trait ProviderStream: Send {
    fn next(&mut self) -> ProviderFuture<'_, Option<Event>>;
    fn protocol_complete(&self) -> bool;
    fn accepted_output_bytes(&self) -> u64;
}

pub trait Provider: Send + Sync {
    type Transport: Send;
    type Stream: ProviderStream;
    fn start(
        &self,
        request: Request<Self::Transport>,
        cancellation: Cancellation,
    ) -> ProviderFuture<'_, Self::Stream>;
}

/// Scripted provider for port clients. Exhaustion and cancellation fail closed.
pub struct FakeProvider {
    events: std::sync::Mutex<Option<Vec<Result<Event, ProviderError>>>>,
    complete: bool,
}

impl FakeProvider {
    pub fn new(events: Vec<Result<Event, ProviderError>>, complete: bool) -> Self {
        Self {
            events: std::sync::Mutex::new(Some(events)),
            complete,
        }
    }
}

pub struct FakeStream {
    events: std::collections::VecDeque<Result<Event, ProviderError>>,
    cancellation: Cancellation,
    complete: bool,
    ended: bool,
    failed: bool,
    bytes: u64,
    limit: usize,
}

impl Provider for FakeProvider {
    type Transport = ();
    type Stream = FakeStream;
    fn start(
        &self,
        request: Request<()>,
        cancellation: Cancellation,
    ) -> ProviderFuture<'_, FakeStream> {
        Box::pin(async move {
            cancellation.check()?;
            if request.model.is_empty() || request.max_output_bytes == 0 {
                return Err(ProviderError::InvalidRequest);
            }
            let events = self
                .events
                .lock()
                .unwrap()
                .take()
                .ok_or(ProviderError::InvalidRequest)?;
            Ok(FakeStream {
                events: events.into(),
                cancellation,
                complete: self.complete,
                ended: false,
                failed: false,
                bytes: 0,
                limit: request.max_output_bytes,
            })
        })
    }
}

impl ProviderStream for FakeStream {
    fn next(&mut self) -> ProviderFuture<'_, Option<Event>> {
        Box::pin(async move {
            self.cancellation.check()?;
            if self.failed {
                return Err(ProviderError::InvalidRequest);
            }
            let event = match self.events.pop_front().transpose() {
                Ok(event) => event,
                Err(error) => {
                    self.failed = true;
                    return Err(error);
                }
            };
            if let Some(Event::TextDelta(text)) = &event {
                if text.len() as u64 > (self.limit as u64).saturating_sub(self.bytes) {
                    self.failed = true;
                    return Err(ProviderError::ResponseTooLarge);
                }
                self.bytes += text.len() as u64;
            }
            self.ended = event.is_none();
            Ok(event)
        })
    }
    fn protocol_complete(&self) -> bool {
        self.ended && self.complete && !self.failed && !self.cancellation.is_cancelled()
    }
    fn accepted_output_bytes(&self) -> u64 {
        self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::Arc,
        task::{Context, Poll, Wake, Waker},
    };
    struct NoWake;
    impl Wake for NoWake {
        fn wake(self: Arc<Self>) {}
    }
    fn ready<T>(mut f: ProviderFuture<'_, T>) -> Result<T, ProviderError> {
        let waker = Waker::from(Arc::new(NoWake));
        match f.as_mut().poll(&mut Context::from_waker(&waker)) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("fake must not wait"),
        }
    }
    fn request(limit: usize) -> Request<()> {
        Request {
            model: "exact-model".into(),
            max_output_bytes: limit,
            transport: (),
        }
    }
    #[test]
    fn fake_stream_preserves_order_usage_and_distinguishes_eof() {
        let usage = TokenUsage {
            input_tokens: Some(5),
            output_tokens: Some(2),
            total_tokens: Some(7),
        };
        let fake = FakeProvider::new(
            vec![
                Ok(Event::TextDelta("Olá".into())),
                Ok(Event::Usage(usage.clone())),
            ],
            false,
        );
        let mut stream = ready(fake.start(request(4), Cancellation::default())).unwrap();
        assert_eq!(
            ready(stream.next()).unwrap(),
            Some(Event::TextDelta("Olá".into()))
        );
        assert_eq!(ready(stream.next()).unwrap(), Some(Event::Usage(usage)));
        assert_eq!(ready(stream.next()).unwrap(), None);
        assert!(!stream.protocol_complete());
        assert_eq!(stream.accepted_output_bytes(), 4);
        assert!(ready(fake.start(request(4), Cancellation::default())).is_err());
    }
    #[test]
    fn cancellation_and_byte_limits_interrupt_the_same_request() {
        let cancellation = Cancellation::default();
        let fake = FakeProvider::new(vec![Ok(Event::TextDelta("12345".into()))], true);
        let mut stream = ready(fake.start(request(4), cancellation.clone())).unwrap();
        assert_eq!(ready(stream.next()), Err(ProviderError::ResponseTooLarge));
        cancellation.cancel();
        assert_eq!(ready(stream.next()), Err(ProviderError::Cancelled));
        assert!(!stream.protocol_complete());
        let fake = FakeProvider::new(vec![], true);
        assert!(matches!(
            ready(fake.start(request(4), cancellation)),
            Err(ProviderError::Cancelled)
        ));
    }

    #[test]
    fn a_failed_fake_stream_cannot_resume_or_invent_completion() {
        let fake = FakeProvider::new(
            vec![
                Err(ProviderError::Transport),
                Ok(Event::TextDelta("late".into())),
            ],
            true,
        );
        let mut stream = ready(fake.start(request(100), Cancellation::default())).unwrap();
        assert_eq!(ready(stream.next()), Err(ProviderError::Transport));
        assert_eq!(ready(stream.next()), Err(ProviderError::InvalidRequest));
        assert_eq!(stream.accepted_output_bytes(), 0);
        assert!(!stream.protocol_complete());
    }
}

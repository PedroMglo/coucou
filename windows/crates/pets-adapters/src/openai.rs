//! Existing OpenAI-compatible text stream, used by LM Studio and custom servers.
//! The host supplies its exact-destination client and fully built request after
//! its own admission fence. This module cannot discover or switch destinations.

use pets_core::provider::{
    Cancellation, Event, Provider, ProviderError as Error, ProviderFuture, ProviderStream, Request,
    TokenUsage,
};
use serde_json::Value;
use std::{collections::VecDeque, time::Duration};

pub const MAX_LINE: usize = 1024 * 1024;
pub const MAX_ANSWER: usize = 4 * 1024 * 1024;
const MAX_ERROR_BODY: usize = 64 * 1024;
const MAX_SAFE: u64 = 9_007_199_254_740_991;

pub struct OpenAiCompatible {
    client: reqwest::Client,
}
impl OpenAiCompatible {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

async fn cancellable<T>(
    cancellation: &Cancellation,
    future: impl std::future::Future<Output = Result<T, Error>>,
) -> Result<T, Error> {
    cancellation.check()?;
    tokio::select! {
        biased;
        _ = async { while !cancellation.is_cancelled() { tokio::time::sleep(Duration::from_millis(25)).await; } } => Err(Error::Cancelled),
        result = future => { cancellation.check()?; result }
    }
}

impl Provider for OpenAiCompatible {
    type Transport = reqwest::Request;
    type Stream = OpenAiStream;
    fn start(
        &self,
        request: Request<reqwest::Request>,
        cancellation: Cancellation,
    ) -> ProviderFuture<'_, OpenAiStream> {
        Box::pin(async move {
            if request.model.is_empty()
                || request.max_output_bytes == 0
                || request.max_output_bytes > MAX_ANSWER
            {
                return Err(Error::InvalidRequest);
            }
            let response = cancellable(&cancellation, async {
                let mut response = self
                    .client
                    .execute(request.transport)
                    .await
                    .map_err(|_| Error::Transport)?;
                let status = response.status().as_u16();
                if status == 404 {
                    return Err(Error::Http {
                        status,
                        body: Vec::new(),
                    });
                }
                if !response.status().is_success() {
                    let mut body = Vec::new();
                    if response
                        .content_length()
                        .is_some_and(|size| size > MAX_ERROR_BODY as u64)
                    {
                        return Err(Error::Http { status, body });
                    }
                    loop {
                        match response.chunk().await {
                            Ok(Some(chunk))
                                if chunk.len() <= MAX_ERROR_BODY.saturating_sub(body.len()) =>
                            {
                                body.extend_from_slice(&chunk)
                            }
                            Ok(None) => break,
                            _ => {
                                body.clear();
                                break;
                            }
                        }
                    }
                    return Err(Error::Http { status, body });
                }
                Ok(response)
            })
            .await?;
            Ok(OpenAiStream {
                response,
                pending: VecDeque::new(),
                scanned: 0,
                events: VecDeque::new(),
                error: None,
                cancellation,
                eof: false,
                ended: false,
                failed: false,
                output_bytes: 0,
                limit: request.max_output_bytes,
            })
        })
    }
}

#[cfg(test)]
mod tests;

pub struct OpenAiStream {
    response: reqwest::Response,
    pending: VecDeque<u8>,
    scanned: usize,
    events: VecDeque<Event>,
    error: Option<Error>,
    cancellation: Cancellation,
    eof: bool,
    ended: bool,
    failed: bool,
    output_bytes: usize,
    limit: usize,
}

fn count(value: &Value) -> Option<u64> {
    value.as_u64().filter(|n| *n <= MAX_SAFE)
}

impl OpenAiStream {
    fn frame(&mut self, line: Vec<u8>) {
        // The accounting sink sees the original frame, even when text is refused.
        self.events.push_back(Event::WireFrame(line.clone()));
        let text = String::from_utf8_lossy(&line);
        let Some(payload) = text.strip_prefix("data:") else {
            return;
        };
        let payload = payload.trim();
        if payload == "[DONE]" {
            let framed = text
                .strip_prefix("data:")
                .unwrap()
                .trim_matches([' ', '\t', '\r', '\n']);
            if std::str::from_utf8(&line).is_ok() && framed == payload {
                self.ended = true;
            }
            return;
        }
        let Ok(value) = serde_json::from_str::<Value>(payload) else {
            return;
        };
        if let Some(usage) = value.get("usage").filter(|u| u.is_object()) {
            let input_tokens = count(&usage["prompt_tokens"]);
            let output_tokens = count(&usage["completion_tokens"]);
            let total_tokens = count(&usage["total_tokens"]).or_else(|| {
                input_tokens?
                    .checked_add(output_tokens?)
                    .filter(|n| *n <= MAX_SAFE)
            });
            self.events.push_back(Event::Usage(TokenUsage {
                input_tokens,
                output_tokens,
                total_tokens,
            }));
        }
        if let Some(message) = value.pointer("/error/message").and_then(Value::as_str) {
            self.error = Some(Error::Provider(message.into()));
            return;
        }
        if let Some(delta) = value
            .pointer("/choices/0/delta/content")
            .and_then(Value::as_str)
        {
            if self.ended {
                self.error = Some(Error::ContentAfterEnd);
            } else if delta.len() > self.limit.saturating_sub(self.output_bytes) {
                self.error = Some(Error::ResponseTooLarge);
            } else {
                self.output_bytes += delta.len();
                self.events.push_back(Event::TextDelta(delta.into()));
            }
        }
    }

    async fn next_inner(&mut self) -> Result<Option<Event>, Error> {
        loop {
            self.cancellation.check()?;
            if let Some(event) = self.events.pop_front() {
                return Ok(Some(event));
            }
            if let Some(error) = self.error.take() {
                self.failed = true;
                return Err(error);
            }
            if self.failed {
                return Err(Error::InvalidRequest);
            }
            if let Some(end) = self
                .pending
                .iter()
                .skip(self.scanned)
                .position(|b| *b == b'\n')
                .map(|at| at + self.scanned)
            {
                if end + 1 > MAX_LINE {
                    self.failed = true;
                    return Err(Error::ResponseTooLarge);
                }
                let line = self.pending.drain(..=end).collect();
                self.scanned = 0;
                self.frame(line);
                continue;
            }
            self.scanned = self.pending.len();
            if self.pending.len() > MAX_LINE {
                self.failed = true;
                return Err(Error::ResponseTooLarge);
            }
            if self.eof {
                if !self.pending.is_empty() {
                    let tail = self.pending.drain(..).collect();
                    self.frame(tail);
                    continue;
                }
                return Ok(None);
            }
            match self.response.chunk().await.map_err(|_| Error::Transport)? {
                Some(chunk) => self.pending.extend(chunk),
                None => self.eof = true,
            }
        }
    }
}

impl ProviderStream for OpenAiStream {
    fn next(&mut self) -> ProviderFuture<'_, Option<Event>> {
        Box::pin(async move {
            let cancellation = self.cancellation.clone();
            let result = cancellable(&cancellation, self.next_inner()).await;
            if result.is_err() {
                self.failed = true;
            }
            result
        })
    }
    fn protocol_complete(&self) -> bool {
        self.ended && !self.failed
    }
    fn accepted_output_bytes(&self) -> u64 {
        self.output_bytes as u64
    }
}

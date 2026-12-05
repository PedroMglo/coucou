use super::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

fn provider() -> OpenAiCompatible {
    OpenAiCompatible::new(
        reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap(),
    )
}
fn request(url: &str, limit: usize) -> Request<reqwest::Request> {
    Request { model: "exact-model".into(), max_output_bytes: limit,
        transport: reqwest::Client::new().post(url).bearer_auth("fixture-key")
            .body(r#"{"model":"exact-model","stream":true,"messages":[{"role":"user","content":"original"}]}"#)
            .build().unwrap() }
}

async fn serve(
    status: &str,
    headers: &str,
    bytes: Vec<u8>,
) -> (String, tokio::task::JoinHandle<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "http://{}/v1/chat/completions",
        listener.local_addr().unwrap()
    );
    let head = format!(
        "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n",
        bytes.len()
    );
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut received = Vec::new();
        let mut buffer = [0; 4096];
        let start = loop {
            let n = socket.read(&mut buffer).await.unwrap();
            assert!(n > 0);
            received.extend_from_slice(&buffer[..n]);
            if let Some(at) = received.windows(4).position(|w| w == b"\r\n\r\n") {
                break at + 4;
            }
        };
        let head_text = String::from_utf8_lossy(&received[..start]);
        let size = head_text
            .lines()
            .find_map(|line| {
                line.to_lowercase()
                    .strip_prefix("content-length:")?
                    .trim()
                    .parse::<usize>()
                    .ok()
            })
            .unwrap_or(0);
        while received.len() < start + size {
            let n = socket.read(&mut buffer).await.unwrap();
            assert!(n > 0);
            received.extend_from_slice(&buffer[..n]);
        }
        socket.write_all(head.as_bytes()).await.unwrap();
        // Split every UTF-8 character and delimiter across transport writes.
        let chunk_size = if bytes.len() > 4096 { 4096 } else { 3 };
        for chunk in bytes.chunks(chunk_size) {
            if socket.write_all(chunk).await.is_err() {
                break;
            }
            tokio::task::yield_now().await;
        }
        received
    });
    (url, server)
}

async fn collect(stream: &mut OpenAiStream) -> Result<Vec<Event>, Error> {
    let mut events = Vec::new();
    while let Some(event) = stream.next().await? {
        events.push(event);
    }
    Ok(events)
}

#[tokio::test]
async fn exact_request_streams_fragmented_unicode_usage_and_tail_without_newline() {
    let bytes = concat!(
        ": keepalive\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"Olá 🌍\"}}]}\n\n",
        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":2}}\n",
        "data: [DONE]"
    )
    .as_bytes()
    .to_vec();
    let (url, server) = serve(
        "200 OK",
        "Content-Type: text/event-stream\r\n",
        bytes.clone(),
    )
    .await;
    let p = provider();
    let mut stream = p
        .start(request(&url, 1024), Cancellation::default())
        .await
        .unwrap();
    let events = collect(&mut stream).await.unwrap();
    let text: String = events
        .iter()
        .filter_map(|e| {
            if let Event::TextDelta(t) = e {
                Some(t.as_str())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(text, "Olá 🌍");
    assert_eq!(stream.accepted_output_bytes(), text.len() as u64);
    assert!(stream.protocol_complete());
    assert!(events.contains(&Event::Usage(TokenUsage {
        input_tokens: Some(5),
        output_tokens: Some(2),
        total_tokens: Some(7)
    })));
    let wire: Vec<u8> = events
        .iter()
        .filter_map(|e| {
            if let Event::WireFrame(b) = e {
                Some(b.as_slice())
            } else {
                None
            }
        })
        .flatten()
        .copied()
        .collect();
    assert_eq!(wire, bytes);
    let original = String::from_utf8(server.await.unwrap()).unwrap();
    assert!(original.starts_with("POST /v1/chat/completions HTTP/1.1"));
    assert!(original.contains("authorization: Bearer fixture-key"));
    assert!(original.ends_with(
        r#"{"model":"exact-model","stream":true,"messages":[{"role":"user","content":"original"}]}"#
    ));
}

#[tokio::test]
async fn eof_and_finish_reason_do_not_invent_done_or_token_counts() {
    for ending in [
        "",
        "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n",
    ] {
        let bytes =
            format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"partial\"}}}}]}}\n{ending}");
        let (url, server) = serve("200 OK", "", bytes.into_bytes()).await;
        let p = provider();
        let mut stream = p
            .start(request(&url, 1024), Cancellation::default())
            .await
            .unwrap();
        let events = collect(&mut stream).await.unwrap();
        assert!(!stream.protocol_complete());
        assert!(!events.iter().any(|e| matches!(e, Event::Usage(_))));
        server.await.unwrap();
    }
}

#[tokio::test]
async fn accounting_frame_precedes_error_and_no_text_is_accepted_after_done() {
    let cases = [
        (
            "data: {\"usage\":{\"prompt_tokens\":8},\"error\":{\"message\":\"capacity\"}}\n",
            Error::Provider("capacity".into()),
        ),
        (
            "data: [DONE]\ndata: {\"choices\":[{\"delta\":{\"content\":\"late\"}}]}\n",
            Error::ContentAfterEnd,
        ),
        (
            "data: {\"choices\":[{\"delta\":{\"content\":\"ééé\"}}]}\n",
            Error::ResponseTooLarge,
        ),
    ];
    for (bytes, expected) in cases {
        let (url, server) = serve("200 OK", "", bytes.as_bytes().to_vec()).await;
        let p = provider();
        let mut stream = p
            .start(request(&url, 5), Cancellation::default())
            .await
            .unwrap();
        assert!(matches!(
            stream.next().await.unwrap(),
            Some(Event::WireFrame(_))
        ));
        assert_eq!(collect(&mut stream).await.unwrap_err(), expected);
        assert!(!stream.protocol_complete());
        server.await.unwrap();
    }
}

#[tokio::test]
async fn http_error_preserves_status_and_bounded_body_without_redirect_fallback() {
    for (status, headers, body, code) in [
        (
            "429 Too Many Requests",
            "",
            br#"{"error":{"message":"quota"},"usage":{"prompt_tokens":8}}"#.to_vec(),
            429,
        ),
        (
            "307 Temporary Redirect",
            "Location: http://127.0.0.1:1/other\r\n",
            Vec::new(),
            307,
        ),
        ("404 Not Found", "", Vec::new(), 404),
    ] {
        let (url, server) = serve(status, headers, body.clone()).await;
        let p = provider();
        match p.start(request(&url, 1024), Cancellation::default()).await {
            Err(Error::Http {
                status,
                body: actual,
            }) => {
                assert_eq!(status, code);
                assert_eq!(actual, body);
            }
            _ => panic!("expected exact HTTP status without another request"),
        }
        server.await.unwrap();
    }
}

#[tokio::test]
async fn oversized_error_body_is_not_retained() {
    let (url, server) = serve(
        "500 Internal Server Error",
        "",
        vec![b'x'; MAX_ERROR_BODY + 1],
    )
    .await;
    let p = provider();
    assert!(
        matches!(p.start(request(&url, 1024), Cancellation::default()).await,
        Err(Error::Http { status: 500, body }) if body.is_empty())
    );
    // The client may close while the fixture is writing the refused body.
    let _ = server.await;
}

#[tokio::test]
async fn cancellation_before_dispatch_never_connects() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let cancellation = Cancellation::default();
    cancellation.cancel();
    let p = provider();
    assert!(matches!(
        p.start(request(&url, 1024), cancellation).await,
        Err(Error::Cancelled)
    ));
    assert!(
        tokio::time::timeout(Duration::from_millis(30), listener.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn cancellation_interrupts_a_stalled_header_or_body_and_future_drop_closes_transport() {
    for send_header in [false, true] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (tx, rx) = tokio::sync::oneshot::channel();
        let cancellation = Cancellation::default();
        let cancel = cancellation.clone();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = [0; 4096];
            let mut received = Vec::new();
            while !received.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = socket.read(&mut buffer).await.unwrap();
                assert!(n > 0);
                received.extend_from_slice(&buffer[..n]);
            }
            if send_header {
                socket
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100000\r\n\r\n")
                    .await
                    .unwrap();
            }
            let _ = tx.send(());
            loop {
                match socket.read(&mut buffer).await {
                    Ok(0) | Err(_) => break,
                    _ => {}
                }
            }
        });
        let p = provider();
        let cancel_task = tokio::spawn(async move {
            rx.await.unwrap();
            tokio::task::yield_now().await;
            cancel.cancel();
        });
        let result = tokio::time::timeout(Duration::from_secs(1), async {
            match p.start(request(&url, 1024), cancellation).await {
                Err(error) => Err(error),
                Ok(mut stream) => stream.next().await.map(|_| ()),
            }
        })
        .await
        .unwrap();
        assert_eq!(result, Err(Error::Cancelled));
        cancel_task.await.unwrap();
        tokio::time::timeout(Duration::from_secs(1), server)
            .await
            .unwrap()
            .unwrap();
    }
}

#[tokio::test]
async fn dropping_a_pending_provider_future_closes_connection_without_retry() {
    let listener = std::sync::Arc::new(TcpListener::bind("127.0.0.1:0").await.unwrap());
    let url = format!("http://{}", listener.local_addr().unwrap());
    let accept = listener.clone();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut socket, _) = accept.accept().await.unwrap();
        let mut buffer = [0; 4096];
        assert!(socket.read(&mut buffer).await.unwrap() > 0);
        tx.send(()).unwrap();
        loop {
            match socket.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                _ => {}
            }
        }
    });
    let p = provider();
    let mut pending = p.start(request(&url, 1024), Cancellation::default());
    tokio::select! { biased; _ = rx => {}, result = &mut pending => { drop(result); panic!("server should stall"); } }
    drop(pending);
    tokio::time::timeout(Duration::from_secs(1), server)
        .await
        .unwrap()
        .unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(30), listener.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn only_content_deltas_render_and_nonstandard_done_is_not_completion() {
    let bytes = concat!(
        "data: not json\n",
        "data:{\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n",
        "data:{\"choices\":[{\"delta\":{\"content\":null,\"reasoning_content\":\"private\"}}]}\n",
        "data:{\"choices\":[{\"delta\":{\"content\":\"visible\"}}]}\n",
        "data: \u{00a0}[DONE]\n"
    );
    let (url, server) = serve("200 OK", "", bytes.as_bytes().to_vec()).await;
    let p = provider();
    let mut stream = p
        .start(request(&url, 1024), Cancellation::default())
        .await
        .unwrap();
    let events = collect(&mut stream).await.unwrap();
    let text: String = events
        .iter()
        .filter_map(|e| {
            if let Event::TextDelta(t) = e {
                Some(t.as_str())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(text, "visible");
    assert!(!stream.protocol_complete());
    server.await.unwrap();
}

#[tokio::test]
async fn both_terminated_and_unterminated_oversized_lines_are_bounded() {
    for newline in [false, true] {
        let mut bytes = vec![b'x'; MAX_LINE + 1];
        if newline {
            bytes.push(b'\n');
        }
        let (url, server) = serve("200 OK", "", bytes).await;
        let p = provider();
        let mut stream = p
            .start(request(&url, 1024), Cancellation::default())
            .await
            .unwrap();
        assert_eq!(collect(&mut stream).await, Err(Error::ResponseTooLarge));
        assert!(!stream.protocol_complete());
        drop(stream);
        let _ = server.await;
    }
}

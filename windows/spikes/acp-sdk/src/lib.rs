//! Offline ACP v1 comparison using written wire frames and the official SDK.

#[cfg(test)]
mod tests {
    use agent_client_protocol::v1::{
        Responder,
        schema::{
            CancelNotification, ContentBlock, InitializeRequest, NewSessionRequest,
            PermissionOptionKind, PromptRequest, RequestPermissionOutcome,
            RequestPermissionRequest, RequestPermissionResponse, SelectedPermissionOutcome,
            SessionId, SessionNotification, SessionUpdate, StopReason, TextContent,
        },
    };
    use agent_client_protocol::{Client, Error, Lines, schema::ProtocolVersion};
    use futures_util::{SinkExt, StreamExt, future::ready};
    use serde_json::{Value, json};
    use std::{
        io,
        path::PathBuf,
        pin::Pin,
        sync::{Arc, Mutex},
        task::{Context, Poll},
        time::Duration,
    };
    use tokio::{
        io::{
            AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader, DuplexStream, ReadHalf,
            WriteHalf,
        },
        sync::{Notify, oneshot},
    };
    use tokio_util::codec::{FramedRead, FramedWrite, LinesCodec};

    const SESSION: &str = "owned-session";
    const ONCE: &str = "fixture-once";
    const MAX_LINE: usize = 1024 * 1024;
    const MAX_TOTAL: usize = 32 * 1024 * 1024;
    const MAX_FRAMES: usize = 65_536;
    const MAX_ANSWER: usize = 4 * 1024 * 1024;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Scenario {
        Approve,
        Stop,
        PolicyChanged,
        PeerWithdrawal,
        PromptCompleted,
        PartialWrite,
        Eof,
        #[cfg(target_os = "linux")]
        Idle,
    }

    struct Pending {
        request: RequestPermissionRequest,
        responder: Responder<RequestPermissionResponse>,
        configuration: u64,
    }

    #[derive(Default)]
    struct Observed {
        session: Option<SessionId>,
        configuration: u64,
        text: String,
        pending: Option<oneshot::Sender<Pending>>,
    }

    fn bounded_lines(
        incoming: ReadHalf<DuplexStream>,
        outgoing: impl AsyncWrite + Unpin + Send + 'static,
        limit: usize,
    ) -> Lines<
        impl futures_util::Sink<String, Error = io::Error>,
        impl futures_util::Stream<Item = io::Result<String>>,
    > {
        let mut bytes = 0usize;
        let mut frames = 0usize;
        let input =
            FramedRead::new(incoming, LinesCodec::new_with_max_length(limit)).map(move |line| {
                let line = line.map_err(io::Error::other)?;
                bytes = bytes.saturating_add(line.len() + 1);
                frames += 1;
                if bytes > MAX_TOTAL || frames > MAX_FRAMES {
                    return Err(io::Error::other("ACP input budget exhausted"));
                }
                Ok(line)
            });
        let output = SinkExt::<String>::sink_map_err(
            FramedWrite::new(outgoing, LinesCodec::new()),
            io::Error::other,
        )
        .with(move |line: String| {
            ready(if line.len() < limit {
                Ok(line)
            } else {
                Err(io::Error::other("ACP output frame exceeds its budget"))
            })
        });
        Lines::new(output, input)
    }

    struct FixtureWriter {
        pipe: WriteHalf<DuplexStream>,
        fail_on_review: bool,
        wrote_prefix: bool,
    }

    impl AsyncWrite for FixtureWriter {
        fn poll_write(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            bytes: &[u8],
        ) -> Poll<io::Result<usize>> {
            if self.wrote_prefix {
                return Poll::Ready(Err(io::Error::from(io::ErrorKind::BrokenPipe)));
            }
            if self.fail_on_review
                && bytes
                    .windows(b"current-review".len())
                    .any(|part| part == b"current-review")
            {
                let progress =
                    std::task::ready!(Pin::new(&mut self.pipe).poll_write(cx, &bytes[..12]))?;
                self.wrote_prefix = progress != 0;
                return Poll::Ready(Ok(progress));
            }
            Pin::new(&mut self.pipe).poll_write(cx, bytes)
        }

        fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Pin::new(&mut self.pipe).poll_flush(cx)
        }

        fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Pin::new(&mut self.pipe).poll_shutdown(cx)
        }
    }

    fn withdrawn() -> RequestPermissionResponse {
        RequestPermissionResponse::new(RequestPermissionOutcome::Cancelled)
    }

    async fn candidate(
        stream: DuplexStream,
        scenario: Scenario,
        line_limit: usize,
    ) -> agent_client_protocol::Result<()> {
        let (incoming, outgoing) = tokio::io::split(stream);
        let outgoing = FixtureWriter {
            pipe: outgoing,
            fail_on_review: scenario == Scenario::PartialWrite,
            wrote_prefix: false,
        };
        let (review, approved_case) = oneshot::channel();
        let state = Arc::new(Mutex::new(Observed {
            pending: Some(review),
            ..Observed::default()
        }));
        let changed = Arc::new(Notify::new());
        let (updates, permissions, changed_by_wire) =
            (state.clone(), state.clone(), changed.clone());
        Client
            .v1()
            .on_receive_notification(
                async move |event: SessionNotification, _cx| {
                    let mut observed = updates.lock().unwrap();
                    if observed.session.as_ref() != Some(&event.session_id) {
                        return Ok(());
                    }
                    match event.update {
                        SessionUpdate::AgentMessageChunk(chunk) => {
                            if let ContentBlock::Text(text) = chunk.content {
                                if observed.text.len().saturating_add(text.text.len()) > MAX_ANSWER
                                {
                                    return Err(Error::internal_error());
                                }
                                observed.text.push_str(&text.text);
                            }
                        }
                        SessionUpdate::ConfigOptionUpdate(_) => {
                            observed.configuration += 1;
                            changed_by_wire.notify_one();
                        }
                        _ => {}
                    }
                    Ok(())
                },
                agent_client_protocol::on_receive_notification!(),
            )
            .on_receive_request(
                async move |request: RequestPermissionRequest, responder: Responder<_>, _cx| {
                    // Capture and return promptly. The SDK dispatcher must keep
                    // reading while the host considers the decision.
                    let mut state = permissions.lock().unwrap();
                    if state.session.as_ref() == Some(&request.session_id) {
                        if let Some(review) = state.pending.take() {
                            return match review.send(Pending {
                                request,
                                responder,
                                configuration: state.configuration,
                            }) {
                                Ok(()) => Ok(()),
                                Err(pending) => pending.responder.respond(withdrawn()),
                            };
                        }
                    }
                    responder.respond(withdrawn())
                },
                agent_client_protocol::on_receive_request!(),
            )
            .connect_with(
                bounded_lines(incoming, outgoing, line_limit),
                async move |cx| {
                    let init = cx
                        .send_request(InitializeRequest::new(ProtocolVersion::V1))
                        .block_task()
                        .await?;
                    assert_eq!(init.protocol_version, ProtocolVersion::V1);
                    let session = cx
                        .send_request(NewSessionRequest::new(PathBuf::from("/")))
                        .block_task()
                        .await?
                        .session_id;
                    state.lock().unwrap().session = Some(session.clone());
                    #[cfg(target_os = "linux")]
                    if scenario == Scenario::Idle {
                        let before = cpu_ticks();
                        let started = std::time::Instant::now();
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        println!(
                            "idleCpuTicks={} elapsedMs={}",
                            cpu_ticks() - before,
                            started.elapsed().as_millis()
                        );
                        return Ok(());
                    }
                    let prompt = cx.send_request(PromptRequest::new(
                        session.clone(),
                        vec![ContentBlock::Text(TextContent::new("Synthetic call"))],
                    ));
                    let final_reply = prompt.block_task();
                    tokio::pin!(final_reply);

                    let pending = if scenario == Scenario::Eof {
                        return Err(final_reply
                            .await
                            .expect_err("EOF has no terminal prompt response"));
                    } else {
                        approved_case.await.map_err(|_| Error::internal_error())?
                    };
                    if scenario == Scenario::PromptCompleted {
                        assert_eq!(final_reply.await?.stop_reason, StopReason::EndTurn);
                        state.lock().unwrap().session = None;
                        return pending.responder.respond(withdrawn());
                    }
                    if scenario == Scenario::PolicyChanged {
                        changed.notified().await;
                    }
                    let cancellation = pending.responder.cancellation();
                    if scenario == Scenario::PeerWithdrawal {
                        cancellation.cancelled().await;
                    }
                    let current = state.lock().unwrap().configuration == pending.configuration;
                    let approval = matches!(scenario, Scenario::Approve | Scenario::PartialWrite)
                        && current
                        && !cancellation.is_cancelled();
                    let decision = if approval {
                        // This is an explicit test decision for one known fixture
                        // option, never a policy for real requests.
                        let once = pending
                            .request
                            .options
                            .iter()
                            .find(|option| {
                                option.kind == PermissionOptionKind::AllowOnce
                                    && option.option_id.0.as_ref() == ONCE
                            })
                            .expect("fixture offered the reviewed option");
                        RequestPermissionResponse::new(RequestPermissionOutcome::Selected(
                            SelectedPermissionOutcome::new(once.option_id.clone()),
                        ))
                    } else {
                        withdrawn()
                    };
                    pending.responder.respond(decision)?;
                    if scenario == Scenario::Stop {
                        cx.send_notification(CancelNotification::new(session))?;
                    }
                    let outcome = final_reply.await?;
                    assert_eq!(
                        outcome.stop_reason,
                        if scenario == Scenario::Stop {
                            StopReason::Cancelled
                        } else {
                            StopReason::EndTurn
                        }
                    );
                    assert_eq!(
                        state.lock().unwrap().text,
                        if scenario == Scenario::Approve {
                            "fixture result"
                        } else {
                            ""
                        }
                    );
                    Ok(())
                },
            )
            .await
    }

    async fn write(out: &mut WriteHalf<DuplexStream>, message: Value) {
        let mut bytes = serde_json::to_vec(&message).unwrap();
        bytes.push(b'\n');
        out.write_all(&bytes).await.unwrap();
    }

    async fn next(input: &mut BufReader<ReadHalf<DuplexStream>>) -> Value {
        let mut line = String::new();
        assert_ne!(input.read_line(&mut line).await.unwrap(), 0);
        serde_json::from_str(&line).unwrap()
    }

    fn permission(session: &str, id: &str) -> Value {
        json!({
            "jsonrpc": "2.0", "id": id, "method": "session/request_permission",
            "params": {"sessionId": session, "toolCall": {"toolCallId": "fixture-tool"},
              "options": [
                {"optionId": "stored", "kind": "allow_always", "name": "Allow once"},
                {"optionId": ONCE, "kind": "allow_once", "name": "This fixture only"}
              ]}
        })
    }

    fn update(session: &str, body: Value) -> Value {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": body}})
    }

    async fn peer(stream: DuplexStream, scenario: Scenario) {
        let (incoming, mut out) = tokio::io::split(stream);
        let mut input = BufReader::new(incoming);
        let initialize = next(&mut input).await;
        assert_eq!(initialize["method"], "initialize");
        assert_eq!(initialize["params"]["protocolVersion"], 1);
        write(
            &mut out,
            json!({"jsonrpc": "2.0", "id": initialize["id"], "result": {"protocolVersion": 1}}),
        )
        .await;
        let session = next(&mut input).await;
        assert_eq!(session["method"], "session/new");
        write(
            &mut out,
            json!({"jsonrpc": "2.0", "id": session["id"], "result": {"sessionId": SESSION}}),
        )
        .await;
        #[cfg(target_os = "linux")]
        if scenario == Scenario::Idle {
            assert_eq!(input.read_line(&mut String::new()).await.unwrap(), 0);
            return;
        }
        let prompt = next(&mut input).await;
        assert_eq!(prompt["method"], "session/prompt");
        assert_eq!(prompt["params"]["sessionId"], SESSION);
        if scenario == Scenario::Eof {
            write(&mut out, permission(SESSION, "eof-review")).await;
            out.shutdown().await.unwrap();
            let mut trailing = String::new();
            if input.read_line(&mut trailing).await.unwrap() != 0 {
                let frame: Value = serde_json::from_str(&trailing).unwrap();
                assert_ne!(frame["result"]["outcome"]["outcome"], "selected");
            }
            return;
        }
        // Interleave a different session and unrelated response without
        // allowing either to become the active prompt's data or authority.
        write(&mut out, update("foreign", json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"foreign"}}))).await;
        write(&mut out, permission("foreign", "foreign-review")).await;
        let refused = next(&mut input).await;
        assert_eq!(refused["id"], "foreign-review");
        assert_eq!(refused["result"]["outcome"]["outcome"], "cancelled");
        write(&mut out, permission(SESSION, "current-review")).await;
        if scenario == Scenario::PromptCompleted {
            write(
                &mut out,
                json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}}),
            )
            .await;
            let response = next(&mut input).await;
            assert_eq!(response["id"], "current-review");
            assert_eq!(
                response["result"]["outcome"],
                json!({"outcome": "cancelled"})
            );
            return;
        }
        if scenario == Scenario::PartialWrite {
            let mut prefix = String::new();
            assert_eq!(input.read_line(&mut prefix).await.unwrap(), 12);
            assert!(!prefix.contains('\n'));
            assert_eq!(input.read_line(&mut String::new()).await.unwrap(), 0);
            return;
        }
        if scenario == Scenario::PolicyChanged {
            write(
                &mut out,
                update(
                    SESSION,
                    json!({"sessionUpdate": "config_option_update", "configOptions": []}),
                ),
            )
            .await;
        }
        if scenario == Scenario::PeerWithdrawal {
            write(&mut out, json!({"jsonrpc":"2.0","method":"$/cancel_request","params":{"requestId":"current-review"}})).await;
        }
        let permission = next(&mut input).await;
        assert_eq!(permission["id"], "current-review");
        if scenario == Scenario::Approve {
            assert_eq!(
                permission["result"]["outcome"],
                json!({"outcome": "selected", "optionId": ONCE})
            );
            write(&mut out, update(SESSION, json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"fixture result"}}))).await;
        } else {
            assert_eq!(
                permission["result"]["outcome"],
                json!({"outcome": "cancelled"})
            );
        }
        if scenario == Scenario::Stop {
            let cancel = next(&mut input).await;
            assert_eq!(cancel["method"], "session/cancel");
            assert_eq!(cancel["params"]["sessionId"], SESSION);
        }
        write(
            &mut out,
            json!({"jsonrpc": "2.0", "id": 9000, "result": {"stopReason": "end_turn"}}),
        )
        .await;
        let stop = if scenario == Scenario::Stop {
            "cancelled"
        } else {
            "end_turn"
        };
        write(
            &mut out,
            json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": stop}}),
        )
        .await;
        // Hold the transport until the client consumes the terminal response.
        let mut trailing = String::new();
        assert_eq!(input.read_line(&mut trailing).await.unwrap(), 0);
    }

    async fn exercise(scenario: Scenario) -> agent_client_protocol::Result<()> {
        let (client, remote) = tokio::io::duplex(16 * 1024);
        tokio::time::timeout(Duration::from_secs(5), async {
            let (result, ()) = tokio::join!(
                candidate(client, scenario, MAX_LINE),
                peer(remote, scenario)
            );
            result
        })
        .await
        .expect("ACP fixture stalled")
    }

    #[tokio::test]
    async fn session_updates_and_approval_stay_in_the_original_prompt() {
        exercise(Scenario::Approve).await.unwrap();
    }

    #[tokio::test]
    async fn pending_permission_is_withdrawn_before_owned_terminal_cancellation() {
        exercise(Scenario::Stop).await.unwrap();
    }

    #[tokio::test]
    async fn policy_update_and_peer_withdrawal_are_observed_during_review() {
        exercise(Scenario::PolicyChanged).await.unwrap();
        exercise(Scenario::PeerWithdrawal).await.unwrap();
    }

    #[tokio::test]
    async fn eof_never_becomes_a_terminal_stop_response() {
        exercise(Scenario::Eof).await.unwrap_err();
    }

    #[tokio::test]
    async fn terminal_prompt_withdraws_the_pending_fixture_decision() {
        exercise(Scenario::PromptCompleted).await.unwrap();
    }

    #[tokio::test]
    async fn partial_permission_delivery_ends_the_transport_without_a_retry() {
        exercise(Scenario::PartialWrite).await.unwrap_err();
    }

    #[tokio::test]
    async fn bounded_reader_refuses_a_response_above_its_configured_budget() {
        let (client, remote) = tokio::io::duplex(16 * 1024);
        let remote = async {
            let (incoming, mut out) = tokio::io::split(remote);
            let mut input = BufReader::new(incoming);
            let init = next(&mut input).await;
            assert_eq!(init["method"], "initialize");
            write(&mut out, json!({
                "jsonrpc": "2.0", "id": init["id"],
                "result": {"protocolVersion": 1, "agentInfo": {"name": "fixture", "version": "1", "title": "a".repeat(512)}}
            })).await;
            assert_eq!(input.read_line(&mut String::new()).await.unwrap(), 0);
        };
        let (result, ()) = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(candidate(client, Scenario::Approve, 512), remote)
        })
        .await
        .expect("bounded transport stalled");
        assert!(result.is_err());
    }

    #[cfg(target_os = "linux")]
    fn cpu_ticks() -> u64 {
        let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
        let process_fields = stat.rsplit_once(") ").unwrap().1;
        process_fields
            .split_whitespace()
            .skip(11)
            .take(2)
            .map(|value| value.parse::<u64>().unwrap())
            .sum()
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn idle_initialized_client_samples_cpu_and_emits_no_requests() {
        exercise(Scenario::Idle).await.unwrap();
    }
}

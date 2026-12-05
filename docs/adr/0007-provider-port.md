# ADR 0007 — Pull-based provider port, exact prepared HTTP transport

Status: accepted · Issues: #109, #20, #81

## Decision

`pets-core::provider` defines a provider and a pull-based stream, cancellation,
typed transport/protocol errors, token snapshots and transient wire evidence.
The host prepares a request for the captured endpoint/model/credential and
crosses its existing effect/admission fence before calling the port. The port
does not authorize requests or discover alternate accounts/models/endpoints.

`pets-adapters::openai` implements the first real transport: the existing
OpenAI-compatible text stream used by LM Studio and custom servers. It uses
the app's existing reqwest/serde_json/tokio dependencies, without Tauri, audio
or a service. A pull stream avoids callbacks requiring host/UI types or new
`Send` constraints on the existing callers. Dropping its future or stream
abandons the transport; the shared flag also interrupts a stalled request.

The host retains configuration, credential binding, the pre-send fence, chat
commit, presentation/throttling, the authoritative consumption ledger and
native Ollama context/readiness validation. Wire frames reach that ledger
before text validation errors. The portable token snapshot is additional
structured data, not a new ledger or an estimate from response text.

EOF is not `[DONE]`. A completion marker is transport evidence, never evidence
that a goal's criteria were met. Late text is refused. A complete line now has
the same 1 MiB ceiling as an unfinished line; previously only the unfinished
buffer was bounded. Text output remains capped at 4 MiB, errors at 64 KiB.

## Alternatives and limits

Moving `local_chat.rs` wholesale still pulls in host state. The portable crate
contains its transport, not the entire conversation adapter. Native Ollama,
calendar function calls and cloud `openai_compat.rs` retain their existing
paths; extracting those is separate work. There is no provider dependency
upgrade, permissive fallback, new scheduler or automatic grant migration.

Run `node windows/scripts/measure-provider-boundary.mjs` for direct `crate::`
references and line counts. This lexical report includes tests and is not a
transitive dependency or SCC claim. The host can keep the port while replacing
this transport; reverting the host call restores the previous transport.

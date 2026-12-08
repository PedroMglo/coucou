# ADR 0009 — Reuse ACP for supported agents; gate the transport replacement

Status: accepted direction; SDK adoption and product migration deferred · Issues: #76, #81, #19, #85

## Decision

Use ACP v1 as the shared protocol direction for Copilot CLI and Gravity/agy.
Copilot already implements ACP; do not build a second client from scratch.
Evaluate replacing Gravity's private stream-json transport behind the existing
host boundary before changing either agent's product path. Keep Codex's native
app-server and Ollama's native HTTP path; no mandatory ACP bridge, coordinator
or new resident service is introduced.

The official Rust SDK is the preferred dependency candidate, not an adopted
dependency. Compare its minimal v1 client with extracting the existing Copilot
client. Choose only after demonstrating less maintained protocol code with the
same host guarantees. This decision adds no crate, changes no lockfile and
does not authorize a Driver rewrite.

## Evidence and actual replacement boundary

The [native-provider receipt](../evidence/m4-ai-pets/receipt.json) records real
sessions, responses and terminal cancellation for Copilot and agy, with pending
permission requests withdrawn rather than approved. It does not demonstrate an
approved effect, Coucou adapter/UI parity or installed acceptance.

At source revision `744f2429f92926e14079582201be7beed806b0b3`, physical lines
including tests are:

| File under `windows/src-tauri/src/` | Lines | Responsibility |
|---|---:|---|
| `copilot_chat/rpc.rs` | 575 | ACP wire handling plus host fences, catalogs and native decisions |
| `copilot_chat/adapter.rs` | 51 | Native origin/presentation and Tauri decision glue |
| `gravity_chat/rpc.rs` | 421 | Private protocol plus session identity, process lifecycle and guarded writes |

Reproduce with `wc -l windows/src-tauri/src/{copilot_chat/rpc.rs,copilot_chat/adapter.rs,gravity_chat/rpc.rs}`.
These counts are not removable production lines. Only Gravity's obsolete wire
codec and protocol-specific dispatch are replacement candidates; retain or
relocate its identity/lifecycle checks and their tests. `gravity_managed/` owns
managed sessions and journal recovery, not an obsolete codec. No measured net
code removal is claimed until an implementation actually deletes the old path.

## Dependency comparison

The reviewed official SDK release is `agent-client-protocol` 5.6.1, pinned for
review to commit `4656755a625c6747ecde84b3358a0a9e8af9f9b0`.
Its repository license is Apache-2.0; edition 2024 requires Rust 1.88.0
(the fork's fast CI uses 1.94.0). These are paper compatibility checks, not a
resolved application dependency audit.

The core has no default features. Process and stdio helpers are opt-in; HTTP,
MCP, conductor and polyfill are separate crates and are not needed just to speak
ACP over stdio. Review the core's `unstable_proxy_chains` schema feature before
adoption. Use explicit stable v1 APIs, not preview v2.

| Alternative | Benefit | Cost or unresolved condition |
|---|---|---|
| Minimal official SDK v1 client | Reuses maintained schema, framing and protocol machinery | Resolve exact features/transitives; prove process cancellation, bounded I/O, offline operation and idle behavior |
| Extract existing Copilot client | Reuses working ACP and existing dependencies | Still owns generic protocol maintenance; host-coupled decisions must not leak into a supposedly portable client |
| Keep both transports indefinitely | No immediate migration risk | Duplicated private protocol work; retain only until replacement gates pass |

## Fedora protocol comparison

The standalone test under `windows/spikes/acp-sdk` uses the pinned official SDK
over a local byte stream, with bounded framing supplied by the spike. The
fixture exercises explicit one-time selection, foreign-session isolation,
withdrawal, terminal cancellation, EOF and loss during a partial write. A
short idle sample recorded zero process CPU ticks. The existing Copilot and
Gravity client tests passed against the same production sources. The
[comparison receipt](../evidence/m4-acp-sdk/receipt.json) records the exact
lockfile, target licenses and source ranges.

The SDK's permission responder queues the result. A production integration
must preserve the current gate at the physical write, including the native
ticket, captured host context and partial-write outcome. The bounded transport
and tests leave that integration for the next gate. The source audit measures
the existing wire ranges and records zero product lines removed so far.
The current production transports remain in use.

## Host guarantees are not protocol features

Preserve ADR-0007's host-prepared identity, account/model/endpoint binding and
pre-effect admission/reservation. Session and turn IDs, cwd, native origin,
decision tickets, expiry/revocation, partial-write uncertainty, output limits
and authoritative consumption remain host responsibilities. An SDK callback
must pass the same current fence immediately before any write/effect.

Map only advertised permission option IDs after an explicit user decision.
ACP `allow_always`/`reject_always` describe agent-managed persistence: the agent
defines scope and duration. They do **not** establish a session-scoped grant.
Do not label them "allow this session", automatically select a permissive mode
or silently change model/account when support is missing. A session option
requires explicit native semantics and expiry/revocation evidence (#19/#85).

Withdraw pending permission requests with outcome `cancelled` when cancelling
a turn, and await its terminal result. Sending cancel, EOF or killing the child
does not by itself prove cancellation. Client filesystem/terminal capabilities
set to false are not a sandbox against the agent's own tools or prior policies.

## Small implementation gate and rollback

The next implementation is a bounded comparison behind the Copilot ACP
boundary, not a switch of all providers:

1. Resolve the minimal SDK in an isolated project spike, preserving its exact
   lockfile. Audit transitive licenses/features, offline availability and runtime
   compatibility; do not promote it to the application merely because it builds.
2. Exercise interleaved frames, wrong/stale session and turn identity, pending
   permission cancellation, revoked decisions, partial writes, EOF, I/O limits
   and process cleanup against the real candidate. Compare with existing host
   tests, not only the Python native-provider probe.
3. Demonstrate a user-approved benign effect, streaming and cancellation through
   Coucou for Copilot and agy without changing the Driver. Measure sleeping-pet
   CPU and compare maintained code/dependencies. Request the owner's Tauri build
   at this point; native-provider evidence alone cannot satisfy this gate.
4. Only then select SDK or extraction, replace Gravity's private wire path,
   remove the obsolete code and report actual net change with retained tests.

Keep the current production transports until these gates pass. An isolated
spike can be discarded without data migration; a product change must retain
the current persisted session identities and journal compatibility. Never
silently fall back to another protocol after an uncertain effect.

## Sources

- [Official SDK release v5.6.1](https://github.com/agentclientprotocol/rust-sdk/releases/tag/v5.6.1)
- [Pinned SDK source, manifests and license](https://github.com/agentclientprotocol/rust-sdk/tree/4656755a625c6747ecde84b3358a0a9e8af9f9b0)
- [ACP v1 tool calls and permission outcomes](https://agentclientprotocol.com/protocol/v1/tool-calls)
- [ACP v1 session modes](https://agentclientprotocol.com/protocol/v1/session-modes)

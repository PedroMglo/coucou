# Spike S1 — ACP (Agent Client Protocol), issue #76

`probe.py` sends only `initialize` (ACP v1, NDJSON over stdio) to each local
agent and prints the advertised capabilities. It opens no session and sends no
prompt: no model quota is spent and no agent session state is written.

```
python3 windows/spikes/acp-probe/probe.py            # copilot and gravity
python3 windows/spikes/acp-probe/probe.py gravity
```

## Measured on Fedora (native host, 2026-12-06)

| Agent | Command | ACP | initialize | loadSession | session caps | Auth methods |
|---|---|---|---|---|---|---|
| Copilot CLI 1.0.121 | `copilot --acp --stdio` | v1 | 524 ms | yes | close, list | `copilot-login` |
| Antigravity `agy` 1.5.19 | `agy acp` | v1 | 135 ms | yes | resume, close, load, list, additionalDirectories | `oauth-personal`, `oauth-business`, `gemini-api-key`, `agent-platform` |
| Codex CLI 0.174.0 | — | no native ACP (`app-server` is its own JSON-RPC) | — | — | — | — |

`agy` also repeats snake_case aliases (`load_session`, `session_capabilities`)
and an `_meta.antigravity` block; a client must read the camelCase fields.

## What already exists in the product

- `copilot_chat/rpc.rs` **is already an
  ACP v1 client**: `initialize`, `session/new|load|prompt|set_config_option`,
  `session/request_permission` with advertised option IDs, `$/cancel_request`.
- `gravity_chat/rpc.rs` drives `agy` through a private
  `--input-format/--output-format stream-json` protocol. `agy` now speaks ACP,
  so this adapter is the first candidate to replace.
- `codex_chat/` uses Codex `app-server`; no native ACP, so it stays.
- `gravity_managed/` is the managed-session owner/journal layer,
  not a transport; it is out of scope for this spike.

## Reuse decision and replacement boundary

[ADR-0009](../../../docs/adr/0009-acp-reuse-boundary.md) selects ACP v1 as the
direction for Copilot/agy, with migration and SDK adoption gated. Compare the
official Rust SDK 5.6.1 (Apache-2.0, Rust >=1.88) with extracting the existing
Copilot client; neither alternative justifies a second client from scratch.
Codex app-server and Ollama HTTP remain native.

At source `744f2429`, `wc -l` reports 575 lines in `copilot_chat/rpc.rs`, 51 in
`copilot_chat/adapter.rs` and 421 in `gravity_chat/rpc.rs`, **including tests**.
These files also own host fences, session identity and process lifecycle.
Their full size is not a removal estimate: only the obsolete private wire path
is a replacement candidate. The ADR defines the dependency/offline/idle,
approval and product-parity gates before any code-removal claim.

## Native-provider validation (#81)

`live_probe.py` covers all four AI pets: Codex (`app-server`), agy and Copilot
(ACP), and Ollama (local HTTP). Without `--live`, it lists native catalogs;
ACP discovery also opens a session, but sends no model prompt. With `--live`,
owner authorisation is required because the probe spends real provider quota.
An explicit advertised model is required; `auto` and silent fallback are refused.

```sh
python3 windows/spikes/acp-probe/live_probe.py codex
python3 windows/spikes/acp-probe/live_probe.py agy
python3 windows/spikes/acp-probe/live_probe.py copilot
python3 windows/spikes/acp-probe/live_probe.py ollama
# An already-prepared isolated loopback endpoint can be selected explicitly:
python3 windows/spikes/acp-probe/live_probe.py ollama --ollama-port 11435
# Only after owner authorisation; use an ID from that provider's live catalog:
python3 windows/spikes/acp-probe/live_probe.py copilot --model MODEL_ID --live
PYTHONDONTWRITEBYTECODE=1 python3 windows/spikes/acp-probe/test_live_probe.py
```

The CLI probes use temporary working directories. They request no client
filesystem/terminal capabilities and grant no tools. The ACP permission test asks
for `pwd`, withdraws any permission request, and sends `session/cancel`. Native
agent policies remain in force; this is not a sandbox against the agent's own
pre-existing permissions. Completion and cancellation use separate ACP sessions
so a denied tool in the first turn cannot contaminate the second test.
Codex runs an ephemeral read-only thread and interrupts its exact native turn.
Only terminal `cancelled`/`interrupted` events confirm cancellation, not sending
the request or killing the process. Child process groups are reaped on exit.

Ollama never downloads a model. An empty server catalog is an explicit blocker
for that endpoint, not proof that no model files exist on disk.
Its live check covers completion only, not tools, approvals or cancellation.
Receipts omit session IDs, paths and response text, preserving only catalog IDs,
chunk counts, marker detection and terminal states. Neither a catalog response
nor a failed live check counts as parity. ACP `allow_always` is agent-managed
persistence, not proof of a grant limited to this session; the probe never
selects it.

The retained evidence in `docs/evidence/m4-ai-pets/` includes the empty global
Ollama catalog and a successful separate loopback test using an existing external
GGUF. The latter does not make that model available through the global service
or Coucou configuration.

These are **native-provider** checks, not calls through the Coucou adapter, UI,
Driver or installed RPM. Keep their evidence separate from the transport-fixture
matrix in `docs/status/adapters.json`. The ADR is a direction, not migration
acceptance: product evidence, dependency/offline/idle review and measured code
removal remain required.

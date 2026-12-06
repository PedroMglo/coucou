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

- `copilot_chat/rpc.rs` (642 production lines with `adapter.rs`) **is already an
  ACP v1 client**: `initialize`, `session/new|load|prompt|set_config_option`,
  `session/request_permission` with advertised option IDs, `$/cancel_request`.
- `gravity_chat/rpc.rs` (458 production lines) drives `agy` through a private
  `--input-format/--output-format stream-json` protocol. `agy` now speaks ACP,
  so this adapter is the first candidate to replace.
- `codex_chat/` (1 620 lines) uses Codex `app-server`; no native ACP, so it stays.
- `gravity_managed/` (6 520 lines) is the managed-session owner/journal layer,
  not a transport; it is out of scope for this spike.

## Provisional conclusion

Generalise the existing Copilot ACP transport into an agent-neutral ACP client
(behind the provider/agent ports from ADR-0007) and point Gravity at `agy acp`.
Expected removal: the Gravity stream-json transport (~460 lines) without new
dependencies (the transport is ~600 lines of our own code; the official
`agent-client-protocol` Rust crate is the alternative to evaluate in the ADR).

## Not done (needs owner authorisation)

Session + permission + cancellation across ACP need `session/prompt`, which
spends real model quota (Copilot premium requests or Google quota). The status
file keeps the rule "no unauthorised real Copilot quota". The next run needs an
explicit authorisation, preferably for `agy` with a trivial prompt that
triggers one permission request, followed by `session/cancel`.

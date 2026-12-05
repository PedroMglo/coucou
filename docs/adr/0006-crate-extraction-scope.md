# ADR 0006 — Crate extraction scope: voice now, adapters and guardian after ports

Status: accepted · Issues: #74, #75

## Context
#75 asked for three crates: `pets-adapters` (Codex, Gravity, Copilot, Ollama,
LM Studio, OpenAI-compat), `pets-guardian` (health, inventory) and
`coucou-voice` (speech/voice). Measured on `fork/main` (distinct `crate::`
host modules each file reaches):

| candidate | lines | host modules | Tauri |
|---|---|---|---|
| `local_chat.rs` (Ollama/LM Studio) | 1 176 | 16 (`chat`, `settings`, `pet_runtime`, `pet_memory`, ...) | yes |
| `openai_compat.rs` | 601 | 10 (`chat`, `pet_documents`, `pet_memory`, `secrets`, ...) | yes |
| `pet_system.rs` / `pet_system_access.rs` | 427 | 7 / 5 | commands |
| `voice/` | 4 677 | 30+ (`settings` 62, `pet_config` 57, `pet_calendar` 25, ...) | yes |
| `speech/` | 2 098 | 8, mostly in upstream files `mod.rs`/`audio.rs` | `mod.rs` only |

Adapters and guardian are the same situation as the kernel (ADR-0004): they
are glue between the chat/settings/pet state and the outside world, so a
crate move would drag the host with it. `speech/` is different: the fork-only
files `edge_tts.rs` and `audio_selection.rs` have no host dependency at all.

ADR-0003 also applies: `speech/mod.rs` and `speech/audio.rs` are upstream
files; they stay where they are.

## Decision
1. Create `windows/crates/coucou-voice` (no Tauri, no audio libraries, only
   `serde_json`) with the device-free pieces: `selection` (input-device
   selection policy) and `edge_tts` (helper protocol). The app keeps its paths
   via `pub use coucou_voice::edge_tts` and `use coucou_voice::selection`.
2. `whisper.rs`, `local_tts.rs` and `audio_worker.rs` follow once their host
   calls (`pet_process_group`, `pet_helper`, `pet_resources`, `log`) sit behind
   `pets-core` ports (`ProcessRunner` plus a resource-lease port).
3. `pets-adapters` and `pets-guardian` are **not** created as empty crates.
   They need a provider port (request → streamed reply, with cancellation and
   usage) and a guardian probe port first; that work belongs to M4/M5 where the
   reference path and the Guardian⇄sysworkspace contract define those ports.
4. Fork-only code inside upstream files is moved to fork-owned modules instead
   of splitting upstream files (#74: `chat.rs` 3 137 → 1 441, `lib.rs`
   1 751 → 1 656). `spotify.rs` is left alone: upstream has not changed it since
   the fork point and its 64 fork lines are interleaved with the private
   `linux` module.

## Consequences
- The new crate builds and tests without GTK/ALSA in under a second
  (`cargo test -p coucou-voice`).
- The app's `--lib` test count drops by exactly the 7 (+1 ignored) tests that
  moved with the code.
- No crate exists whose only purpose is to be filled later.

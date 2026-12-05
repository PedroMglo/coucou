# Coucou (fork PedroMglo) — agent workflow

This file is for AI coding agents. It extends `CLAUDE.md` (application
architecture and behaviour rules — read it first; its rules apply here too).
When this file and an older narrative doc disagree, **this file and the ADRs win**.

## What this repository is

The fork turns Coucou into an autonomous **pet system**: one persistent pet per
integration (Codex, Gravity/`agy`, Copilot CLI, Ollama, System Guardian, services),
a governed goal runtime, a pet factory and a mesh. Linux/Fedora (Hyprland, DMS) is
the primary target of the fork; upstream is `Louis-CFM/coucou` (remote `upstream`).

Orientation docs (read in this order):
1. `docs/PROJECT-AUDIT-2026-12-05.md` — measured state and known problems.
2. `docs/REFACTOR-PLAN.md` — what we are changing and in which order.
3. `docs/BUILD-VS-REUSE.md` — what must not be rebuilt from scratch.
4. `docs/adr/` — decisions. Add one for any non-trivial choice.
5. `docs/ARCHITECTURE.md` — current design (short); normative pet contracts are
   indexed in `docs/pets/README.md`; history is in `docs/archive/`.
6. Branch model: `fork/main` is the single base (ADR 0002); work in short branches
   and PR into it.

## Before you start

- `git status` and `git worktree list`. **Never touch another session's
  uncommitted changes.** `../coucou-codex` has pending work from other sessions.
- Work in a dedicated worktree/branch per task; one task, one small PR.
- Read `STORAGE.md` before creating SDKs, targets, worktrees or
  big outputs. `.build/` is not disposable; never delete by age; never set a global
  `CARGO_TARGET_DIR`; Rust builds go through the `storage-governance build-run`
  protocol described there.
- Search the repo and `docs/BUILD-VS-REUSE.md` before writing infrastructure:
  scheduling, queues, persistence, policy evaluation, tool protocols and provider
  clients already have a preferred open-source answer.

## Build and test (what is verified to work)

```
cd windows && npm install
npx tsc --noEmit                 # type check (clean on 2026-12-05)
npm test                         # 470 JS tests, ~0.5 s
```
Rust (verified 2026-12-05 on `fork/main`: `cargo test --lib -- --test-threads=1` →
4086 passed, 0 failed, 92 ignored, ~21 min serial; ~171 s parallel warm). Native host,
no container, no host `-devel` packages: the pinned project environment lives in
`~/Projects/coucou-codex/.build/pet-goal-execution-next-r1/release67-voice-stripe-20261121/ENVIRONMENT.json`
(`projectEnvironment`: `CARGO_HOME`, `CARGO_TARGET_DIR`, `PKG_CONFIG*` with the
project's own ALSA/PipeWire/WebKit roots, `RUSTFLAGS`, `LIBCLANG_PATH`,
`SHERPA_ONNX_LIB_DIR`, `CARGO_NET_OFFLINE=true`). Export those variables, plus
`PATH=~/.cargo/bin:$PATH` and `RUST_MIN_STACK=4194304` (as in `linux.yml`; without
it a deep test overflows the stack). In a fresh worktree the Tauri build script
also needs the `windows/target/release/coucou-hook` resource (gitignored): copy
the trusted binary from the main checkout or build `windows/hook` first.

```
storage-governance build-run --project <worktree>/windows \
  --sdk-id e4a6195572a0a833c484ead53265c4cf50d56711530dcd25d91262a3fb7f62a6 \
  --existing-target "$CARGO_TARGET_DIR" \
  --compatibility-lock ~/Projects/coucou-codex/.build/podman-shared-mount.lock \
  -- ~/.cargo/bin/cargo test --offline --locked --lib
```
Missing `alsa`/`libpipewire-0.3` from pkg-config means the environment was not
loaded; do not install host packages for it.
Pure crates (`crates/pets-core`, `crates/coucou-voice`; no Tauri/audio, see
ADR-0004/0006) test in about a second: `... -- ~/.cargo/bin/cargo test --offline
--locked -p coucou-voice`. Adding a workspace crate: update `Cargo.lock` with
`cargo metadata --offline --format-version 1` (the governed run requires `--locked`).
New dependencies after a merge: `cargo fetch --locked` once, with the project
`CARGO_HOME` and network enabled. The checkout is sparse; `git sparse-checkout add
extensions` is needed for the Tauri resources. Narrow with a test-name filter when
iterating. Do not claim Rust tests passed if you did not run them.
macOS: `cd NotchBuddy && xcodegen && xcodebuild -scheme NotchBuddy -configuration Debug build`.

## CI policy (temporary)

Heavy GitHub Actions are **disabled on the fork** (Build ~27 min, Linux ~35-40 min,
Release build check, Windows, Android release). Do not re-enable or wait for them;
validate locally (`npx tsc --noEmit && npm test`, narrow `cargo test`). Light
workflows (Windows CI, Phone link, android) stay on. Re-enable one with
`gh workflow enable <id>` only for a release candidate, or when a fast fork CI
(see `docs/REFACTOR-PLAN.md`, Phase 6) replaces it.

## Invariants (never relax)

1. Autonomy is not self-authorisation. Each pet has its own identity, context and
   grants; delegation never transfers privileges.
2. Tool, page, calendar, note and memory content is untrusted **data**, never policy.
3. Admission/reservation is persisted **before** effects; an uncertain effect is
   reconciled, never silently repeated.
4. Destructive/external actions and agent permissions need an explicit user click.
5. System Guardian is deterministic (no model of its own); it observes, detects and
   proposes. **sysworkspace is the only executor** of persistent host changes and
   must work without Coucou. Guardian never edits manifests or commits.
6. Unknown support ≠ supported. No silent switching of account, provider or model.
7. Ollama is an optional coordinator, never a mandatory intermediary.
8. Coucou is in development: it never takes priority over native desktop behaviour
   (e.g. SUPER+A belongs to DMS), and uses 0 % CPU when all pets sleep.
9. Pet IDs are stable contract values: never rename; new identities declare
   `introducedIn`.
10. Secrets only in the Keychain/secret store; no telemetry; PIF is the extraction/
    ingestion framework (open an issue in `PedroMglo/PIF` instead of writing
    parallel extractors).

## Where things go

- Fork-specific pet logic: new modules/crates (`pets-*`), thin hooks into upstream
  files. Avoid edits in upstream-owned files unless unavoidable (merge cost).
- Pet factory: `windows/src-tauri/pets.factory.json` is the source;
  `pets.default.json` is **generated** — never hand-edit it.
- Requirement/pet status: only in the machine-readable status files (Phase 2).
  **Do not append narrative "status" entries to docs.**
- Evidence of a delivery: one receipt per version in `docs/evidence/`.
- Host changes (packages, services, configs): in `~/sysworkspace`, with a signed
  commit there — not here.

## Definition of done

- A test that fails without your change (JS or Rust) and passes with it.
- Contract doc updated **in place** (no new dated section); ADR if a decision was made.
- Status data updated; related issue referenced.
- Honest scope statement in the PR: what ran, on which platform, what is untested.
- No secrets, no unrelated reformatting, existing views unchanged.
- Release work still follows `CLAUDE.md` (CHANGELOG section, README row, Info.plist).

## Collaboration

- Commits: focused, signed (hooks and YubiKey signing stay on). Include the
  `Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>` trailer
  when Copilot wrote the change.
- Push/PR only within the authorised scope; merging needs the owner's request.
- Respond to the owner in Portuguese (pt-PT); code, commits and this file in English.

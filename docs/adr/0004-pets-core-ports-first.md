# ADR 0004 — pets-core: ports first, extraction bottom-up

Status: accepted · Issues: #72, #73

## Context
#72 proposed moving `pet_runtime` into its own crate changing only `use` paths.
Measured on `fork/main`: `pet_runtime` is 27.9k lines in 314 submodules; its
transitive in-crate closure is ~132k of ~146k lines and is cyclic (`pet_data`,
`pet_audio`, `pet_operations` depend back on it). 211 submodules use host modules
(hubs: `assistant_memory` 144, `pet_config` 90, `settings` 69, `chat` 41) and 36
use Tauri/`AppHandle`. Only 17 submodules (~587 lines) are fully pure.
A mechanical move is therefore not feasible.

## Decision
1. Create `windows/crates/pets-core` (no Tauri/GUI/audio dependencies; builds and
   tests in under a second).
2. Introduce ports first (#73): `Clock`, `ProcessRunner`, `Store`, each with a
   real and a test implementation (`ManualClock`, `FakeProcessRunner`,
   `MemStore` with fault injection).
3. Pilot: `assistant_memory::now()` delegates to `pets_core::clock::now_ms()`,
   which covers the ~1231 existing call sites with no behaviour change.
4. Then extract bottom-up, re-exporting with `pub use` to keep paths stable:
   data types of `pet_config`/`assistant_memory`/`settings` → modules free of
   `AppHandle` → cut Tauri use at the edges.
   **Correction (attempted move):** the "17 pure submodules" were pure only with
   respect to *host* modules. They all reach sibling `pet_runtime` modules
   (`use super::*`, `model`, `messages`, `leases`, inherent `impl` blocks on
   runtime types with `pub(in crate::pet_runtime)`). Of 314 files, only
   `disclosure_consent.rs` (4 lines) has no `super::`/`crate::` reference, and
   even `model.rs` points to `pet_memory`, `pet_calendar`, `local_tasks` and
   ten sibling modules. Nothing can be moved in isolation; moving the 17 would
   drag the cycle with it. The next step is a module-level SCC condensation to
   pick the smallest cut (likely `model` + `plans` + `leases` value types with
   their `pet_memory`/`pet_calendar` context types), tracked in #72.
5. Each step keeps the root crate at 4083 passing tests.

## Consequences
- #72 closes once the crate exists, the pure submodules moved and the rule is
  enforced; further extraction is tracked as follow-ups.
- `ProcessRunner` covers run-to-completion commands only. Long-lived streaming
  children keep their own handles.
- `with_clock` is thread-local: tests that cross threads must install the clock
  on each thread.

## Addendum — SCC measurement (supersedes the "smallest cut" idea)
Sub-module graph of `pet_runtime` (`super::`/`crate::pet_runtime::` references,
script kept out of tree): the closure from `model`, `plans`, `leases`,
`messages`, `store`, `runtime_owner` or `recovery` is **identical**: 86
sub-modules, ~10.5k lines, reaching 29 host modules (`assistant_memory`, `chat`,
`pet_config`, `pet_memory`, `pet_calendar`, `settings`, `spotify`, ...). The
kernel is one strongly connected component; there is no small cut to extract.

Decision: stop treating a crate move as the goal. Instead
1. keep `pets-core` as the home of ports and genuinely new, dependency-free code;
2. new kernel code must depend on ports, not on host modules (reviewed via
   AGENTS.md rule);
3. break the cycle incrementally by replacing host calls inside the SCC with
   ports (`Clock` done; `Store`/`ProcessRunner` call sites next), re-measuring the
   closure after each step; extraction is reconsidered once it drops sharply.

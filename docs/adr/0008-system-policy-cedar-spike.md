# ADR 0008 — Shared System policy data; defer production Cedar adoption

Status: accepted (keep native authorization) · Issues: #77, #28

## Decision

Keep the current native authorization. Evaluate Cedar 4.14.0 in a separate,
non-published workspace at `windows/spikes/cedar-policy`. It is not a dependency
of the application or its authorization path. No second grant store is added.

Move only the existing System policy value types and deterministic matcher from
`pet_system_access` into `pets-core::system_access`, re-exporting the original
host paths. Field order, serde names, schema 1, revision syntax, limits and
matching rules are preserved. Serde is already used by the application; the
portable crate still has no Tauri, audio, account or service dependency.
Native origins, profile selection/mutation, sticky revocation, captures and
effect fences remain in the host.

## Experiment

Compare the actual shared matcher with Cedar for five existing System grant
shapes: sound observation, volume, mute, health observation and named-package
inventory. Identities/resources in the fixtures are synthetic. Cross operations,
subplugins, resources and current/revoked/revised/disabled/foreign/retired scopes.
The result and source fingerprints are in
[`../evidence/m4-cedar/receipt.json`](../evidence/m4-cedar/receipt.json).

The prototype translates structurally valid native policies into exact-principal
permits. Structural policy validation and native capture facts remain native;
this is not an independent replacement of the whole authorization system.
Delegation does not lend a sender's policy to its recipient. Restoring policy
bytes does not make an already retired scope current again.

Cedar's documented evaluation skips an individual erroneous policy. A different
permit can still yield Allow. Therefore the spike rejects **any** evaluation
diagnostic error, even when Cedar's decision is Allow. This case is exercised
against the real SDK, not a mock. Default extensions are disabled.

## Why adoption remains deferred

The differential checks match the selected System grant shapes. They do not
establish parity for complete goal admission: provenance/signatures, native
consent, budgets/reservations, leases, freshness, recovery and installed behavior
are still outside this experiment. Existing native host tests are retained.

Cedar adds a translator and an evaluator while the existing structural matcher
is still necessary; no authorization module can yet be deleted. Development-build
measurements show evaluator overhead and no demonstrated product benefit. They
are not optimized production benchmarks. The standalone workspace's resolved
package count and binary size are recorded separately from production costs.

No daemon is introduced. An idle probe after one authorization retains the policy
and samples process CPU ticks; it does not certify the full application's idle
CPU behavior. Fedora/native goal-admission parity remains necessary before a
future adoption decision. #77 stays open for this remaining scope and review.

## Sources

- [Cedar 4.14.0 Rust SDK: license, API and features](https://docs.rs/cedar-policy/4.14.0/cedar_policy/)
- [Cedar authorization algorithm and error semantics](https://docs.cedarpolicy.com/auth/authorization.html)

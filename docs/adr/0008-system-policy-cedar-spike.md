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

On Fedora the same standalone workspace also compares the finite response lane
with fixtures exported by native tests. Five actual consent records are issued
and queued independently for Codex, Copilot, Antigravity, Ollama and Notion. The
native oracle calls `Review::prepare`, `Review::approve`, `Evidence::for_claim`
and `Authority::verify_queued`. The inputs include a signed grant's phase and
operation and typed facts about its scope, evidence, budget and time. The
decision stays outside the Cedar request. Each native revocation is checked
against all five records. Seven further fixtures read the native inbox after
funded delivery and compare the recipient's ability to invoke the sender's
grant. See [the Fedora receipt](../evidence/m4-cedar-admission/receipt.json).

The planning comparison uses Spotify transport, peer correspondence, peer
delegation and iterative peer delegation without selected data. The cases go
through native preparation, confirmation, certification and queue verification.
They cover catalog permissions and bounds, stale evidence, signed revocation
and the requirement for consent in the planning domain.

The rule occurrence comparison uses the signed, no-data daily rule with the
skip policy. It tests original reservation and child admission, repeated
admission, claim, parent revocation and carry-over to a signed successor. The
checks include the exact bound budget and occurrence reference of the child.

Cedar's documented evaluation skips an individual erroneous policy. A different
permit can still yield Allow. Therefore the spike rejects **any** evaluation
diagnostic error, even when Cedar's decision is Allow. This case is exercised
against the real SDK, not a mock. Default extensions are disabled.

## Why adoption remains deferred

The comparisons cover System grants, finite response, planning without
selected data and a no-data rule occurrence. The native boundary supplies
verified provenance, native consent, validated records, evidence revisions and
durable grant transitions. Selected-data occurrences, alternatives to the skip
policy, continuation, recovery, leases, effect reservations, memory and
disclosure admissions and installed behavior require separate evidence.

Cedar adds a translator and an evaluator while the existing structural matcher
is still necessary; no authorization module can yet be deleted. Development-build
measurements show evaluator overhead and no demonstrated product benefit. They
are not optimized production benchmarks. The standalone workspace's resolved
package count and binary size are recorded separately from production costs.

No daemon is introduced. An idle probe after one authorization retains the policy
and samples process CPU ticks; it does not certify the full application's idle
CPU behavior. Complete native goal-admission parity remains necessary before
a future adoption decision. #77 stays open for the remaining branches and
review.

## Sources

- [Cedar 4.14.0 Rust SDK: license, API and features](https://docs.rs/cedar-policy/4.14.0/cedar_policy/)
- [Cedar authorization algorithm and error semantics](https://docs.cedarpolicy.com/auth/authorization.html)

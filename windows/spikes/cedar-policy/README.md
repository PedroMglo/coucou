# Cedar System-grant differential spike

This separate workspace depends on Cedar 4.14.0 (Apache-2.0), with optional
extensions disabled. The application does not depend on it. It compares five
existing System permission shapes against the exact matcher re-exported by the
host, using synthetic pet IDs, outputs and package names.

The native schema and structural validation remain authoritative. There is no
policy-file loading, grant mutation, model call, account access or service IO.
The comparison covers 1,890 operation/resource/scope combinations, malformed
policies, delegated sender isolation and Cedar evaluation-error handling. It
does not cover complete goal admission or installed native authority.

Follow the project's build lease protocol and pinned toolchain. With this
directory as `--project`, run Cargo with `--offline --locked` after fetching the
pinned lockfile once. The relevant operations are `cargo test`, `cargo build`
and `cargo clippy --all-targets -- -D warnings`. The built
`coucou-cedar-spike` executable prints the differential result and bounded
development-build timing samples; `--idle-probe` authorizes once and retains a
policy for two seconds without polling. A process CPU-tick sample is not desktop
acceptance. Do not copy the target to another SDK/profile or auto-delete it.

Decision, limits and sources: [ADR-0008](../../../docs/adr/0008-system-policy-cedar-spike.md).

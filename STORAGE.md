# Local build storage lifecycle

The internal BTRFS holds source, Git, Rust/Cargo, Node dependencies, native SDKs,
active build targets and agent runtimes. They must work without the external SSD.
The workstation policy is `~/sysworkspace/domains/storage/GOVERNANCE.md`.

Before a task, inspect the installed release recipe and its source/environment
manifests in `~/sysworkspace/domains/desktop/recipes/coucou-fork.json`. Record
owner, source revision plus dirty changes, SDK/toolchain identity, target/profile,
retention and rollback. `.build` includes unpublished source and native libraries;
its name never establishes that its contents are disposable.

Reuse the trusted native SDK and Cargo registry in place. Isolate source or test
profiles when necessary; do not clone complete SDKs and targets for every agent.
A BTRFS reflink still accumulates unique modified extents over time. Do not copy
the entire build tree to EXT4 to resolve space warnings.

For the reviewed Rust workspace, use the workstation `storage-governance build-run`
with `--project` pointing at the directory containing Cargo.lock, `--sdk-id`
identifying the reviewed native environment, `--existing-target` pointing at the
trusted target, and `--compatibility-lock` pointing at the existing project
`.build/podman-shared-mount.lock`. Pass `-- cargo build --offline --locked --lib`
(or the reviewed Cargo operation). Load only the pinned project environment.
The wrapper records actual compiler/config/flags identity, takes the existing
lock and a lease, then writes a completion receipt even for a failed build.
Never run another writer to the same target outside the lock protocol.

Different SDKs, targets, profiles or flags need separate identity buckets. Preserve
necessary isolation. Tauri packaging expects particular target paths: review its
configuration before redirecting targets; do not set a global CARGO_TARGET_DIR.
The wrapper never adopts an existing target for deletion.

At completion, record artifact hashes, references from installed releases, QA
profile ownership and rollback requirements. Review managed receipts with
`storage-governance build-plan --project WORKSPACE`. The 14-day interval requests
review; it does not authorize removal. Keep unpublished work and release inputs.
QA generated Mesa shaders can be reviewed separately from authenticated profiles.
Do not use global cargo clean or delete targets/profiles based only on age.
All removal requires an exact reviewed list and the owner's authorization.

Native evidence on 2026-12-01: two full offline library builds completed in about
303 and 299 seconds; subsequent stable warm reuse through the wrapper completed
in 0.36 seconds. Initial invalidation was not causally resolved, so no universal
cache speedup is claimed. No sccache was installed: first use native Cargo reuse
and measure whether an additional cache justifies its storage and complexity.

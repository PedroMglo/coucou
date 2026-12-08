# ADR 0010 — Keep fd-relative goal publication while evaluating SQLite WAL

Proposed for review · Issue #78

## Context

The native goal Store publishes private envelopes relative to a retained
directory descriptor. It checks the current directory identity, opens files
with `O_NOFOLLOW`, compares the observed revision under the catalog lock, and
distinguishes publication from confirmed durability. Signed grants and effect
attempts are separate records. Their authority and recovery rules apply
regardless of the goal record format.

## Decision

Keep the native JSON Store in production. Evaluate WAL beneath the existing
goal Store, while retaining the signed Authority and native dispatcher in the
experiment. The prototype stores the original validated envelope as a BLOB
with a row generation and tests the commit under the existing catalog lock.

The default SQLite Unix VFS does not supply the Store's fd-relative publication
boundary. Fedora SQLite 3.51.2 opens a normal path with
`SQLITE_OPEN_NOFOLLOW`, rejects `/proc/self/fd/<dirfd>/data.db` with that flag,
and resolves the proc path to an ordinary pathname when that flag is removed.
Checks around a pathname-based call can detect a changed directory. The
connection still resolves the database and sidecars by pathname.

## Crash evidence

The WAL prototype passed real SIGKILL before the storage commit and after
the commit but before the Store returned. On reopening, the first case exposed
no goal and the second exposed one draft with its original revision.

The original signed native worker ran against JSON and against the WAL
prototype. Both retained one unknown attempt and the original budget after
SIGKILL at the three effect boundaries. The private virtual output remained
at 100% before dispatch and reached 35% after the commit write and after
dispatch. A fresh reader observed the recorded state and refused a new claim
or effect replay. These cases distinguish a committed store record from a
known outcome of an external effect.

The test module has 322 lines including the C binding and crash fixtures.
The [receipt](../evidence/m4-wal-spike/receipt.json) binds the cases to the
compiled source and records what each backend stored.

## Complexity comparison

- The file path has a synced temporary file, an exact source stamp, a rename
  and directory sync. Its catalog and signed authority already govern all
  callers.
- The prototype replaces row publication with a SQLite transaction. It retains
  the catalog lock, caller fence, source generation check and directory sync.
  It adds connection policy, WAL and shared-memory files, checkpoint handling
  and a distinct row inventory. The signed authority and effect receipts
  continue to need their existing filesystem protocols.
- A production candidate would need to prove a descriptor-anchored VFS for the
  database and sidecars, loss-of-acknowledgement handling across the Store and
  signed Authority, and compatible backup and restore. It must preserve passive
  observations and the meaningful distinctions in the existing receipts.

The experiment is reversible by removing the test-only backend. It introduces
no production format, dependency, migration or daemon.

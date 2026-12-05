//! Private, inactive preview: cumulative usage for explicitly registered requests.
//! No transport, UI, model, credential, migration or automatic filesystem access.
//! Counters are provider reports, not tokenizer estimates, quotas or chat length.
//! Every public/persisted timestamp is Unix SECONDS, never legacy chat millis.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

pub const MAX_ATTEMPTS: usize = 4096;
pub const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_TIME: u64 = 9_007_199_254_740_991;
const DISK_VERSION: u32 = 1;

/// This preview owns its clock contract; assistant_memory::now() is milliseconds.
pub fn now_seconds() -> Result<u64, LedgerError> {
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| LedgerError::InvalidInput)?.as_secs();
    if valid_time(seconds) { Ok(seconds) } else { Err(LedgerError::InvalidInput) }
}
pub fn seconds_from_millis(millis: u64) -> Result<u64, LedgerError> {
    let seconds = millis / 1000;
    if valid_time(seconds) { Ok(seconds) } else { Err(LedgerError::InvalidInput) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LedgerError {
    InvalidInput, InvalidData, Limit, Conflict, Busy, NotFound, Io,
    UnsupportedPlatform, DurabilityUnknown, LockCleanup,
}
impl fmt::Display for LedgerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidInput => "Invalid usage ledger input.",
            Self::InvalidData => "Invalid usage ledger data.",
            Self::Limit => "Usage ledger limit reached.",
            Self::Conflict => "Usage ledger compare-and-swap conflict.",
            Self::Busy => "Usage ledger writer is busy.",
            Self::NotFound => "Usage ledger is unavailable.",
            Self::Io => "Usage ledger IO failed.",
            Self::UnsupportedPlatform => "Private usage persistence is unsupported here.",
            Self::DurabilityUnknown => "Usage ledger durability is unknown.",
            Self::LockCleanup => "Usage ledger writer lock needs review.",
        })
    }
}
impl std::error::Error for LedgerError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change { Applied, Unchanged, Stale }

/// Caller generates an opaque, stable ID per actual HTTP attempt. Epoch alone
/// is insufficient: it restarts, and one public turn can make multiple requests.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttemptKey {
    pub provider: String,
    pub owner: String,
    pub conversation: String,
    pub attempt: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttemptStart {
    pub key: AttemptKey,
    pub started_at: u64,
    /// Sanitized opaque backend identity; never a URL containing credentials.
    pub server_id: Option<String>,
    pub requested_model: Option<String>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ServerCounters {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Completeness { Partial, Final }
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ServerSnapshot {
    /// Positive, monotonically increasing observation ordinal for this attempt.
    /// Same ordinal + same content is idempotent; same ordinal + different
    /// content conflicts. These are snapshots, never additive stream deltas.
    pub sequence: u64,
    pub observed_at: u64,
    pub completeness: Completeness,
    pub counters: ServerCounters,
    pub reported_model: Option<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AttemptOutcome { Pending, Completed, Failed, Cancelled, Interrupted }
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AttemptRecord {
    start: AttemptStart,
    outcome: AttemptOutcome,
    ended_at: Option<u64>,
    snapshot: Option<ServerSnapshot>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Disk {
    version: u32,
    ledger_id: String,
    revision: u64,
    since: u64,
    committed_at: u64,
    attempts: Vec<AttemptRecord>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SummaryStatus { Unavailable, NoObservations, Observed }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CoverageStatus { Unavailable, Partial, CompleteWithinTrackedAttempts }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NotCovered { NotCovered }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PersistenceState { Unavailable, MemoryOnly, Dirty, Durable, Error, Unknown }
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DimensionSummary {
    /// Exact decimal; null means no counter observed, not a measured zero.
    pub known_tokens: Option<String>,
    pub known_attempts: u32,
    pub partial_attempts: u32,
    pub missing_attempts: u32,
    pub unknown_attempts: u32,
    /// Subset of known/partial attempts; nonzero only for derived totals.
    pub derived_attempts: u32,
    pub coverage: CoverageStatus,
}
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttemptCounts {
    pub tracked: u32, pub pending: u32, pub completed: u32,
    pub failed: u32, pub cancelled: u32, pub interrupted: u32,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Coverage {
    pub status: CoverageStatus,
    pub historical_before_since: NotCovered,
    pub outside_mochi: NotCovered,
    pub untracked_mochi: NotCovered,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Persistence {
    pub state: PersistenceState,
    /// Last confirmed disk revision, never a request ordinal/UI generation.
    pub revision: Option<String>,
    pub last_committed_at: Option<u64>,
    pub issue: Option<LedgerError>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    pub status: SummaryStatus,
    pub scope: &'static str,
    pub provider: Option<String>,
    pub owner: Option<String>,
    pub since: Option<u64>,
    pub last_observation: Option<u64>,
    /// Timestamp presence only; never a TTL/global-provider freshness claim.
    pub freshness: SummaryStatus,
    pub input: DimensionSummary,
    pub output: DimensionSummary,
    pub total: DimensionSummary,
    pub attempts: AttemptCounts,
    pub coverage: Coverage,
    pub persistence: Persistence,
}

#[derive(Default)]
struct Dimension {
    sum: u128, seen: bool, known: u32, partial: u32,
    missing: u32, unknown: u32, derived: u32,
}
impl Dimension {
    fn observe(&mut self, snapshot: Option<&ServerSnapshot>, value: Option<u128>, derived: bool) {
        match (snapshot, value) {
            (None, _) => self.unknown += 1,
            (Some(_), None) => self.missing += 1,
            (Some(s), Some(value)) => {
                // MAX_ATTEMPTS * (2 * u64::MAX) < 2^77, safely below u128::MAX.
                self.sum += value; self.seen = true;
                if s.completeness == Completeness::Final { self.known += 1; }
                else { self.partial += 1; }
                if derived { self.derived += 1; }
            }
        }
    }
    fn finish(self, tracked: u32) -> DimensionSummary {
        let coverage = if tracked == 0 { CoverageStatus::Unavailable }
            else if self.unknown == 0 && self.missing == 0 && self.partial == 0 {
                CoverageStatus::CompleteWithinTrackedAttempts
            } else { CoverageStatus::Partial };
        DimensionSummary {
            known_tokens: self.seen.then(|| self.sum.to_string()),
            known_attempts: self.known, partial_attempts: self.partial,
            missing_attempts: self.missing, unknown_attempts: self.unknown,
            derived_attempts: self.derived, coverage,
        }
    }
}
fn uncovered(status: CoverageStatus) -> Coverage {
    Coverage { status, historical_before_since: NotCovered::NotCovered,
        outside_mochi: NotCovered::NotCovered, untracked_mochi: NotCovered::NotCovered }
}
/// Safe bridge response before an explicitly authorized ledger/transport rollout.
pub fn unavailable() -> UsageSummary {
    UsageSummary {
        status: SummaryStatus::Unavailable, scope: "mochi-observed-attempts",
        provider: None, owner: None, since: None, last_observation: None,
        freshness: SummaryStatus::Unavailable,
        input: Dimension::default().finish(0), output: Dimension::default().finish(0),
        total: Dimension::default().finish(0), attempts: AttemptCounts::default(),
        coverage: uncovered(CoverageStatus::Unavailable),
        persistence: Persistence { state: PersistenceState::Unavailable,
            revision: None, last_committed_at: None, issue: None },
    }
}

/// Inert until a caller explicitly creates/opens it. No default path or singleton.
/// All mutating operations require &mut self; writers serialize externally or
/// behind their own Mutex. Persistence CAS coordinates cooperating processes.
pub struct Ledger {
    ledger_id: String,
    since: u64,
    attempts: BTreeMap<AttemptKey, AttemptRecord>,
    reserved_bytes: usize,
    base_disk: Option<Disk>,
    bound_path: Option<PathBuf>,
    dirty: bool,
    confirmed_revision: Option<u64>,
    confirmed_at: Option<u64>,
    state: PersistenceState,
    issue: Option<LedgerError>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitReceipt { pub revision: String, pub changed: bool }

impl Ledger {
    /// `since` is the caller's explicit observation-period start, not history.
    pub fn new(ledger_id: &str, since: u64) -> Result<Self, LedgerError> {
        if !valid_id(ledger_id) || !valid_time(since) { return Err(LedgerError::InvalidInput); }
        Ok(Self { ledger_id: ledger_id.into(), since, attempts: BTreeMap::new(),
            reserved_bytes: reserved_disk_bytes(ledger_id, since, &BTreeMap::new())?,
            base_disk: None, bound_path: None, dirty: true, confirmed_revision: None,
            confirmed_at: None, state: PersistenceState::MemoryOnly, issue: None })
    }
    pub fn store_revision(&self) -> u64 { self.base_disk.as_ref().map_or(0, |d| d.revision) }
    pub fn is_dirty(&self) -> bool { self.dirty }
    pub(crate) fn attempt_count(&self) -> usize { self.attempts.len() }
    pub(crate) fn all_terminal(&self) -> bool {
        self.attempts.values().all(|record| record.outcome != AttemptOutcome::Pending)
    }
    pub(crate) fn ledger_id(&self) -> &str { &self.ledger_id }
    pub(crate) fn mark_archived_durable(&mut self) {
        if let Some(base) = &self.base_disk {
            self.confirmed_revision = Some(base.revision);
            self.confirmed_at = Some(base.committed_at);
            self.state = PersistenceState::Durable;
            self.issue = None;
        }
    }
    pub fn begin(&mut self, start: AttemptStart) -> Result<Change, LedgerError> {
        validate_start(&start).map_err(|_| LedgerError::InvalidInput)?;
        if let Some(old) = self.attempts.get(&start.key) {
            return if old.start == start { Ok(Change::Unchanged) } else { Err(LedgerError::Conflict) };
        }
        if self.attempts.len() >= MAX_ATTEMPTS { return Err(LedgerError::Limit); }
        let record = AttemptRecord { start: start.clone(), outcome: AttemptOutcome::Pending,
            ended_at: None, snapshot: None };
        let record_bytes = reserved_record_bytes(&record)?;
        let additional = record_bytes.checked_add(usize::from(!self.attempts.is_empty()))
            .ok_or(LedgerError::Limit)?;
        let reserved = self.reserved_bytes.checked_add(additional).ok_or(LedgerError::Limit)?;
        if reserved > MAX_BYTES { return Err(LedgerError::Limit); }
        let key = start.key.clone();
        self.attempts.insert(key, record);
        self.reserved_bytes = reserved;
        self.changed(); Ok(Change::Applied)
    }
    pub fn observe(&mut self, key: &AttemptKey, snapshot: ServerSnapshot) -> Result<Change, LedgerError> {
        validate_snapshot(&snapshot).map_err(|_| LedgerError::InvalidInput)?;
        let old = self.attempts.get_mut(key).ok_or(LedgerError::NotFound)?;
        if let Some(previous) = &old.snapshot {
            if snapshot.sequence < previous.sequence { return Ok(Change::Stale); }
            if snapshot.sequence == previous.sequence {
                return if snapshot == *previous { Ok(Change::Unchanged) } else { Err(LedgerError::Conflict) };
            }
            if previous.completeness == Completeness::Final && snapshot.completeness != Completeness::Final {
                return Err(LedgerError::InvalidInput);
            }
        }
        // A late final counter can still arrive after Stop/failed UI validation.
        old.snapshot = Some(snapshot); self.changed(); Ok(Change::Applied)
    }
    pub fn finish(&mut self, key: &AttemptKey, outcome: AttemptOutcome, ended_at: u64) -> Result<Change, LedgerError> {
        if outcome == AttemptOutcome::Pending || !valid_time(ended_at) { return Err(LedgerError::InvalidInput); }
        let old = self.attempts.get_mut(key).ok_or(LedgerError::NotFound)?;
        if old.outcome != AttemptOutcome::Pending {
            return if old.outcome == outcome && old.ended_at == Some(ended_at) {
                Ok(Change::Unchanged)
            } else { Err(LedgerError::Conflict) };
        }
        old.outcome = outcome; old.ended_at = Some(ended_at);
        self.changed(); Ok(Change::Applied)
    }
    /// Explicit recovery decision; reading an existing ledger never mutates it.
    /// Pending attempts retain all measurements and become Interrupted, not zero.
    pub fn interrupt_open(&mut self, at: u64) -> Result<usize, LedgerError> {
        if !valid_time(at) { return Err(LedgerError::InvalidInput); }
        let mut changed = 0;
        for record in self.attempts.values_mut() {
            if record.outcome == AttemptOutcome::Pending {
                record.outcome = AttemptOutcome::Interrupted; record.ended_at = Some(at); changed += 1;
            }
        }
        if changed != 0 { self.changed(); }
        Ok(changed)
    }
    fn changed(&mut self) {
        self.dirty = true;
        self.state = if self.base_disk.is_some() { PersistenceState::Dirty } else { PersistenceState::MemoryOnly };
        self.issue = None;
    }
    pub fn summarize(&self, provider: &str, owner: Option<&str>) -> UsageSummary {
        if !valid_id(provider) || owner.is_some_and(|v| !valid_id(v)) { return unavailable(); }
        let mut counts = AttemptCounts::default();
        let (mut input, mut output, mut total) = (Dimension::default(), Dimension::default(), Dimension::default());
        let mut last = None;
        for r in self.attempts.values().filter(|r| r.start.key.provider == provider &&
            owner.is_none_or(|o| r.start.key.owner == o)) {
            counts.tracked += 1;
            match r.outcome {
                AttemptOutcome::Pending => counts.pending += 1,
                AttemptOutcome::Completed => counts.completed += 1,
                AttemptOutcome::Failed => counts.failed += 1,
                AttemptOutcome::Cancelled => counts.cancelled += 1,
                AttemptOutcome::Interrupted => counts.interrupted += 1,
            }
            let s = r.snapshot.as_ref();
            if let Some(s) = s { last = Some(last.map_or(s.observed_at, |v: u64| v.max(s.observed_at))); }
            let i = s.and_then(|s| s.counters.input_tokens).map(u128::from);
            let o = s.and_then(|s| s.counters.output_tokens).map(u128::from);
            let supplied = s.and_then(|s| s.counters.total_tokens).map(u128::from);
            let derived = supplied.is_none() && i.is_some() && o.is_some();
            let t = supplied.or_else(|| i.zip(o).map(|(i, o)| i + o));
            input.observe(s, i, false); output.observe(s, o, false); total.observe(s, t, derived);
        }
        let input = input.finish(counts.tracked);
        let output = output.finish(counts.tracked);
        let total = total.finish(counts.tracked);
        let coverage = if counts.tracked == 0 { CoverageStatus::Unavailable }
            else if counts.pending == 0 && [input.coverage, output.coverage, total.coverage].iter()
                .all(|c| *c == CoverageStatus::CompleteWithinTrackedAttempts) {
                CoverageStatus::CompleteWithinTrackedAttempts
            } else { CoverageStatus::Partial };
        let status = if last.is_some() { SummaryStatus::Observed } else { SummaryStatus::NoObservations };
        UsageSummary {
            status, scope: "mochi-observed-attempts", provider: Some(provider.into()), owner: owner.map(str::to_owned),
            since: Some(self.since), last_observation: last, freshness: status, input, output, total, attempts: counts,
            coverage: uncovered(coverage), persistence: Persistence { state: self.state,
                revision: self.confirmed_revision.map(|v| v.to_string()), last_committed_at: self.confirmed_at, issue: self.issue },
        }
    }
    /// Explicit, read-only load. No profiles/history/config discovery or fallback.
    pub fn open(path: &Path) -> Result<Self, LedgerError> {
        #[cfg(target_os = "linux")]
        {
            let _dir = io::private_parent(path)?;
            let disk = io::read_disk(path)?.ok_or(LedgerError::NotFound)?;
            let attempts = validate_disk(&disk)?;
            let reserved_bytes = reserved_disk_bytes(&disk.ledger_id, disk.since, &attempts)?;
            Ok(Self { ledger_id: disk.ledger_id.clone(), since: disk.since, attempts, reserved_bytes,
                // Visibility of a valid file does not confirm a preceding
                // rename's directory fsync. Loading remains strictly read-only.
                // A no-change commit can confirm this CAS base without adding
                // tokens, advancing its revision or repeating inference.
                bound_path: Some(path.into()), dirty: false, confirmed_revision: None,
                confirmed_at: None, state: PersistenceState::Unknown,
                issue: Some(LedgerError::DurabilityUnknown), base_disk: Some(disk) })
        }
        #[cfg(not(target_os = "linux"))]
        { let _ = path; Err(LedgerError::UnsupportedPlatform) }
    }
    /// Atomic private replacement, under an exclusive cooperative writer lock.
    /// `expected_revision` comes from store_revision(), not request/UI ordinals.
    /// Content and exact previous Disk snapshot are compared inside the lock.
    pub fn commit(&mut self, path: &Path, expected_revision: u64, at: u64) -> Result<CommitReceipt, LedgerError> {
        #[cfg(target_os = "linux")]
        let result = self.commit_linux(path, expected_revision, at);
        #[cfg(not(target_os = "linux"))]
        let result = { let _ = (path, expected_revision, at); Err(LedgerError::UnsupportedPlatform) };
        if let Err(error) = &result {
            if self.state != PersistenceState::Unknown { self.state = PersistenceState::Error; }
            self.issue = Some(*error);
        }
        result
    }
    #[cfg(target_os = "linux")]
    fn commit_linux(&mut self, path: &Path, expected: u64, at: u64) -> Result<CommitReceipt, LedgerError> {
        if !valid_time(at) || self.bound_path.as_ref().is_some_and(|p| p.as_path() != path) {
            return Err(LedgerError::InvalidInput);
        }
        if expected != self.store_revision() { return Err(LedgerError::Conflict); }
        let dir = io::private_parent(path)?;
        let lock = io::OwnedFile::lock(path)?;
        let actual = io::read_disk(path)?;
        if actual.as_ref() != self.base_disk.as_ref() { return Err(LedgerError::Conflict); }
        if !self.dirty {
            let base = self.base_disk.as_ref().ok_or(LedgerError::InvalidData)?;
            if self.confirmed_revision != Some(base.revision) {
                // Retry only this filesystem confirmation after rename uncertainty;
                // never repeat an LLM request or add its counter again.
                io::sync_existing(path).map_err(|_| LedgerError::DurabilityUnknown)?;
                dir.sync_all().map_err(|_| LedgerError::DurabilityUnknown)?;
            }
            self.confirmed_revision = Some(base.revision); self.confirmed_at = Some(base.committed_at);
            self.state = PersistenceState::Durable; self.issue = None;
            let receipt = CommitReceipt { revision: base.revision.to_string(), changed: false };
            lock.remove().map_err(|_| LedgerError::LockCleanup)?;
            dir.sync_all().map_err(|_| LedgerError::LockCleanup)?;
            return Ok(receipt);
        }
        let revision = expected.checked_add(1).ok_or(LedgerError::Limit)?;
        let disk = Disk { version: DISK_VERSION, ledger_id: self.ledger_id.clone(), revision,
            since: self.since, committed_at: at, attempts: self.attempts.values().cloned().collect() };
        validate_disk(&disk)?;
        let encoded = io::encode(&disk)?;
        let mut temp = io::OwnedFile::temporary(path)?;
        io::write_sync(&mut temp, &encoded)?;
        std::fs::rename(&temp.path, path).map_err(|_| LedgerError::Io)?;
        temp.remove_on_drop = false;
        // Rename is already observable: CAS base advances even if dir sync fails.
        // The public confirmed revision/time stay unchanged until durable proof.
        self.base_disk = Some(disk); self.bound_path = Some(path.into()); self.dirty = false;
        self.state = PersistenceState::Unknown;
        dir.sync_all().map_err(|_| LedgerError::DurabilityUnknown)?;
        self.confirmed_revision = Some(revision); self.confirmed_at = Some(at);
        self.state = PersistenceState::Durable; self.issue = None;
        lock.remove().map_err(|_| LedgerError::LockCleanup)?;
        dir.sync_all().map_err(|_| LedgerError::LockCleanup)?;
        Ok(CommitReceipt { revision: revision.to_string(), changed: true })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ArchiveIndex {
    version: u32,
    ledger_id: String,
    archive_count: u64,
    active_initialized: bool,
}

/// One bounded active ledger plus immutable, retained completed segments.
pub(crate) struct ArchiveLedger {
    path: PathBuf,
    index_path: PathBuf,
    index: ArchiveIndex,
    active: Ledger,
    archived_provider: Option<UsageSummary>,
    archived_owner: Option<UsageSummary>,
    issue: Option<LedgerError>,
}

impl ArchiveLedger {
    #[cfg(not(target_os = "linux"))]
    pub(crate) fn open(_: &Path, _: &str, _: u64) -> Result<Self, LedgerError> {
        Err(LedgerError::UnsupportedPlatform)
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn open(path: &Path, ledger_id: &str, now: u64) -> Result<Self, LedgerError> {
        if !valid_id(ledger_id) || !valid_time(now) { return Err(LedgerError::InvalidInput); }
        let index_path = index_path(path)?;
        let bytes = io::read_private(&index_path, 4096)?;
        let mut index = match bytes {
            Some(bytes) => {
                let index: ArchiveIndex = serde_json::from_slice(&bytes).map_err(|_| LedgerError::InvalidData)?;
                if index.version != 1 || index.ledger_id != ledger_id { return Err(LedgerError::Conflict); }
                index
            }
            None => {
                let (found, _) = archive_inventory(path, 0)?;
                if found != 0 { return Err(LedgerError::InvalidData); }
                let index = ArchiveIndex { version: 1, ledger_id: ledger_id.into(),
                    archive_count: 0, active_initialized: false };
                write_index(&index_path, &index)?;
                index
            }
        };

        let orphan = archive_inventory(path, index.archive_count)?.1;
        if orphan && io::path_exists(path)? { return Err(LedgerError::Conflict); }
        let mut archived_provider = None;
        let mut archived_owner = None;
        for sequence in 1..=index.archive_count {
            let mut segment = open_archive(path, sequence, ledger_id)?;
            segment.mark_archived_durable();
            accumulate_archive(&mut archived_provider, &mut archived_owner, &segment);
        }
        if orphan {
            let sequence = index.archive_count.checked_add(1).ok_or(LedgerError::Limit)?;
            let mut segment = open_archive(path, sequence, ledger_id)?;
            if segment.commit(&archive_path(path, sequence)?, segment.store_revision(), now).is_err() {
                return Err(LedgerError::DurabilityUnknown);
            }
            segment.mark_archived_durable();
            accumulate_archive(&mut archived_provider, &mut archived_owner, &segment);
            index.archive_count = sequence;
            index.active_initialized = false;
            write_index(&index_path, &index)?;
        }

        let active_exists = io::path_exists(path)?;
        if !active_exists && index.active_initialized { return Err(LedgerError::NotFound); }
        let mut active = if active_exists {
            Ledger::open(path)?
        } else {
            Ledger::new(ledger_id, now)?
        };
        if active.ledger_id() != ledger_id { return Err(LedgerError::Conflict); }
        active.commit(path, active.store_revision(), now)?;
        if !index.active_initialized {
            index.active_initialized = true;
            write_index(&index_path, &index)?;
        }
        Ok(Self { path: path.into(), index_path, index, active,
            archived_provider, archived_owner, issue: None })
    }

    pub(crate) fn begin(
        &mut self,
        start: AttemptStart,
        allow_rotation: bool,
        now: u64,
    ) -> Result<Change, LedgerError> {
        if let Some(issue) = self.issue { return Err(issue); }
        match self.active.begin(start.clone()) {
            Ok(change) => Ok(change),
            Err(LedgerError::Limit) if allow_rotation && self.active.attempt_count() > 0
                && self.active.all_terminal() =>
            {
                let mut empty = Ledger::new(&self.index.ledger_id, now)?;
                if empty.begin(start.clone()).is_err() { return Err(LedgerError::Limit); }
                self.rotate(now)?;
                self.active.begin(start)
            }
            Err(error) => Err(error),
        }
    }

    pub(crate) fn observe(&mut self, key: &AttemptKey, snapshot: ServerSnapshot) -> Result<Change, LedgerError> {
        if let Some(issue) = self.issue { return Err(issue); }
        self.active.observe(key, snapshot)
    }

    pub(crate) fn finish(&mut self, key: &AttemptKey, outcome: AttemptOutcome, at: u64) -> Result<Change, LedgerError> {
        if let Some(issue) = self.issue { return Err(issue); }
        self.active.finish(key, outcome, at)
    }

    pub(crate) fn interrupt_open(&mut self, at: u64) -> Result<usize, LedgerError> {
        if let Some(issue) = self.issue { return Err(issue); }
        self.active.interrupt_open(at)
    }

    pub(crate) fn commit(&mut self, at: u64) -> Result<CommitReceipt, LedgerError> {
        if let Some(issue) = self.issue { return Err(issue); }
        self.active.commit(&self.path, self.active.store_revision(), at)
    }

    pub(crate) fn is_dirty(&self) -> bool { self.active.is_dirty() }

    pub(crate) fn summarize(&self, provider: &str, owner: Option<&str>) -> UsageSummary {
        let active = self.active.summarize(provider, owner);
        let archived = if provider == "ollama" {
            match owner {
                None => self.archived_provider.as_ref(),
                Some("ollama") => self.archived_owner.as_ref(),
                Some(_) => None,
            }
        } else { None };
        let mut summary = archived.map_or(active.clone(), |old| merge_summaries(old, &active));
        if let Some(issue) = self.issue {
            summary.persistence.state = PersistenceState::Unknown;
            summary.persistence.issue = Some(issue);
            summary.coverage.status = CoverageStatus::Partial;
        }
        summary
    }

    #[cfg(not(target_os = "linux"))]
    fn rotate(&mut self, _: u64) -> Result<(), LedgerError> {
        Err(LedgerError::UnsupportedPlatform)
    }

    #[cfg(target_os = "linux")]
    fn rotate(&mut self, now: u64) -> Result<(), LedgerError> {
        let result = self.rotate_linux(now);
        if let Err(error) = result {
            self.issue = Some(error);
            return Err(error);
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn rotate_linux(&mut self, now: u64) -> Result<(), LedgerError> {
        if self.active.attempt_count() == 0 || !self.active.all_terminal() {
            return Err(LedgerError::Busy);
        }
        let next = self.index.archive_count.checked_add(1).ok_or(LedgerError::Limit)?;
        self.active.commit(&self.path, self.active.store_revision(), now)?;
        let destination = archive_path(&self.path, next)?;
        io::rename_archive(&self.path, &destination)?;

        let mut next_index = self.index.clone();
        next_index.archive_count = next;
        next_index.active_initialized = false;
        write_index(&self.index_path, &next_index)?;
        accumulate_archive(&mut self.archived_provider, &mut self.archived_owner, &self.active);

        let mut active = Ledger::new(&next_index.ledger_id, now)?;
        active.commit(&self.path, 0, now)?;
        next_index.active_initialized = true;
        write_index(&self.index_path, &next_index)?;
        self.index = next_index;
        self.active = active;
        Ok(())
    }
}

#[cfg(target_os = "linux")]
fn index_path(path: &Path) -> Result<PathBuf, LedgerError> {
    let name = path.file_name().ok_or(LedgerError::InvalidInput)?.to_str().ok_or(LedgerError::InvalidInput)?;
    Ok(path.with_file_name(format!("{name}.index.json")))
}

#[cfg(target_os = "linux")]
fn archive_path(path: &Path, sequence: u64) -> Result<PathBuf, LedgerError> {
    let name = path.file_name().ok_or(LedgerError::InvalidInput)?.to_str().ok_or(LedgerError::InvalidInput)?;
    Ok(path.with_file_name(format!("{name}.archive-{sequence:020}.json")))
}

#[cfg(target_os = "linux")]
fn write_index(path: &Path, index: &ArchiveIndex) -> Result<(), LedgerError> {
    let bytes = serde_json::to_vec(index).map_err(|_| LedgerError::InvalidData)?;
    io::atomic_replace(path, &bytes)
}

#[cfg(target_os = "linux")]
fn archive_inventory(path: &Path, committed: u64) -> Result<(u64, bool), LedgerError> {
    use std::{fs, os::unix::ffi::OsStrExt};
    let directory = io::private_parent(path)?;
    drop(directory);
    let name = path.file_name().ok_or(LedgerError::InvalidInput)?.as_bytes();
    let mut prefix = name.to_vec();
    prefix.extend_from_slice(b".archive-");
    let mut count = 0u64;
    let mut sum = 0u128;
    for entry in fs::read_dir(path.parent().ok_or(LedgerError::InvalidInput)?).map_err(|_| LedgerError::Io)? {
        let entry = entry.map_err(|_| LedgerError::Io)?;
        let bytes = entry.file_name();
        let bytes = bytes.as_bytes();
        let Some(rest) = bytes.strip_prefix(prefix.as_slice()) else { continue };
        let Some(digits) = rest.strip_suffix(b".json") else { return Err(LedgerError::InvalidData) };
        if digits.len() != 20 || !digits.iter().all(u8::is_ascii_digit) { return Err(LedgerError::InvalidData); }
        let sequence = std::str::from_utf8(digits).map_err(|_| LedgerError::InvalidData)?
            .parse::<u64>().map_err(|_| LedgerError::InvalidData)?;
        if sequence == 0 || sequence > committed.checked_add(1).ok_or(LedgerError::Limit)? {
            return Err(LedgerError::InvalidData);
        }
        count = count.checked_add(1).ok_or(LedgerError::Limit)?;
        sum = sum.checked_add(u128::from(sequence)).ok_or(LedgerError::Limit)?;
    }
    let expected_sum = u128::from(committed) * (u128::from(committed) + 1) / 2;
    if count == committed && sum == expected_sum { return Ok((count, false)); }
    let next = committed.checked_add(1).ok_or(LedgerError::Limit)?;
    if count == next && sum == expected_sum + u128::from(next) { return Ok((count, true)); }
    Err(LedgerError::InvalidData)
}

#[cfg(target_os = "linux")]
fn open_archive(path: &Path, sequence: u64, ledger_id: &str) -> Result<Ledger, LedgerError> {
    let archive = archive_path(path, sequence)?;
    let ledger = Ledger::open(&archive)?;
    if ledger.ledger_id() != ledger_id || !ledger.all_terminal() ||
        ledger.attempts.values().any(|record| record.start.key.provider != "ollama" ||
            record.start.key.owner != "ollama") {
        return Err(LedgerError::InvalidData);
    }
    Ok(ledger)
}

fn accumulate_archive(
    provider: &mut Option<UsageSummary>,
    owner: &mut Option<UsageSummary>,
    ledger: &Ledger,
) {
    let provider_summary = ledger.summarize("ollama", None);
    *provider = Some(provider.as_ref().map_or(provider_summary.clone(),
        |old| merge_summaries(old, &provider_summary)));
    let owner_summary = ledger.summarize("ollama", Some("ollama"));
    *owner = Some(owner.as_ref().map_or(owner_summary.clone(),
        |old| merge_summaries(old, &owner_summary)));
}

fn merge_summaries(left: &UsageSummary, right: &UsageSummary) -> UsageSummary {
    let (input, input_overflow) = merge_dimension(&left.input, &right.input);
    let (output, output_overflow) = merge_dimension(&left.output, &right.output);
    let (total, total_overflow) = merge_dimension(&left.total, &right.total);
    let (attempts, attempts_overflow) = merge_attempts(&left.attempts, &right.attempts);
    let overflow = input_overflow || output_overflow || total_overflow || attempts_overflow;
    let status = merge_status(left.status, right.status);
    let mut persistence = right.persistence.clone();
    persistence.last_committed_at = match (left.persistence.last_committed_at, right.persistence.last_committed_at) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    UsageSummary {
        status,
        scope: right.scope,
        provider: right.provider.clone(),
        owner: right.owner.clone(),
        since: match (left.since, right.since) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        },
        last_observation: match (left.last_observation, right.last_observation) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        },
        freshness: merge_status(left.freshness, right.freshness),
        input, output, total, attempts,
        coverage: Coverage {
            status: if overflow { CoverageStatus::Partial }
                else { merge_coverage(left.coverage.status, right.coverage.status) },
            historical_before_since: NotCovered::NotCovered,
            outside_mochi: NotCovered::NotCovered,
            untracked_mochi: NotCovered::NotCovered,
        },
        persistence,
    }
}

fn merge_status(left: SummaryStatus, right: SummaryStatus) -> SummaryStatus {
    match (left, right) {
        (SummaryStatus::Observed, _) | (_, SummaryStatus::Observed) => SummaryStatus::Observed,
        (SummaryStatus::NoObservations, _) | (_, SummaryStatus::NoObservations) => SummaryStatus::NoObservations,
        _ => SummaryStatus::Unavailable,
    }
}

fn merge_coverage(left: CoverageStatus, right: CoverageStatus) -> CoverageStatus {
    match (left, right) {
        (CoverageStatus::Partial, _) | (_, CoverageStatus::Partial) => CoverageStatus::Partial,
        (CoverageStatus::CompleteWithinTrackedAttempts, _) | (_, CoverageStatus::CompleteWithinTrackedAttempts) =>
            CoverageStatus::CompleteWithinTrackedAttempts,
        _ => CoverageStatus::Unavailable,
    }
}

fn merge_dimension(left: &DimensionSummary, right: &DimensionSummary) -> (DimensionSummary, bool) {
    let known_tokens = match (&left.known_tokens, &right.known_tokens) {
        (Some(a), Some(b)) => add_decimal(a, b),
        (Some(value), None) | (None, Some(value)) => Some(value.clone()),
        (None, None) => None,
    };
    let mut overflow = left.known_tokens.is_some() && right.known_tokens.is_some() && known_tokens.is_none();
    let (known_attempts, a) = add_count(left.known_attempts, right.known_attempts);
    let (partial_attempts, b) = add_count(left.partial_attempts, right.partial_attempts);
    let (missing_attempts, c) = add_count(left.missing_attempts, right.missing_attempts);
    let (unknown_attempts, d) = add_count(left.unknown_attempts, right.unknown_attempts);
    let (derived_attempts, e) = add_count(left.derived_attempts, right.derived_attempts);
    overflow |= a || b || c || d || e;
    (DimensionSummary {
        known_tokens, known_attempts, partial_attempts, missing_attempts,
        unknown_attempts, derived_attempts,
        coverage: if overflow { CoverageStatus::Partial } else {
            merge_coverage(left.coverage, right.coverage)
        },
    }, overflow)
}

fn merge_attempts(left: &AttemptCounts, right: &AttemptCounts) -> (AttemptCounts, bool) {
    let (tracked, a) = add_count(left.tracked, right.tracked);
    let (pending, b) = add_count(left.pending, right.pending);
    let (completed, c) = add_count(left.completed, right.completed);
    let (failed, d) = add_count(left.failed, right.failed);
    let (cancelled, e) = add_count(left.cancelled, right.cancelled);
    let (interrupted, f) = add_count(left.interrupted, right.interrupted);
    (AttemptCounts { tracked, pending, completed, failed, cancelled, interrupted }, a || b || c || d || e || f)
}

fn add_count(left: u32, right: u32) -> (u32, bool) {
    match left.checked_add(right) {
        Some(value) => (value, false),
        None => (u32::MAX, true),
    }
}

fn add_decimal(left: &str, right: &str) -> Option<String> {
    if !left.bytes().all(|byte| byte.is_ascii_digit()) || !right.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let mut result = Vec::with_capacity(left.len().max(right.len()).saturating_add(1));
    let mut a = left.bytes().rev();
    let mut b = right.bytes().rev();
    let mut carry = 0u8;
    loop {
        let next_a = a.next();
        let next_b = b.next();
        if next_a.is_none() && next_b.is_none() && carry == 0 { break; }
        let sum = next_a.map_or(0, |digit| digit - b'0')
            + next_b.map_or(0, |digit| digit - b'0') + carry;
        result.push(b'0' + sum % 10);
        carry = sum / 10;
    }
    result.reverse();
    String::from_utf8(result).ok()
}

fn reserved_record_bytes(record: &AttemptRecord) -> Result<usize, LedgerError> {
    let mut maximum = record.clone();
    maximum.outcome = AttemptOutcome::Interrupted;
    maximum.ended_at = Some(MAX_TIME);
    maximum.snapshot = Some(ServerSnapshot {
        sequence: u64::MAX,
        observed_at: MAX_TIME,
        completeness: Completeness::Partial,
        counters: ServerCounters {
            input_tokens: Some(u64::MAX),
            output_tokens: Some(u64::MAX),
            total_tokens: Some(u64::MAX),
        },
        reported_model: Some("\"".repeat(512)),
    });
    serde_json::to_vec(&maximum).map(|bytes| bytes.len()).map_err(|_| LedgerError::InvalidData)
}

fn reserved_disk_bytes(
    ledger_id: &str,
    since: u64,
    attempts: &BTreeMap<AttemptKey, AttemptRecord>,
) -> Result<usize, LedgerError> {
    let empty = Disk {
        version: DISK_VERSION,
        ledger_id: ledger_id.into(),
        revision: u64::MAX,
        since,
        committed_at: MAX_TIME,
        attempts: Vec::new(),
    };
    let mut bytes = serde_json::to_vec(&empty).map_err(|_| LedgerError::InvalidData)?
        .len().checked_sub(2).ok_or(LedgerError::InvalidData)?;
    for (index, record) in attempts.values().enumerate() {
        if index != 0 { bytes = bytes.checked_add(1).ok_or(LedgerError::Limit)?; }
        bytes = bytes.checked_add(reserved_record_bytes(record)?).ok_or(LedgerError::Limit)?;
    }
    bytes.checked_add(2).ok_or(LedgerError::Limit)
}

fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}
fn valid_time(t: u64) -> bool { t <= MAX_TIME }
fn valid_model(s: &Option<String>) -> bool {
    s.as_ref().is_none_or(|s| !s.is_empty() && s.len() <= 512 && !s.chars().any(char::is_control))
}
fn validate_start(start: &AttemptStart) -> Result<(), LedgerError> {
    if [&start.key.provider, &start.key.owner, &start.key.conversation, &start.key.attempt]
        .iter().any(|s| !valid_id(s)) || !valid_time(start.started_at) ||
        start.server_id.as_ref().is_some_and(|s| !valid_id(s)) || !valid_model(&start.requested_model) {
        return Err(LedgerError::InvalidData);
    }
    Ok(())
}
fn validate_snapshot(s: &ServerSnapshot) -> Result<(), LedgerError> {
    if s.sequence == 0 || !valid_time(s.observed_at) || !valid_model(&s.reported_model) { return Err(LedgerError::InvalidData); }
    Ok(())
}
fn validate_disk(disk: &Disk) -> Result<BTreeMap<AttemptKey, AttemptRecord>, LedgerError> {
    if disk.version != DISK_VERSION || !valid_id(&disk.ledger_id) || disk.revision == 0 ||
        !valid_time(disk.since) || !valid_time(disk.committed_at) || disk.attempts.len() > MAX_ATTEMPTS {
        return Err(LedgerError::InvalidData);
    }
    let mut seen = BTreeSet::new(); let mut records = BTreeMap::new();
    for r in &disk.attempts {
        validate_start(&r.start)?;
        if !seen.insert(r.start.key.clone()) || r.ended_at.is_some_and(|v| !valid_time(v)) ||
            (r.outcome == AttemptOutcome::Pending) != r.ended_at.is_none() { return Err(LedgerError::InvalidData); }
        if let Some(snapshot) = &r.snapshot { validate_snapshot(snapshot)?; }
        records.insert(r.start.key.clone(), r.clone());
    }
    Ok(records)
}

/// Linux-only persistence for the station's explicit project-private data path.
/// No libc/dependency import: only std's Linux OpenOptionsExt constants below.
/// This is not a sandbox against hostile same-UID replacement of ancestors.
#[cfg(target_os = "linux")]
mod io {
    use super::*;
    use std::fs::{self, File, OpenOptions};
    use std::io::{Read, Write};
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
    use std::sync::atomic::{AtomicU64, Ordering};
    unsafe extern "C" { fn geteuid() -> u32; }
    const NOFOLLOW: i32 = 0o400000;
    const NONBLOCK: i32 = 0o4000;
    const DIRECTORY: i32 = 0o200000;
    static NEXT: AtomicU64 = AtomicU64::new(0);

    pub(super) fn private_parent(path: &Path) -> Result<File, LedgerError> {
        use std::path::Component;
        let name = path.file_name().and_then(|s| s.to_str()).ok_or(LedgerError::InvalidInput)?;
        if !path.is_absolute() || name.is_empty() || name.len() > 128 { return Err(LedgerError::InvalidInput); }
        let mut walked = PathBuf::new();
        for component in path.parent().ok_or(LedgerError::InvalidInput)?.components() {
            if !matches!(component, Component::RootDir | Component::Normal(_)) { return Err(LedgerError::InvalidInput); }
            walked.push(component.as_os_str());
            let metadata = fs::symlink_metadata(&walked).map_err(|_| LedgerError::Io)?;
            if !metadata.is_dir() || metadata.file_type().is_symlink() { return Err(LedgerError::InvalidData); }
        }
        let parent = path.parent().ok_or(LedgerError::InvalidInput)?;
        let file = OpenOptions::new().read(true).custom_flags(NOFOLLOW | NONBLOCK | DIRECTORY)
            .open(parent).map_err(|_| LedgerError::Io)?;
        let metadata = file.metadata().map_err(|_| LedgerError::Io)?;
        if !metadata.is_dir() || metadata.permissions().mode() & 0o777 != 0o700 { return Err(LedgerError::InvalidData); }
        Ok(file)
    }
    fn private_file(file: &File) -> Result<(), LedgerError> {
        let m = file.metadata().map_err(|_| LedgerError::Io)?;
        if !m.is_file() || m.uid() != unsafe { geteuid() } || m.nlink() != 1 ||
            m.permissions().mode() & 0o777 != 0o600 { return Err(LedgerError::InvalidData); }
        Ok(())
    }
    pub(super) fn path_exists(path: &Path) -> Result<bool, LedgerError> {
        match fs::symlink_metadata(path) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(_) => Err(LedgerError::Io),
        }
    }
    pub(super) fn read_private(path: &Path, limit: usize) -> Result<Option<Vec<u8>>, LedgerError> {
        let _dir = private_parent(path)?;
        let file = match OpenOptions::new().read(true).custom_flags(NOFOLLOW | NONBLOCK).open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(LedgerError::Io),
        };
        private_file(&file)?;
        if file.metadata().map_err(|_| LedgerError::Io)?.len() > limit as u64 { return Err(LedgerError::Limit); }
        let mut bytes = Vec::new();
        file.take(limit as u64 + 1).read_to_end(&mut bytes).map_err(|_| LedgerError::Io)?;
        if bytes.len() > limit { return Err(LedgerError::Limit); }
        Ok(Some(bytes))
    }
    pub(super) fn atomic_replace(path: &Path, bytes: &[u8]) -> Result<(), LedgerError> {
        let dir = private_parent(path)?;
        if path_exists(path)? {
            let file = OpenOptions::new().read(true).custom_flags(NOFOLLOW | NONBLOCK)
                .open(path).map_err(|_| LedgerError::Io)?;
            private_file(&file)?;
        }
        let mut temp = OwnedFile::temporary(path)?;
        write_sync(&mut temp, bytes)?;
        fs::rename(&temp.path, path).map_err(|_| LedgerError::Io)?;
        temp.remove_on_drop = false;
        dir.sync_all().map_err(|_| LedgerError::DurabilityUnknown)?;
        Ok(())
    }
    pub(super) fn rename_archive(from: &Path, to: &Path) -> Result<(), LedgerError> {
        if from.parent() != to.parent() { return Err(LedgerError::InvalidInput); }
        let dir = private_parent(from)?;
        let source = OpenOptions::new().read(true).custom_flags(NOFOLLOW | NONBLOCK)
            .open(from).map_err(|_| LedgerError::Io)?;
        private_file(&source)?;
        if path_exists(to)? { return Err(LedgerError::Conflict); }
        fs::rename(from, to).map_err(|_| LedgerError::Io)?;
        dir.sync_all().map_err(|_| LedgerError::DurabilityUnknown)?;
        Ok(())
    }
    pub(super) fn read_disk(path: &Path) -> Result<Option<Disk>, LedgerError> {
        let file = match OpenOptions::new().read(true).custom_flags(NOFOLLOW | NONBLOCK).open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(LedgerError::Io),
        };
        private_file(&file)?;
        if file.metadata().map_err(|_| LedgerError::Io)?.len() > MAX_BYTES as u64 { return Err(LedgerError::Limit); }
        let mut bytes = Vec::new();
        file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(|_| LedgerError::Io)?;
        if bytes.len() > MAX_BYTES { return Err(LedgerError::Limit); }
        let disk: Disk = serde_json::from_slice(&bytes).map_err(|_| LedgerError::InvalidData)?;
        validate_disk(&disk)?; Ok(Some(disk))
    }
    pub(super) fn sync_existing(path: &Path) -> Result<(), LedgerError> {
        let file = OpenOptions::new().read(true).write(true).custom_flags(NOFOLLOW | NONBLOCK)
            .open(path).map_err(|_| LedgerError::Io)?;
        private_file(&file)?; file.sync_all().map_err(|_| LedgerError::Io)
    }
    struct Limited { bytes: Vec<u8> }
    impl Write for Limited {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if self.bytes.len().saturating_add(buf.len()) > MAX_BYTES {
                return Err(std::io::Error::other("usage ledger limit"));
            }
            self.bytes.extend_from_slice(buf); Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }
    pub(super) fn encode(disk: &Disk) -> Result<Vec<u8>, LedgerError> {
        let mut limited = Limited { bytes: Vec::new() };
        serde_json::to_writer(&mut limited, disk).map_err(|_| LedgerError::Limit)?;
        Ok(limited.bytes)
    }
    pub(super) struct OwnedFile {
        pub(super) path: PathBuf,
        file: Option<File>, dev: u64, ino: u64,
        pub(super) remove_on_drop: bool,
    }
    impl OwnedFile {
        fn create(path: PathBuf, lock: bool) -> Result<Self, LedgerError> {
            let file = OpenOptions::new().write(true).create_new(true).mode(0o600)
                .custom_flags(NOFOLLOW | NONBLOCK).open(&path).map_err(|e| {
                    if lock && e.kind() == std::io::ErrorKind::AlreadyExists { LedgerError::Busy }
                    else { LedgerError::Io }
                })?;
            let m = file.metadata().map_err(|_| LedgerError::Io)?;
            let owned = Self { path, file: Some(file), dev: m.dev(), ino: m.ino(), remove_on_drop: true };
            owned.file.as_ref().ok_or(LedgerError::Io)?.set_permissions(fs::Permissions::from_mode(0o600)).map_err(|_| LedgerError::Io)?;
            private_file(owned.file.as_ref().ok_or(LedgerError::Io)?)?;
            Ok(owned)
        }
        pub(super) fn lock(target: &Path) -> Result<Self, LedgerError> {
            let mut name = target.file_name().ok_or(LedgerError::InvalidInput)?.to_os_string();
            name.push(".lock"); Self::create(target.with_file_name(name), true)
        }
        pub(super) fn temporary(target: &Path) -> Result<Self, LedgerError> {
            let n = NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1)).map_err(|_| LedgerError::Limit)?;
            let mut name = target.file_name().ok_or(LedgerError::InvalidInput)?.to_os_string();
            name.push(format!(".tmp.{}.{n}", std::process::id()));
            Self::create(target.with_file_name(name), false)
        }
        fn same_path(&self) -> bool {
            fs::symlink_metadata(&self.path).is_ok_and(|m| m.is_file() &&
                !m.file_type().is_symlink() && m.dev() == self.dev && m.ino() == self.ino)
        }
        pub(super) fn remove(mut self) -> Result<(), LedgerError> {
            if !self.same_path() { return Err(LedgerError::Conflict); }
            fs::remove_file(&self.path).map_err(|_| LedgerError::Io)?;
            self.remove_on_drop = false; self.file.take(); Ok(())
        }
    }
    impl Drop for OwnedFile {
        fn drop(&mut self) {
            // Never remove a replacement inode. A stale lock is never adopted or
            // cleared automatically on a later invocation; it returns Busy.
            if self.remove_on_drop && self.same_path() { let _ = fs::remove_file(&self.path); }
        }
    }
    pub(super) fn write_sync(temp: &mut OwnedFile, bytes: &[u8]) -> Result<(), LedgerError> {
        let file = temp.file.as_mut().ok_or(LedgerError::Io)?;
        file.write_all(bytes).map_err(|_| LedgerError::Io)?;
        file.sync_all().map_err(|_| LedgerError::Io)?;
        temp.file.take(); Ok(())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod archive_tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt, sync::atomic::{AtomicU64, Ordering}};

    struct PrivateDir(PathBuf);
    impl PrivateDir {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "mochi-usage-archive-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
            Self(path)
        }
    }
    impl Drop for PrivateDir {
        fn drop(&mut self) { fs::remove_dir_all(&self.0).unwrap(); }
    }

    fn start(index: usize) -> AttemptStart {
        AttemptStart {
            key: AttemptKey {
                provider: "ollama".into(),
                owner: "ollama".into(),
                conversation: "c".repeat(128),
                attempt: format!("attempt-{index:05}"),
            },
            started_at: 100,
            server_id: Some("s".repeat(128)),
            requested_model: Some("m".repeat(512)),
        }
    }

    fn add_completed(ledger: &mut Ledger, index: usize) -> Result<(), LedgerError> {
        let start = start(index);
        ledger.begin(start.clone())?;
        if index == 0 {
            ledger.observe(&start.key, ServerSnapshot {
                sequence: 1,
                observed_at: 101,
                completeness: Completeness::Final,
                counters: ServerCounters { input_tokens: Some(3), output_tokens: Some(4), total_tokens: None },
                reported_model: Some("synthetic".into()),
            })?;
        }
        ledger.finish(&start.key, AttemptOutcome::Completed, 101)?;
        Ok(())
    }

    #[test]
    fn rotates_full_active_ledger_and_keeps_archived_usage_after_reopen() {
        let dir = PrivateDir::new();
        let path = dir.0.join("usage.json");
        let mut archive = ArchiveLedger::open(&path, "synthetic-ledger", 100).unwrap();

        let mut attempts = 0;
        loop {
            match add_completed(&mut archive.active, attempts) {
                Ok(()) => attempts += 1,
                Err(LedgerError::Limit) => break,
                Err(error) => panic!("unexpected ledger error: {error}"),
            }
        }
        assert!(attempts > 1);
        assert!(attempts < MAX_ATTEMPTS, "rotation should be triggered by the byte limit");
        let pending_key = start(attempts - 1).key;
        let pending = archive.active.attempts.get_mut(&pending_key).unwrap();
        pending.outcome = AttemptOutcome::Pending;
        pending.ended_at = None;
        archive.active.changed();
        archive.commit(102).unwrap();

        assert!(matches!(
            archive.begin(start(attempts), true, 103),
            Err(LedgerError::Limit)
        ));
        assert_eq!(archive.index.archive_count, 0);
        archive.active.finish(&pending_key, AttemptOutcome::Completed, 104).unwrap();
        archive.commit(105).unwrap();

        archive.begin(start(attempts), true, 106).unwrap();
        assert_eq!(archive.index.archive_count, 1);
        assert!(!archive.active.all_terminal());
        assert!(archive_path(&path, 1).unwrap().exists());

        let summary = archive.summarize("ollama", Some("ollama"));
        assert_eq!(summary.total.known_tokens.as_deref(), Some("7"));
        assert_eq!(
            summary.attempts.tracked as usize,
            attempts + 1,
            "old attempts: {attempts}, archived: {:?}, active: {}",
            archive.archived_owner.as_ref().map(|value| value.attempts.tracked),
            archive.active.attempt_count()
        );
        archive.commit(107).unwrap();

        drop(archive);
        let reopened = ArchiveLedger::open(&path, "synthetic-ledger", 108).unwrap();
        let summary = reopened.summarize("ollama", Some("ollama"));
        assert_eq!(summary.total.known_tokens.as_deref(), Some("7"));
        assert_eq!(summary.attempts.tracked as usize, attempts + 1);
    }

    #[test]
    fn recovers_archive_rename_before_index_update() {
        let dir = PrivateDir::new();
        let path = dir.0.join("usage.json");
        let mut archive = ArchiveLedger::open(&path, "synthetic-ledger", 100).unwrap();
        add_completed(&mut archive.active, 0).unwrap();
        archive.commit(102).unwrap();
        drop(archive);

        io::rename_archive(&path, &archive_path(&path, 1).unwrap()).unwrap();
        assert_eq!(archive_inventory(&path, 0).unwrap(), (1, true));
        let segment = Ledger::open(&archive_path(&path, 1).unwrap()).unwrap();
        assert_eq!(segment.ledger_id(), "synthetic-ledger");
        assert!(segment.all_terminal());
        assert!(segment.attempts.values().all(|record|
            record.start.key.provider == "ollama" && record.start.key.owner == "ollama"));
        open_archive(&path, 1, "synthetic-ledger").unwrap();

        let recovered = ArchiveLedger::open(&path, "synthetic-ledger", 103).unwrap();
        assert_eq!(recovered.index.archive_count, 1);
        assert_eq!(recovered.summarize("ollama", Some("ollama")).total.known_tokens.as_deref(), Some("7"));
        assert!(path.exists());
    }

    #[test]
    fn migrates_existing_ledger_without_dropping_usage() {
        let dir = PrivateDir::new();
        let path = dir.0.join("usage.json");
        let mut ledger = Ledger::new("synthetic-ledger", 100).unwrap();
        add_completed(&mut ledger, 0).unwrap();
        ledger.commit(&path, 0, 102).unwrap();

        let migrated = ArchiveLedger::open(&path, "synthetic-ledger", 103).unwrap();
        assert_eq!(migrated.index.archive_count, 0);
        assert_eq!(migrated.summarize("ollama", Some("ollama")).total.known_tokens.as_deref(), Some("7"));
        assert!(index_path(&path).unwrap().exists());
    }
}

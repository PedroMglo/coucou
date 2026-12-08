//! Test-only WAL envelope backend for #78. Uses the stock pathname VFS.
//! Signed authority, resource fences and effects stay on the original runtime.
use super::{Dir, Fault, Stamp};
use crate::pet_runtime::model::{CommitStatus, Error, Result};
use std::{
    ffi::{c_char, c_int, c_void, CStr, CString},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
    ptr::{self, NonNull},
};

const FILE: &str = ".wal-spike.sqlite";
const READWRITE: c_int = 0x02;
const CREATE: c_int = 0x04;
const NOFOLLOW: c_int = 0x01000000;
const BUSY: c_int = 5;
const LOCKED: c_int = 6;
const PERSIST_WAL: c_int = 10;
type Callback = unsafe extern "C" fn(*mut c_void, c_int, *mut *mut c_char, *mut *mut c_char) -> c_int;

#[link(name = "libsqlite3.so.0", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn sqlite3_open_v2(
        filename: *const c_char,
        db: *mut *mut c_void,
        flags: c_int,
        vfs: *const c_char,
    ) -> c_int;
    fn sqlite3_close_v2(db: *mut c_void) -> c_int;
    fn sqlite3_exec(
        db: *mut c_void,
        sql: *const c_char,
        callback: Option<Callback>,
        arg: *mut c_void,
        error: *mut *mut c_char,
    ) -> c_int;
    fn sqlite3_file_control(db: *mut c_void, name: *const c_char, op: c_int, data: *mut c_void) -> c_int;
    fn sqlite3_changes(db: *mut c_void) -> c_int;
}

type Rows = Vec<Vec<Option<String>>>;

unsafe extern "C" fn collect(
    context: *mut c_void,
    count: c_int,
    columns: *mut *mut c_char,
    _: *mut *mut c_char,
) -> c_int {
    let rows = &mut *context.cast::<Rows>();
    let mut row = Vec::new();
    for &column in std::slice::from_raw_parts(columns, count as usize) {
        row.push((!column.is_null()).then(|| CStr::from_ptr(column).to_string_lossy().into_owned()));
    }
    rows.push(row);
    0
}

struct Database(NonNull<c_void>);

impl Drop for Database {
    fn drop(&mut self) {
        unsafe { sqlite3_close_v2(self.0.as_ptr()) };
    }
}

fn checked(code: c_int) -> Result<()> {
    match code {
        0 => Ok(()),
        BUSY | LOCKED => Err(Error::Busy),
        _ => Err(Error::StorageUnavailable),
    }
}

impl Database {
    fn open(dir: &Dir, create: bool) -> Result<Option<Self>> {
        dir.check()?;
        let native_flags = if create { libc::O_RDWR | libc::O_CREAT } else { libc::O_RDONLY };
        let Some(_identity) = dir.open_file(FILE, native_flags)? else { return Ok(None) };

        let path = CString::new(dir.path.join(FILE).as_os_str().as_bytes())
            .map_err(|_| Error::UnsafePath)?;
        let mut raw = ptr::null_mut();
        let flags = READWRITE | NOFOLLOW | if create { CREATE } else { 0 };
        let code = unsafe { sqlite3_open_v2(path.as_ptr(), &mut raw, flags, ptr::null()) };
        let db = NonNull::new(raw).map(Self);
        checked(code)?;
        let db = db.ok_or(Error::StorageUnavailable)?;
        dir.check()?;
        if dir.open_file(FILE, libc::O_RDONLY)?.is_none() {
            return Err(Error::UnsafePath);
        }
        let mode = db.query(if create { "PRAGMA journal_mode=WAL" } else { "PRAGMA journal_mode" })?;
        if mode != [vec![Some("wal".into())]] {
            return Err(Error::StorageUnavailable);
        }
        let mut persist = 1 as c_int;
        checked(unsafe {
            sqlite3_file_control(db.0.as_ptr(), c"main".as_ptr(), PERSIST_WAL,
                                 (&mut persist as *mut c_int).cast())
        })?;
        db.query("PRAGMA synchronous=FULL; PRAGMA wal_autocheckpoint=0")?;
        if create {
            db.query("CREATE TABLE IF NOT EXISTS envelope (
                name TEXT PRIMARY KEY, generation INTEGER NOT NULL, payload BLOB NOT NULL
            )")?;
        }
        Ok(Some(db))
    }

    fn query(&self, query: &str) -> Result<Rows> {
        let sql = CString::new(query).map_err(|_| Error::StorageUnavailable)?;
        let mut rows = Rows::new();
        checked(unsafe {
            sqlite3_exec(self.0.as_ptr(), sql.as_ptr(), Some(collect),
                         (&mut rows as *mut Rows).cast(), ptr::null_mut())
        })?;
        Ok(rows)
    }

    fn generation(&self, name: &str) -> Result<Option<u64>> {
        self.query(&format!("SELECT generation FROM envelope WHERE name='{name}'"))?
            .first()
            .map(|r| r[0].as_deref().and_then(|v| v.parse().ok()).ok_or(Error::InvalidRecord))
            .transpose()
    }
}

const ROOT_ENV: &str = "COUCOU_WAL_SPIKE_EXPORT";

fn case_root(dir: &Dir) -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os(ROOT_ENV)?);
    let case = dir.path.parent()?.parent()?;
    if root.is_absolute() && case.parent()? == root && dir.path == case.join("profile/goals") {
        return Some(case.to_owned());
    }
    None
}

pub(super) fn enabled(dir: &Dir) -> bool {
    case_root(dir).is_some()
}

pub(super) fn goal_row(dir: &Dir, name: &str) -> bool {
    enabled(dir) && name.strip_suffix(".json").is_some_and(super::goal_id)
}

fn row_stamp(generation: u64) -> Stamp {
    Stamp(0, generation, 0, 0, 0, 0, 0, 0, 0, 0)
}

pub(super) fn bytes(dir: &Dir, name: &str, limit: usize) -> Result<Option<(Vec<u8>, Stamp)>> {
    let Some(db) = Database::open(dir, false)? else { return Ok(None) };
    let rows = db.query(&format!("SELECT generation, CASE WHEN length(payload) <= {limit}
                                THEN hex(payload) END FROM envelope WHERE name='{name}'"))?;
    dir.check()?;
    let Some(row) = rows.first() else { return Ok(None) };
    let generation = row[0].as_deref().and_then(|v| v.parse().ok()).ok_or(Error::InvalidRecord)?;
    let hex = row[1].as_deref().ok_or(Error::LimitReached)?;
    let payload = (0..hex.len()).step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i+2],16).map_err(|_|Error::InvalidRecord))
        .collect::<Result<Vec<_>>>()?;
    Ok(Some((payload, row_stamp(generation))))
}

pub(super) fn append_names(dir: &Dir, names: &mut Vec<String>) -> Result<()> {
    names.retain(|name| !matches!(name.as_str(), FILE | ".wal-spike.sqlite-wal" | ".wal-spike.sqlite-shm"));
    if let Some(db) = Database::open(dir, false)? {
        for row in db.query("SELECT name FROM envelope LIMIT 4097")? {
            names.push(row.into_iter().next().flatten().ok_or(Error::InvalidRecord)?);
            if names.len() >= 4096 {
                return Err(Error::LimitReached);
            }
        }
        dir.check()?;
    }
    Ok(())
}

pub(super) fn stabilize(dir: &Dir, name: &str) -> bool {
    let Some(db) = Database::open(dir, false).ok().flatten() else { return false };
    let durable = db.query("PRAGMA wal_checkpoint(FULL)").ok().is_some_and(|rows| {
        rows.first().and_then(|row| row.first()).and_then(Option::as_deref) == Some("0")
    });
    durable && db.generation(name).ok().flatten().is_some() && dir.durable().is_ok()
}

fn checkpoint(dir: &Dir, phase: &str) {
    use std::{fs, io::Write, os::unix::fs::OpenOptionsExt, time::{Duration, Instant}};
    let case = case_root(dir).unwrap();
    if case.file_name().and_then(|n| n.to_str()) != Some(phase) {
        return;
    }
    let mut marker = fs::OpenOptions::new().write(true).create_new(true).mode(0o600)
        .open(case.join("commit-boundary")).unwrap();
    marker.write_all(phase.as_bytes()).unwrap();
    marker.sync_all().unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("Test supervisor did not kill its original writer");
}

pub(super) fn publish(
    dir: &Dir,
    target: &str,
    bytes: &[u8],
    before: Option<&Stamp>,
    fault: Fault,
    current_guard: impl Fn() -> Result<()>,
) -> Result<CommitStatus> {
    let db = Database::open(dir, true)?.ok_or(Error::StorageUnavailable)?;
    db.query("BEGIN IMMEDIATE")?;
    let generation = db.generation(target)?;
    if generation.map(row_stamp).as_ref() != before {
        return Err(Error::Conflict);
    }
    if matches!(fault, Fault::BeforePublish) {
        return Err(Error::StorageUnavailable);
    }
    let generation = generation.unwrap_or(0).checked_add(1).ok_or(Error::LimitReached)?;
    if generation > i64::MAX as u64 {
        return Err(Error::LimitReached);
    }
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    db.query(&format!("INSERT INTO envelope(name,generation,payload) VALUES('{target}',{generation},X'{hex}')
                       ON CONFLICT(name) DO UPDATE SET generation=excluded.generation,payload=excluded.payload"))?;
    if unsafe { sqlite3_changes(db.0.as_ptr()) } != 1 {
        return Err(Error::Conflict);
    }
    current_guard()?;
    dir.check()?;
    checkpoint(dir, "beforeCommit");
    if db.query("COMMIT").is_err() {
        return Ok(CommitStatus::Uncertain);
    }
    checkpoint(dir, "afterCommit");
    if matches!(fault, Fault::AfterPublish) || dir.durable().is_err() || current_guard().is_err() {
        return Ok(CommitStatus::Uncertain);
    }
    Ok(CommitStatus::Durable)
}

#[cfg(target_os = "linux")]
mod tests {
    use super::*;
    use crate::pet_runtime::{admission_tests::Fixture, model::State, store::Store};
    use std::{
        fs,
        os::unix::{fs::DirBuilderExt, process::ExitStatusExt},
        process::{Child, Command},
        time::{Duration, Instant},
    };

    const WORKER: &str = "pet_runtime::store::wal_spike::tests::wal_writer_child";

    struct Worker(Child);

    impl Drop for Worker {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    #[ignore = "Private child, launched by WAL crash supervisor only"]
    fn wal_writer_child() {
        let export = PathBuf::from(std::env::var_os(ROOT_ENV).unwrap());
        let phase = std::env::var("COUCOU_WAL_SPIKE_CHILD").unwrap();
        assert!(export.is_absolute() && matches!(phase.as_str(), "beforeCommit" | "afterCommit"));
        let seed = Fixture::new();
        let spec = seed.goal("ollama").spec;
        let _ = Store::ensure(&export.join(phase).join("profile/goals")).unwrap()
            .create(spec, 100_000);
        panic!("Publication reached caller without WAL crash");
    }

    #[test]
    #[ignore = "Real SIGKILL at two Store publication boundaries, private SQLite files"]
    fn wal_store_commit_visibility() {
        let export = PathBuf::from(std::env::var_os(ROOT_ENV).unwrap());
        assert!(export.is_absolute() && fs::read_dir(&export).unwrap().next().is_none());
        for (phase, visible) in [("beforeCommit", false), ("afterCommit", true)] {
            let case = export.join(phase);
            for dir in [case.clone(), case.join("profile")] {
                fs::DirBuilder::new().mode(0o700).create(dir).unwrap();
            }
            let mut worker = Worker(Command::new(std::env::current_exe().unwrap())
                .args(["--exact", WORKER, "--ignored", "--nocapture", "--test-threads=1"])
                .env("COUCOU_WAL_SPIKE_CHILD", phase)
                .spawn().unwrap());
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                if fs::read(case.join("commit-boundary")).ok().as_deref() == Some(phase.as_bytes()) {
                    break;
                }
                assert!(Instant::now() < deadline && worker.0.try_wait().unwrap().is_none(),
                        "Writer failed before {phase}");
                std::thread::sleep(Duration::from_millis(10));
            }
            worker.0.kill().unwrap();
            assert_eq!(worker.0.wait().unwrap().signal(), Some(libc::SIGKILL));

            let path = case.join("profile/goals");
            let wal_len = fs::metadata(path.join(".wal-spike.sqlite-wal")).unwrap().len();
            assert!(wal_len > 32);
            let store = Store::existing(&path).unwrap().unwrap();
            let listing = store.list(None).unwrap();
            assert!(listing.complete, "{phase}: {} unavailable, {} pending",
                    listing.unavailable, listing.pending_artifacts);
            assert_eq!(listing.goals.len(), usize::from(visible));
            for summary in &listing.goals {
                let restored = store.read(&summary.id, &summary.pet_id).unwrap();
                assert_eq!(restored.state, State::Draft);
                assert_eq!(restored.revision, summary.revision);
                assert!(restored.admissions.is_empty());
            }
            println!("WAL_GOAL_COMMIT point={phase} signal=SIGKILL visible={visible} walBytes={wal_len}");
        }
    }
}

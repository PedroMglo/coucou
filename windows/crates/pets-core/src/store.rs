//! Durable blob store port with an explicit durability receipt.
//!
//! `write_atomic` replaces a blob all-or-nothing. A failure leaves the previous
//! bytes untouched. `Receipt::durable` is false when the data was written but the
//! parent directory could not be synced, so callers do not pretend the write is
//! crash-safe.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Receipt {
    pub durable: bool,
}

pub trait Store: Send + Sync {
    fn read(&self, key: &str) -> io::Result<Option<Vec<u8>>>;
    fn write_atomic(&self, key: &str, bytes: &[u8]) -> io::Result<Receipt>;
}

fn valid_key(key: &str) -> io::Result<()> {
    let ok = !key.is_empty()
        && key.len() <= 128
        && !key.starts_with('.')
        && key.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    if ok { Ok(()) } else { Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid store key")) }
}

/// Files under one directory: temp file, fsync, rename, then directory fsync.
#[derive(Debug)]
pub struct FsStore {
    dir: PathBuf,
}

impl FsStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }
}

impl Store for FsStore {
    fn read(&self, key: &str) -> io::Result<Option<Vec<u8>>> {
        valid_key(key)?;
        match fs::read(self.dir.join(key)) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn write_atomic(&self, key: &str, bytes: &[u8]) -> io::Result<Receipt> {
        valid_key(key)?;
        fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join(format!(".{key}.tmp"));
        let result = (|| {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(bytes)?;
            f.sync_all()?;
            fs::rename(&tmp, self.dir.join(key))
        })();
        if let Err(e) = result {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        let durable = fs::File::open(&self.dir).and_then(|d| d.sync_all()).is_ok();
        Ok(Receipt { durable })
    }
}

/// In-memory store with fault injection for crash and recovery tests.
#[derive(Debug, Default)]
pub struct MemStore {
    data: Mutex<HashMap<String, Vec<u8>>>,
    fail_next_write: Mutex<bool>,
    fail_next_sync: Mutex<bool>,
}

impl MemStore {
    pub fn new() -> Self {
        Self::default()
    }
    /// The next write fails and leaves the previous bytes in place.
    pub fn fail_next_write(&self) {
        *self.fail_next_write.lock().unwrap() = true;
    }
    /// The next write lands but reports `durable: false`.
    pub fn fail_next_sync(&self) {
        *self.fail_next_sync.lock().unwrap() = true;
    }
}

impl Store for MemStore {
    fn read(&self, key: &str) -> io::Result<Option<Vec<u8>>> {
        valid_key(key)?;
        Ok(self.data.lock().unwrap().get(key).cloned())
    }

    fn write_atomic(&self, key: &str, bytes: &[u8]) -> io::Result<Receipt> {
        valid_key(key)?;
        if std::mem::take(&mut *self.fail_next_write.lock().unwrap()) {
            return Err(io::Error::other("injected write failure"));
        }
        self.data.lock().unwrap().insert(key.to_string(), bytes.to_vec());
        let durable = !std::mem::take(&mut *self.fail_next_sync.lock().unwrap());
        Ok(Receipt { durable })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exercise(store: &dyn Store) -> Receipt {
        assert_eq!(store.read("a").unwrap(), None);
        let receipt = store.write_atomic("a", b"one").unwrap();
        assert_eq!(store.read("a").unwrap().unwrap(), b"one");
        store.write_atomic("a", b"two").unwrap();
        assert_eq!(store.read("a").unwrap().unwrap(), b"two");
        for bad in ["", "../x", ".hidden", "a/b", "a b"] {
            assert!(store.read(bad).is_err() && store.write_atomic(bad, b"x").is_err(), "{bad:?}");
        }
        receipt
    }

    #[test]
    fn fs_and_mem_stores_obey_the_same_contract() {
        let dir = std::env::temp_dir().join(format!("pets-core-store-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let receipt = exercise(&FsStore::new(&dir));
        // The common port permits a successful write without a directory-sync
        // guarantee. In particular, std::fs cannot open a directory for sync
        // on Windows. Do not turn that honest receipt into a test failure.
        #[cfg(unix)]
        assert!(receipt.durable, "the Unix temp filesystem supports directory sync");
        #[cfg(not(unix))]
        let _ = receipt;
        assert!(exercise(&MemStore::new()).durable);
        assert!(!dir.join(".a.tmp").exists(), "no temp file left behind");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn injected_write_failure_keeps_the_previous_bytes() {
        let s = MemStore::new();
        s.write_atomic("k", b"old").unwrap();
        s.fail_next_write();
        assert!(s.write_atomic("k", b"new").is_err());
        assert_eq!(s.read("k").unwrap().unwrap(), b"old");
        assert!(s.write_atomic("k", b"new").is_ok(), "failure is one-shot");
    }

    #[test]
    fn sync_failure_writes_the_data_but_is_reported_as_not_durable() {
        let s = MemStore::new();
        s.fail_next_sync();
        let r = s.write_atomic("k", b"v").unwrap();
        assert!(!r.durable);
        assert_eq!(s.read("k").unwrap().unwrap(), b"v");
    }
}

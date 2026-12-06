//! Local inbox separate from the observation journal and active profile.

use fs2::FileExt;
use serde::{Deserialize, Serialize};
use sleek_core::feedback::{Category, Entry, Id, MAX_ENTRIES};
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

pub const SCHEMA_VERSION: u8 = 1;
const MAX_ENTRY_BYTES: u64 = 256;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    schema_version: u8,
    timestamp_unix_ms: u64,
    category: String,
}

pub struct Snapshot {
    pub entries: Vec<Entry>,
    pub skipped: usize,
}

pub struct Inbox(PathBuf);

impl Inbox {
    pub fn new(home: PathBuf) -> Self {
        Self(home)
    }

    pub fn add(&self, category: Category, timestamp_unix_ms: u64) -> io::Result<Id> {
        self.add_with_id_source(category, timestamp_unix_ms, || {
            let mut bytes = [0; 16];
            getrandom::getrandom(&mut bytes).map_err(io::Error::other)?;
            Ok(Id::from_bytes(bytes))
        })
    }

    fn add_with_id_source(
        &self,
        category: Category,
        timestamp_unix_ms: u64,
        mut next_id: impl FnMut() -> io::Result<Id>,
    ) -> io::Result<Id> {
        let root = self
            .root(true)?
            .ok_or_else(|| io::Error::other("feedback inbox unavailable"))?;
        let _lock = Lock::acquire(&root)?;
        if ids(&root)?.len() >= MAX_ENTRIES {
            return Err(io::Error::other(
                "feedback inbox is full; remove an entry before adding another",
            ));
        }

        let mut available = None;
        for _ in 0..8 {
            let id = next_id()?;
            let path = entry_path(&root, &id);
            if !present(&path)? {
                available = Some((id, path));
                break;
            }
        }
        let (id, path) =
            available.ok_or_else(|| io::Error::other("could not allocate a unique feedback ID"))?;

        let pending = root.join(".incoming");
        // Only this lock's owner uses the staging file. A failed prior write was
        // never committed; remove a leftover staging file without following it.
        match fs::remove_file(&pending) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
        let result = (|| {
            let mut file = open(&pending, true, true)?;
            serde_json::to_writer(
                &mut file,
                &Record {
                    schema_version: SCHEMA_VERSION,
                    timestamp_unix_ms,
                    category: category.as_str().into(),
                },
            )
            .map_err(io::Error::other)?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            drop(file);
            fs::rename(&pending, &path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&pending);
        }
        result.map(|()| id)
    }

    pub fn find(&self, id: Id) -> io::Result<Option<Entry>> {
        let Some(root) = self.root(false)? else {
            return Ok(None);
        };
        match read_entry(&root, id) {
            Ok(entry) => Ok(Some(entry)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    pub fn snapshot(&self) -> io::Result<Snapshot> {
        let mut result = Snapshot {
            entries: Vec::new(),
            skipped: 0,
        };
        let Some(root) = self.root(false)? else {
            return Ok(result);
        };
        let _lock = Lock::acquire(&root)?;
        for id in ids(&root)? {
            match read_entry(&root, id) {
                Ok(entry) => result.entries.push(entry),
                Err(_) => result.skipped += 1,
            }
        }
        result.entries.sort_unstable_by(|lhs, rhs| {
            rhs.timestamp_unix_ms
                .cmp(&lhs.timestamp_unix_ms)
                .then_with(|| lhs.id.cmp(&rhs.id))
        });
        Ok(result)
    }

    pub fn remove(&self, id: &Id) -> io::Result<bool> {
        let Some(root) = self.root(false)? else {
            return Ok(false);
        };
        let _lock = Lock::acquire(&root)?;
        let path = entry_path(&root, id);
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(err) => return Err(err),
        };
        if !meta.is_file() {
            return Err(io::Error::other("feedback entry is not a regular file"));
        }
        fs::remove_file(path)?;
        Ok(true)
    }

    fn root(&self, create: bool) -> io::Result<Option<PathBuf>> {
        let state = self.0.join("state");
        let root = state.join("feedback");
        for dir in [&self.0, &state, &root] {
            if !directory(dir)? {
                if !create {
                    return Ok(None);
                }
                let mut builder = DirBuilder::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    builder.mode(0o700);
                }
                // Only the configured home may have missing ancestors.
                builder.recursive(dir == &self.0);
                match builder.create(dir) {
                    Ok(()) => {}
                    Err(err) if err.kind() == io::ErrorKind::AlreadyExists && directory(dir)? => {}
                    Err(err) => return Err(err),
                }
                if !directory(dir)? {
                    return Err(io::Error::other("feedback directory unavailable"));
                }
            }
        }
        Ok(Some(root))
    }
}

fn present(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err),
    }
}

fn directory(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => Err(io::Error::other(
            "feedback directory must be a real directory",
        )),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err),
    }
}

fn ids(root: &Path) -> io::Result<Vec<Id>> {
    let mut ids = Vec::new();
    for entry in fs::read_dir(root)? {
        let name = entry?.file_name();
        if let Some(id) = name
            .to_str()
            .and_then(|name| name.strip_suffix(".json"))
            .and_then(|id| id.parse().ok())
        {
            if ids.len() == MAX_ENTRIES {
                return Err(io::Error::other("feedback inbox exceeds its entry limit"));
            }
            ids.push(id);
        }
    }
    Ok(ids)
}

fn entry_path(root: &Path, id: &Id) -> PathBuf {
    root.join(format!("{}.json", id.as_str()))
}

fn read_entry(root: &Path, id: Id) -> io::Result<Entry> {
    let file = open(&entry_path(root, &id), false, false)?;
    let mut input = Vec::new();
    file.take(MAX_ENTRY_BYTES + 1).read_to_end(&mut input)?;
    if input.len() as u64 > MAX_ENTRY_BYTES {
        return Err(io::Error::other("feedback entry is too large"));
    }
    let record: Record = serde_json::from_slice(&input).map_err(io::Error::other)?;
    if record.schema_version != SCHEMA_VERSION {
        return Err(io::Error::other("unknown feedback schema"));
    }
    Ok(Entry {
        id,
        timestamp_unix_ms: record.timestamp_unix_ms,
        category: record.category.parse().map_err(io::Error::other)?,
    })
}

fn open(path: &Path, write: bool, fresh: bool) -> io::Result<File> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() => {
            return Err(io::Error::other("feedback path is not a regular file"))
        }
        Ok(_) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }
    let mut options = OpenOptions::new();
    options.read(true).write(write).create_new(fresh);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("feedback path is not a regular file"));
    }
    Ok(file)
}

struct Lock(File);

impl Lock {
    fn acquire(root: &Path) -> io::Result<Self> {
        let path = root.join("inbox.lock");
        let file = match open(&path, true, true) {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => open(&path, true, false)?,
            Err(err) => return Err(err),
        };
        let contended = fs2::lock_contended_error().raw_os_error();
        for _ in 0..25 {
            match file.try_lock_exclusive() {
                Ok(()) => return Ok(Self(file)),
                Err(err) if err.raw_os_error() == contended => {
                    thread::sleep(Duration::from_millis(10))
                }
                Err(err) => return Err(err),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "feedback inbox is busy",
        ))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_are_independent_of_clock_and_collision_does_not_replace_feedback() {
        let mut random = [0; 16];
        getrandom::getrandom(&mut random).unwrap();
        let fixture = std::env::temp_dir().join(format!(
            "sleek-feedback-{}",
            Id::from_bytes(random).as_str()
        ));
        fs::create_dir(&fixture).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(fixture.clone());
        let inbox = Inbox::new(fixture);
        let timestamp = 77;
        let first = inbox
            .add_with_id_source(Category::Other, timestamp, || Ok(Id::from_bytes([255; 16])))
            .unwrap();
        let mut entropy = [255, 1].into_iter();
        let second = inbox
            .add_with_id_source(Category::ToolFriction, timestamp, || {
                Ok(Id::from_bytes([entropy.next().unwrap(); 16]))
            })
            .unwrap();
        assert_ne!(first, second);
        let newest = inbox
            .add_with_id_source(Category::ContextMissing, timestamp + 1, || {
                Ok(Id::from_bytes([0; 16]))
            })
            .unwrap();
        let entries = inbox.snapshot().unwrap().entries;
        assert_eq!(
            entries.iter().map(|e| &e.id).collect::<Vec<_>>(),
            [&newest, &second, &first]
        );
        assert_eq!(entries[2].category, Category::Other);
        assert_eq!(entries[1].timestamp_unix_ms, timestamp);
        assert!(inbox.remove(&second).unwrap());
        assert_eq!(inbox.snapshot().unwrap().entries.len(), 2);
    }
}

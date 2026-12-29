mod finish;
mod finish_write;
mod git;
mod ledger;
mod lifecycle;
pub use ledger::LocalLedger;
mod read;
mod registry;

pub use git::GitWorktrees;
pub use registry::TomlRegistry;

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

fn existing_dir(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => Err(format!("{} must be a real directory", path.display())),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(at(path, err)),
    }
}

fn dir(path: &Path) -> Result<(), String> {
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            if existing_dir(path)? {
                Ok(())
            } else {
                Err(at(path, err))
            }
        }
        Err(err) => Err(at(path, err)),
    }
}

fn sandbox(home: &Path, create: bool) -> Result<Option<PathBuf>, String> {
    let root = home.join("sandbox");
    if !existing_dir(home)? {
        if !create {
            return Ok(None);
        }
        fs::create_dir_all(home).map_err(|err| at(home, err))?;
        if !existing_dir(home)? {
            return Err("Sleek Home disappeared".into());
        }
    }
    if create {
        dir(&root)?;
        Ok(Some(root))
    } else {
        Ok(existing_dir(&root)?.then_some(root))
    }
}

fn at(path: &Path, err: io::Error) -> String {
    format!("{}: {err}", path.display())
}

struct Lock(PathBuf);

impl Lock {
    fn acquire(path: PathBuf) -> Result<(Self, File), String> {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|err| {
                if err.kind() == io::ErrorKind::AlreadyExists {
                    format!(
                        "{} is locked; retry when the other operation finishes",
                        path.display()
                    )
                } else {
                    at(&path, err)
                }
            })?;
        Ok((Self(path), file))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn full_hash(value: &str) -> bool {
    matches!(value.len(), 40 | 64)
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

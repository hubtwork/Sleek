use super::{at, sandbox, Lock};
use serde::{Deserialize, Serialize};
use sleek_core::{
    knowledge::{Ledger, LedgerStore},
    workspace::{Project, Source},
};
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
};

pub struct LocalLedger(pub PathBuf);

#[derive(Serialize, Deserialize, PartialEq)]
enum Owner {
    Local(String, PathBuf, String),
    Remote(String, String),
}

fn owner(project: &Project) -> Owner {
    let id = project.id().as_str().to_owned();
    match project.source() {
        Source::Local { path, branch } => Owner::Local(id, path.clone(), branch.clone()),
        Source::Remote { url } => Owner::Remote(id, url.clone()),
    }
}

fn filename(project: &Project) -> String {
    format!("knowledge-{}.json", project.id().as_str())
}

impl LedgerStore for LocalLedger {
    fn load(&self, project: &Project) -> Result<Ledger, String> {
        let root = sandbox(&self.0, false)?.ok_or("missing sandbox")?;
        let path = root.join(filename(project));
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Ledger::default()),
            Err(e) => return Err(at(&path, e)),
            Ok(meta) => {
                if !meta.is_file() {
                    return Err("expected a regular candidate ledger".into());
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    if meta.mode() & 0o077 != 0 || meta.nlink() != 1 {
                        return Err("expected a private candidate ledger".into());
                    }
                }
            }
        }
        let data = fs::read(&path).map_err(|e| at(&path, e))?;
        let (saved, ledger): (Owner, Ledger) =
            serde_json::from_slice(&data).map_err(|_| "invalid candidate ledger")?;
        if saved != owner(project) {
            return Err("candidate ledger belongs to another registration".into());
        }
        Ok(ledger)
    }

    fn replace(&self, project: &Project, expected: u64, next: &Ledger) -> Result<(), String> {
        let root = sandbox(&self.0, false)?.ok_or("missing sandbox")?;
        let path = root.join(filename(project));
        let (_lock, _file) = Lock::acquire(path.with_extension("lock"))?;
        if self.load(project)?.generation() != expected {
            return Err("concurrent ledger change; list again".into());
        }
        let tmp = path.with_extension("tmp");
        let mut options = fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp).map_err(|e| at(&tmp, e))?;
        let _cleanup = Lock(tmp.clone());
        serde_json::to_writer(&mut file, &(owner(project), next)).map_err(|e| e.to_string())?;
        file.flush()
            .and_then(|()| file.sync_all())
            .map_err(|e| at(&tmp, e))?;
        drop(file);
        fs::rename(&tmp, &path).map_err(|e| at(&path, e))
    }
}

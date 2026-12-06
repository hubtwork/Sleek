use super::git::{git, run, GitWorktrees};
use super::lifecycle::{configure, finish_target, gitdir};
use sleek_core::workspace::{
    AppliedFinish, FinishChange, FinishPlan, FinishRead, FinishWrite, Project,
};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

impl FinishWrite for GitWorktrees {
    fn apply_finish(
        &self,
        project: &Project,
        plan: &FinishPlan,
        message: &str,
    ) -> Result<AppliedFinish, String> {
        let path = &plan.workspace;
        let repo = finish_target(&self.home, project, path, &plan.branch)?;
        let control = gitdir(&repo, path)?;
        let files: Vec<_> = plan
            .snapshot
            .changes
            .iter()
            .map(|change| change.path.as_str())
            .collect();
        let mut lock = IndexLock::acquire(&control)?;
        if self.read_finish(project, path, &plan.branch, &files)? != plan.snapshot {
            return Err("the reviewed change changed before applying".into());
        }
        let scratch = IndexScratch::create(&control)?;
        let temporary_index = scratch.0.join("index");
        let prepared = || {
            let mut command = configure(git(path));
            command.env("GIT_INDEX_FILE", &temporary_index);
            command
        };
        let commit = &plan.snapshot.commit;
        fs::copy(control.join("index"), &temporary_index)
            .map_err(|_| "could not copy task index while locked")?;
        for change in &plan.snapshot.changes {
            stage_reviewed(path, &temporary_index, commit, change)?;
        }
        let tree = object(run(
            prepared().arg("write-tree"),
            "write reviewed Git tree",
        )?)?;
        let changed = run(
            configure(git(path)).args([
                "diff-tree",
                "--no-commit-id",
                "--name-only",
                "-z",
                "-r",
                "--no-renames",
                &plan.snapshot.tree,
                &tree,
            ]),
            "validate that the prepared tree changes only the reviewed file",
        )?;
        let mut actual: Vec<_> = changed
            .strip_suffix(&[0])
            .unwrap_or(&changed)
            .split(|byte| *byte == 0)
            .collect();
        actual.sort_unstable();
        if !actual
            .iter()
            .copied()
            .eq(files.iter().map(|file| file.as_bytes()))
        {
            return Err("the prepared tree includes changes outside the reviewed file".into());
        }
        let result = run(
            configure(git(path))
                .env_remove("GIT_CONFIG_GLOBAL")
                .env_remove("GIT_CONFIG_NOSYSTEM")
                .args([
                    "commit-tree",
                    "--no-gpg-sign",
                    &tree,
                    "-p",
                    commit,
                    "-m",
                    message,
                ]),
            "create unsigned local commit using Git author configuration",
        )?;
        let next = object(result)?;
        lock.prepare(&temporary_index)?;
        if self.read_finish(project, path, &plan.branch, &files)? != plan.snapshot {
            return Err("the reviewed change changed before updating the task branch".into());
        }
        let branch = format!("refs/heads/{}", plan.branch);
        run(
            configure(git(path)).args(["update-ref", &branch, &next, commit]),
            "advance task branch only if it still matches the preview",
        )?;
        Ok(AppliedFinish {
            commit: next,
            index_synchronized: lock.publish(),
        })
    }
}

fn stage_reviewed(
    path: &Path,
    index: &Path,
    commit: &str,
    change: &FinishChange,
) -> Result<(), String> {
    let file = change.path.as_str();
    let entry = run(
        configure(git(path)).args(["--literal-pathspecs", "ls-tree", "-z", commit, "--", file]),
        "read reviewed Git file mode",
    )?;
    let mode = match entry.split(|byte| *byte == b' ').next() {
        Some(b"100644") => "100644",
        Some(b"100755") => "100755",
        _ => return Err("unsupported reviewed Git file mode".into()),
    };
    let contents = change.after.as_bytes();
    reject_filtered_contents(path, file, contents)?;
    let blob = hash_blob(
        configure(git(path)),
        &["-w", "--no-filters", "--stdin"],
        contents,
    )?;
    let entry = format!("{mode},{blob},{file}");
    run(
        configure(git(path)).env("GIT_INDEX_FILE", index).args([
            "update-index",
            "--cacheinfo",
            &entry,
        ]),
        "stage approved content in isolated Git index",
    )?;
    Ok(())
}

fn object(bytes: Vec<u8>) -> Result<String, String> {
    let text = String::from_utf8(bytes).map_err(|_| "Git object ID is not UTF-8")?;
    let id = text.trim_end_matches(['\r', '\n']);
    if !super::full_hash(id) {
        return Err("Git returned an invalid object ID".into());
    }
    Ok(id.into())
}

fn reject_filtered_contents(path: &Path, file: &str, contents: &[u8]) -> Result<(), String> {
    let native_config = || {
        let mut command = configure(git(path));
        command
            .env_remove("GIT_CONFIG_GLOBAL")
            .env_remove("GIT_CONFIG_NOSYSTEM");
        command
    };
    let attributes = run(
        native_config().args(["check-attr", "-z", "filter", "--", file]),
        "check whether Git would use a repository content filter",
    )?;
    let fields = attributes.split(|byte| *byte == 0).collect::<Vec<_>>();
    if !matches!(
        fields.as_slice(),
        [_, b"filter", b"unspecified" | b"unset", b""]
    ) {
        return Err("finish apply does not execute Git content filters; use the project's normal commit procedure".into());
    }
    let git_path = format!("--path={file}");
    let normalized = hash_blob(native_config(), &[&git_path, "--stdin"], contents)?;
    let raw = hash_blob(native_config(), &["--no-filters", "--stdin"], contents)?;
    if normalized != raw {
        return Err(
            "Git would normalize the reviewed bytes; use the project's normal commit procedure"
                .into(),
        );
    }
    Ok(())
}

fn hash_blob(mut command: Command, args: &[&str], contents: &[u8]) -> Result<String, String> {
    let mut child = command
        .arg("hash-object")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "could not start Git to store reviewed contents")?;
    let write = child
        .stdin
        .take()
        .ok_or("Git input unavailable")?
        .write_all(contents);
    let output = child
        .wait_with_output()
        .map_err(|_| "could not store reviewed contents")?;
    if write.is_err() || !output.status.success() {
        return Err("Git rejected the reviewed contents".into());
    }
    object(output.stdout)
}

struct IndexScratch(PathBuf);

impl IndexScratch {
    fn create(control: &Path) -> Result<Self, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        for _ in 0..8 {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = control.join(format!("sleek-finish-{}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err("could not prepare an isolated Git index".into()),
            }
        }
        Err("could not reserve a private Git index directory".into())
    }
}

impl Drop for IndexScratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct IndexLock {
    path: PathBuf,
    index: PathBuf,
    file: Option<File>,
    published: bool,
}

impl IndexLock {
    fn acquire(control: &Path) -> Result<Self, String> {
        let path = control.join("index.lock");
        let index = control.join("index");
        let mode = fs::symlink_metadata(&index).map_err(|_| "task index is unavailable")?;
        if !mode.is_file() {
            return Err("task index must be a regular file".into());
        }
        let file = OpenOptions::new().write(true).create_new(true).open(&path)
            .map_err(|_| "task index is locked or not writable; leave the local changes and retry in an authorized environment")?;
        let lock = Self {
            path,
            index,
            file: Some(file),
            published: false,
        };
        lock.file
            .as_ref()
            .unwrap()
            .set_permissions(mode.permissions())
            .map_err(|_| "could not preserve task index permissions")?;
        Ok(lock)
    }

    fn prepare(&mut self, source: &Path) -> Result<(), String> {
        let file = self.file.as_mut().ok_or("task index lock is unavailable")?;
        let mut prepared = File::open(source).map_err(|_| "prepared index is unavailable")?;
        io::copy(&mut prepared, file)
            .and_then(|_| file.sync_all())
            .map_err(|_| "could not prepare task index update")?;
        self.file = None;
        Ok(())
    }

    fn publish(&mut self) -> bool {
        self.published = fs::rename(&self.path, &self.index).is_ok();
        self.published
    }
}

impl Drop for IndexLock {
    fn drop(&mut self) {
        self.file = None;
        if !self.published {
            let _ = fs::remove_file(&self.path);
        }
    }
}

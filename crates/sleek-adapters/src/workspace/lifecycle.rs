//! Verify local Git ownership before listing or removing a task worktree.
use super::git::{bare, git, run, WORKSPACE_BASE};
use super::{at, existing_dir, full_hash, sandbox, Lock};
use sleek_core::workspace::{
    CloseBlocker, CloseError, CloseMode, CloseSafety, HistoryPolicy, Id, Listed, Project, Title,
};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

const TITLE_FILE: &str = "sleek-title";

const ACTIVE_GIT_MARKERS: &[&str] = &[
    "MERGE_HEAD",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "rebase-apply",
    "rebase-merge",
    "sequencer",
    "BISECT_START",
];

struct GitRecord {
    path: PathBuf,
    branch: Option<String>,
    head: Option<String>,
    locked: bool,
    prunable: bool,
    bare: bool,
}

pub(super) fn list(
    home: &Path,
    project: &Project,
    workspace_dir: &Path,
) -> Result<Vec<Listed>, String> {
    let Some((repo, directory)) = layout(home, project).map_err(CloseError::into_message)? else {
        return Ok(Vec::new());
    };
    if workspace_dir != directory {
        return Err("workspace path is outside the managed project directory".into());
    }
    let mut list = Vec::new();
    for record in records(&repo)? {
        if record.bare || !is_child(&record.path, &directory) {
            continue;
        }
        let Some(task) = record
            .path
            .file_name()
            .and_then(|value| value.to_str())
            .and_then(|value| Id::parse(value).ok())
        else {
            continue;
        };
        let path = directory.join(task.as_str());
        let title = if record.prunable {
            None
        } else {
            listed_title(&repo, &path)
        };
        list.push(Listed {
            project: project.id().clone(),
            path,
            task,
            branch: record.branch,
            head: record.head,
            locked: record.locked,
            prunable: record.prunable,
            title,
        });
    }
    Ok(list)
}

fn listed_title(repo: &Path, path: &Path) -> Option<Title> {
    if !existing_dir(path).ok()? {
        return None;
    }
    let link = path.join(".git");
    let pointer = read_small_file(&link, 64 * 1024)?;
    let target = git_line(pointer.as_bytes())
        .ok()?
        .strip_prefix("gitdir: ")?;
    let control = path.join(target);
    let prefix = repo.join("worktrees");
    if !existing_dir(&prefix).ok()? || check_control(&prefix, &control, &link).is_err() {
        return None;
    }
    Title::parse(&read_small_file(
        &control.join(TITLE_FILE),
        Title::MAX_BYTES,
    )?)
    .ok()
}

fn read_small_file(path: &Path, limit: usize) -> Option<String> {
    if !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    File::open(path)
        .ok()?
        .take((limit + 1) as u64)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() <= limit).then_some(text)
}

pub(super) fn set_title(
    home: &Path,
    project: &Project,
    path: &Path,
    branch: &str,
    title: &Title,
) -> Result<(), String> {
    let (repo, _) = layout(home, project)
        .map_err(CloseError::into_message)?
        .ok_or("managed worktree is unavailable")?;
    let projects = repo
        .parent()
        .ok_or("managed Git repository has no parent")?;
    let (_guard, lock) = Lock::acquire(projects.join(format!("{}.lock", project.id().as_str())))?;
    drop(lock);
    let repo = finish_target(home, project, path, branch)?;
    let control = gitdir(&repo, path)?;
    let destination = control.join(TITLE_FILE);
    match fs::symlink_metadata(&destination) {
        Ok(meta) if !meta.is_file() => return Err("workspace title is not a regular file".into()),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(at(&destination, error)),
    }
    let mut random = [0; 8];
    getrandom::getrandom(&mut random).map_err(|error| error.to_string())?;
    let pending = control.join(format!(
        "sleek-title-{:016x}.tmp",
        u64::from_ne_bytes(random)
    ));
    let (_pending_cleanup, mut file) = Lock::acquire(pending.clone())?;
    file.write_all(title.as_str().as_bytes())
        .map_err(|error| at(&pending, error))?;
    drop(file);
    fs::rename(&pending, &destination).map_err(|error| at(&destination, error))
}

pub(super) fn finish_target(
    home: &Path,
    project: &Project,
    path: &Path,
    branch: &str,
) -> Result<PathBuf, String> {
    let (repo, directory) = layout(home, project)
        .map_err(CloseError::into_message)?
        .ok_or("managed worktree is unavailable")?;
    if path.parent() != Some(directory.as_path()) || !existing_dir(path)? {
        return Err("managed worktree is unavailable".into());
    }
    let listed = records(&repo)?;
    let mut matching = listed
        .iter()
        .filter(|entry| !entry.bare && same_path(&entry.path, path));
    let entry = matching.next().ok_or("worktree is not registered")?;
    if matching.next().is_some()
        || entry.branch.as_deref() != Some(branch)
        || entry.locked
        || entry.prunable
    {
        return Err("worktree must be available on its registered task branch".into());
    }
    let control = gitdir(&repo, path)?;
    for indicator in ACTIVE_GIT_MARKERS {
        if present(&control.join(indicator))? {
            return Err("finish preview requires no active Git operation".into());
        }
    }
    Ok(repo)
}

pub(super) fn close(
    home: &Path,
    project: &Project,
    branch: &str,
    path: &Path,
    mode: CloseMode,
    history: HistoryPolicy,
) -> Result<CloseSafety, CloseError> {
    let (repo, directory) = layout(home, project)?.ok_or_else(|| {
        CloseError::blocked(
            CloseBlocker::MissingWorktree,
            "no managed workspaces for this project",
        )
    })?;
    if path.parent() != Some(directory.as_path()) {
        return Err(CloseError::blocked(
            CloseBlocker::UnsafeWorktree,
            "workspace path is outside the managed project directory",
        ));
    }

    // A dry run must not even create a lock. The applying path independently
    // rechecks every condition under the same lock used by workspace open.
    let _lock = if mode == CloseMode::Apply {
        let locks = repo
            .parent()
            .ok_or("managed Git repository has no parent")?;
        Some(Lock::acquire(locks.join(format!("{}.lock", project.id().as_str())))?.0)
    } else {
        None
    };
    let safety = verify_close(&repo, path, branch)?;
    if safety.unshared_history
        && !safety.equivalent_snapshot
        && history == HistoryPolicy::RequireIntegrated
    {
        return Err(CloseError::blocked(
            CloseBlocker::UnsharedCommits,
            format!(
                "task has commits not reachable from the last fetched baseline; after integration, run sleek project inspect {} --refresh and retry close, or explicitly acknowledge retaining the local task branch with --keep-unshared",
                project.id().as_str()
            ),
        ));
    }
    if mode == CloseMode::Preview {
        return Ok(safety);
    }

    run(
        configure(bare(&repo))
            .args(["worktree", "remove", "--"])
            .arg(path),
        "remove the task worktree without force",
    )?;
    if present(path)? || records(&repo)?.iter().any(|record| record.path == path) {
        return Err("Git reported success but the task directory or registration remains".into());
    }
    run(
        configure(bare(&repo)).args(["show-ref", "--verify", &format!("refs/heads/{branch}")]),
        "verify the task branch was kept",
    )?;
    Ok(safety)
}

fn verify_close(repo: &Path, path: &Path, branch: &str) -> Result<CloseSafety, CloseError> {
    if !existing_dir(path)? {
        return Err(CloseError::blocked(
            CloseBlocker::MissingWorktree,
            "task directory is missing; do not prune or recreate it automatically",
        ));
    }
    let canonical = path.canonicalize().map_err(|err| at(path, err))?;
    let cwd =
        std::env::current_dir().map_err(|err| format!("determine current directory: {err}"))?;
    if cwd
        .canonicalize()
        .map_err(|err| at(&cwd, err))?
        .starts_with(&canonical)
    {
        return Err(CloseError::blocked(
            CloseBlocker::InsideWorktree,
            "leave the task directory before closing it",
        ));
    }

    let found = records(repo)?;
    let mut matching = found
        .iter()
        .filter(|record| !record.bare && same_path(&record.path, path));
    let record = matching.next().ok_or_else(|| {
        CloseError::blocked(
            CloseBlocker::UnsafeWorktree,
            "task is not a registered managed Git worktree",
        )
    })?;
    if matching.next().is_some() || record.branch.as_deref() != Some(branch) {
        return Err(CloseError::blocked(
            CloseBlocker::UnsafeWorktree,
            "worktree registration is ambiguous or uses a different task branch",
        ));
    }
    if record.locked || record.prunable {
        return Err(CloseError::blocked(
            CloseBlocker::LockedWorktree,
            "cannot close a locked or prunable Git worktree",
        ));
    }
    let control = gitdir(repo, path)
        .map_err(|message| CloseError::blocked(CloseBlocker::UnsafeWorktree, message))?;
    let branch_ref = format!("refs/heads/{branch}");
    let checkout_ref = run(
        configure(git(path)).args(["symbolic-ref", "-q", "HEAD"]),
        "verify the checked-out task branch",
    )?;
    if git_line(&checkout_ref)? != branch_ref {
        return Err(CloseError::blocked(
            CloseBlocker::UnsafeWorktree,
            "worktree HEAD no longer points to the expected task branch",
        ));
    }
    for indicator in ACTIVE_GIT_MARKERS {
        if present(&control.join(indicator))? {
            return Err(CloseError::blocked(
                CloseBlocker::ActiveGitOperation,
                "finish the active Git operation before closing this workspace",
            ));
        }
    }

    let status = run(
        configure(git(path)).args([
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=no",
            "--ignore-submodules=none",
        ]),
        "inspect tracked files",
    )?;
    if !status.is_empty() {
        return Err(CloseError::blocked(
            CloseBlocker::TrackedChanges,
            "workspace contains staged or modified tracked files",
        ));
    }
    let index = run(
        configure(git(path)).args(["ls-files", "-v", "--stage", "-z"]),
        "inspect tracked index flags",
    )?;
    if entries(&index).any(|line| {
        line.first().is_some_and(u8::is_ascii_lowercase)
            || line.first() == Some(&b'S')
            || line.get(2..9) == Some(b"160000 ")
    }) {
        return Err(CloseError::blocked(
            CloseBlocker::UnsupportedIndex,
            "cannot close an index with submodules, sparse paths, or assume-unchanged flags",
        ));
    }

    let untracked = run(
        // Deliberately omit all exclude options: Git remove can otherwise
        // silently discard ignored files, e.g. a user's .env or local notes.
        configure(git(path)).args(["ls-files", "--others", "-z"]),
        "inspect ignored and untracked files",
    )?;
    if let Some(name) = entries(&untracked).next() {
        return Err(CloseError::blocked(
            CloseBlocker::LocalFiles,
            format!(
                "workspace contains an ignored or untracked path: {}",
                String::from_utf8_lossy(name).escape_default()
            ),
        ));
    }

    let mut ancestry = configure(bare(repo));
    ancestry.args(["merge-base", "--is-ancestor", &branch_ref, WORKSPACE_BASE]);
    let result = ancestry
        .output()
        .map_err(|err| format!("check task history: {err}"))?;
    let unshared_history = match result.status.code() {
        Some(0) => false,
        Some(1) => true,
        _ => {
            return Err(
                "cannot prove the task branch history against the last fetched baseline".into(),
            )
        }
    };
    let equivalent_snapshot = if unshared_history {
        let trees = run(
            configure(bare(repo)).args([
                "rev-parse",
                &format!("{branch_ref}^{{tree}}"),
                &format!("{WORKSPACE_BASE}^{{tree}}"),
            ]),
            "compare task and baseline snapshots",
        )?;
        let text = std::str::from_utf8(&trees)
            .map_err(|_| "Git returned an invalid snapshot comparison")?;
        let mut lines = text.lines();
        match (lines.next(), lines.next(), lines.next()) {
            (Some(task), Some(base), None) if !task.is_empty() && !base.is_empty() => task == base,
            _ => return Err("Git did not return two snapshot IDs".into()),
        }
    } else {
        false
    };
    Ok(CloseSafety {
        unshared_history,
        equivalent_snapshot,
    })
}

fn layout(home: &Path, project: &Project) -> Result<Option<(PathBuf, PathBuf)>, CloseError> {
    let Some(root) = sandbox(home, false)? else {
        return Ok(None);
    };
    let projects = root.join("projects");
    let worktrees = root.join("worktrees");
    let id = project.id().as_str();
    let repo = projects.join(id);
    let directory = worktrees.join(id);
    if !existing_dir(&projects)? || !existing_dir(&repo)? {
        return Ok(None);
    }
    for name in ["config", "HEAD"] {
        if !fs::symlink_metadata(repo.join(name))
            .map_err(|err| at(&repo.join(name), err))?
            .is_file()
        {
            return Err("managed Git control files must be regular files".into());
        }
    }
    if !existing_dir(&repo.join("objects"))? || !existing_dir(&repo.join("refs"))? {
        return Err("managed Git repository has unexpected objects or refs paths".into());
    }
    if !existing_dir(&worktrees)? || !existing_dir(&directory)? {
        // An inspection initializes the bare repository without creating any
        // worktrees. Missing roots are still an error if Git knows a checkout.
        if records(&repo)?.iter().all(|record| record.bare) {
            return Ok(None);
        }
        return Err(CloseError::blocked(
            CloseBlocker::MissingWorktree,
            "managed Git repository exists but its worktree root is missing",
        ));
    }
    Ok(Some((repo, directory)))
}

fn records(repo: &Path) -> Result<Vec<GitRecord>, String> {
    let output = run(
        configure(bare(repo)).args(["worktree", "list", "--porcelain", "-z"]),
        "read managed Git worktree registrations",
    )?;
    let text = String::from_utf8(output).map_err(|_| "Git worktree paths must be UTF-8")?;
    let mut result = Vec::new();
    for block in text.split("\0\0").filter(|block| !block.is_empty()) {
        let mut lines = block.trim_end_matches('\0').split('\0');
        let path = lines
            .next()
            .and_then(|line| line.strip_prefix("worktree "))
            .ok_or("unexpected Git worktree record")?;
        let path = PathBuf::from(path);
        if !path.is_absolute() {
            return Err("Git returned a nonabsolute worktree path".into());
        }
        let mut record = GitRecord {
            path,
            branch: None,
            head: None,
            locked: false,
            prunable: false,
            bare: false,
        };
        for line in lines {
            let kind = line.split_once(' ').map_or(line, |(kind, _)| kind);
            match kind {
                "bare" => record.bare = true,
                "locked" => record.locked = true,
                "prunable" => record.prunable = true,
                "branch" => {
                    if record.branch.is_some() {
                        return Err("multiple branches in a worktree record".into());
                    }
                    record.branch = Some(
                        line.strip_prefix("branch refs/heads/")
                            .ok_or("unexpected Git worktree branch ref")?
                            .to_owned(),
                    );
                }
                "HEAD" => {
                    record.head = line
                        .strip_prefix("HEAD ")
                        .filter(|hash| full_hash(hash))
                        .map(str::to_owned);
                }
                "detached" => {}
                _ => return Err("unexpected Git worktree attribute".into()),
            }
        }
        result.push(record);
    }
    Ok(result)
}

pub(super) fn gitdir(repo: &Path, path: &Path) -> Result<PathBuf, String> {
    let link = path.join(".git");
    if !fs::symlink_metadata(&link)
        .map_err(|err| at(&link, err))?
        .is_file()
    {
        return Err("workspace .git link is not a regular file".into());
    }
    let prefix = repo.join("worktrees");
    if !existing_dir(&prefix)? {
        return Err("managed Git worktree metadata directory is unavailable".into());
    }
    let output = run(
        configure(git(path)).args(["rev-parse", "--absolute-git-dir"]),
        "locate Git worktree metadata",
    )?;
    let control = PathBuf::from(git_line(&output)?);
    check_control(&prefix, &control, &link)?;
    Ok(control)
}

fn check_control(prefix: &Path, control: &Path, link: &Path) -> Result<(), String> {
    if !is_child(control, prefix) || !existing_dir(control)? {
        return Err("workspace Git link points outside its managed repository".into());
    }
    let reverse = control.join("gitdir");
    if !fs::symlink_metadata(&reverse)
        .map_err(|err| at(&reverse, err))?
        .is_file()
        || !same_path(
            &PathBuf::from(git_line(
                &fs::read(&reverse).map_err(|err| at(&reverse, err))?,
            )?),
            link,
        )
    {
        return Err("Git worktree reverse link does not match this workspace".into());
    }
    Ok(())
}

fn git_line(bytes: &[u8]) -> Result<&str, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "Git metadata path is not UTF-8")?;
    let line = text.strip_suffix('\n').unwrap_or(text);
    let line = line.strip_suffix('\r').unwrap_or(line);
    if line.is_empty() || line.contains(['\n', '\r', '\0']) {
        return Err("unsupported multiline or empty Git metadata path".into());
    }
    Ok(line)
}

pub(super) fn configure(mut command: Command) -> Command {
    // Local runtime inspection must not mutate Git's index or run a global
    // fsmonitor/hook. No network access is needed to list or close.
    let disabled = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let mut hooks = OsString::from("core.hooksPath=");
    hooks.push(disabled);
    command
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_CONFIG_GLOBAL", disabled)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["-c", "core.fsmonitor=false"])
        .arg("-c")
        .arg(hooks);
    command
}

fn entries(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes
        .split(|byte| *byte == 0)
        .filter(|line| !line.is_empty())
}

fn present(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(at(path, err)),
    }
}

fn same_path(left: &Path, right: &Path) -> bool {
    left == right
        || (left.is_absolute()
            && right.is_absolute()
            && matches!((left.canonicalize(), right.canonicalize()), (Ok(a), Ok(b)) if a == b))
}

fn is_child(path: &Path, parent: &Path) -> bool {
    path.parent()
        .is_some_and(|actual| same_path(actual, parent))
}

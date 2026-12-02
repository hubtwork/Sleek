//! Verify local Git ownership before listing or removing a task worktree.
use super::git::{bare, git, run};
use super::{at, existing_dir, sandbox, Lock};
use sleek_core::workspace::{CloseMode, CloseSafety, HistoryPolicy, Id, Listed, Project};
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

const SCRATCH: &str = ".sleek/scratch";
const OWNER: &str = "sleek-scratch-owner";
const OWNER_VERSION: &str = "sleek scratch v1\n";

struct GitRecord {
    path: PathBuf,
    branch: Option<String>,
    locked: bool,
    prunable: bool,
    bare: bool,
}

pub(super) fn initialize_scratch(repo: &Path, path: &Path) -> Result<Option<PathBuf>, String> {
    let control = gitdir(repo, path)?;
    if tracked_scratch(path)? {
        return Ok(None);
    }

    let parent = path.join(".sleek");
    let scratch = path.join(SCRATCH);
    // A project-owned non-directory/symlink or an existing scratch path is
    // a collision, not an invitation to take ownership.
    if matches!(fs::symlink_metadata(&parent), Ok(meta) if !meta.is_dir()) || present(&scratch)? {
        return Ok(None);
    }
    fs::create_dir_all(&parent).map_err(|err| at(&parent, err))?;
    fs::create_dir(&scratch).map_err(|err| at(&scratch, err))?;
    // This self-ignored file applies only inside this worktree's scratch
    // directory. It never changes a repo's tracked rules or shared excludes.
    create_file(&scratch.join(".gitignore"), "*\n")?;
    create_file(&control.join(OWNER), OWNER_VERSION)?;
    Ok(Some(scratch))
}

pub(super) fn list(
    home: &Path,
    project: &Project,
    workspace_dir: &Path,
) -> Result<Vec<Listed>, String> {
    let Some((repo, directory)) = layout(home, project)? else {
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
        list.push(Listed {
            project: project.id().clone(),
            path: directory.join(task.as_str()),
            task,
            branch: record.branch,
            locked: record.locked,
            prunable: record.prunable,
        });
    }
    Ok(list)
}

pub(super) fn close(
    home: &Path,
    project: &Project,
    branch: &str,
    path: &Path,
    mode: CloseMode,
    history: HistoryPolicy,
) -> Result<CloseSafety, String> {
    let (repo, directory) =
        layout(home, project)?.ok_or("no managed workspaces for this project")?;
    if path.parent() != Some(directory.as_path()) {
        return Err("workspace path is outside the managed project directory".into());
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
    if safety.unshared_history && history == HistoryPolicy::RequireIntegrated {
        return Err("task has commits not reachable from the last fetched baseline; integrate and refresh, or explicitly acknowledge retaining the local task branch with --keep-unshared".into());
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

fn verify_close(repo: &Path, path: &Path, branch: &str) -> Result<CloseSafety, String> {
    if !existing_dir(path)? {
        return Err("task directory is missing; do not prune or recreate it automatically".into());
    }
    let canonical = path.canonicalize().map_err(|err| at(path, err))?;
    let cwd =
        std::env::current_dir().map_err(|err| format!("determine current directory: {err}"))?;
    if cwd
        .canonicalize()
        .map_err(|err| at(&cwd, err))?
        .starts_with(&canonical)
    {
        return Err("leave the task directory before closing it".into());
    }

    let found = records(repo)?;
    let mut matching = found
        .iter()
        .filter(|record| !record.bare && same_path(&record.path, path));
    let record = matching
        .next()
        .ok_or("task is not a registered managed Git worktree")?;
    if matching.next().is_some() || record.branch.as_deref() != Some(branch) {
        return Err("worktree registration is ambiguous or uses a different task branch".into());
    }
    if record.locked || record.prunable {
        return Err("cannot close a locked or prunable Git worktree".into());
    }
    let control = gitdir(repo, path)?;
    let branch_ref = format!("refs/heads/{branch}");
    let checkout_ref = run(
        configure(git(path)).args(["symbolic-ref", "-q", "HEAD"]),
        "verify the checked-out task branch",
    )?;
    if git_line(&checkout_ref)? != branch_ref {
        return Err("worktree HEAD no longer points to the expected task branch".into());
    }
    for indicator in [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-apply",
        "rebase-merge",
        "sequencer",
        "BISECT_START",
    ] {
        if present(&control.join(indicator))? {
            return Err("finish the active Git operation before closing this workspace".into());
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
        return Err("workspace contains staged or modified tracked files".into());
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
        return Err(
            "cannot close an index with submodules, sparse paths, or assume-unchanged flags".into(),
        );
    }

    let scratch = path.join(SCRATCH);
    let scratch_exists = present(&scratch)?;
    let tracked_collision = scratch_exists && tracked_scratch(path)?;
    if scratch_exists
        && !tracked_collision
        && (!existing_dir(&path.join(".sleek"))? || !existing_dir(&scratch)?)
    {
        return Err("scratch route is not a real directory".into());
    }
    let marker = control.join(OWNER);
    let owns_scratch = present(&marker)?;
    if owns_scratch
        && (!fs::symlink_metadata(&marker)
            .map_err(|err| at(&marker, err))?
            .is_file()
            || fs::read(&marker).map_err(|err| at(&marker, err))? != OWNER_VERSION.as_bytes())
    {
        return Err("scratch ownership marker is invalid".into());
    }
    let discard_scratch = scratch_exists && owns_scratch && !tracked_collision;
    if discard_scratch {
        scan_scratch(&scratch)?;
    }
    let untracked = run(
        // Deliberately omit all exclude options: Git remove can otherwise
        // silently discard ignored files, e.g. a user's .env or local notes.
        configure(git(path)).args(["ls-files", "--others", "-z"]),
        "inspect ignored and untracked files",
    )?;
    for name in entries(&untracked) {
        if !discard_scratch || !name.starts_with(b".sleek/scratch/") {
            return Err(format!(
                "workspace contains an ignored or untracked path outside owned scratch: {}",
                String::from_utf8_lossy(name).escape_default()
            ));
        }
    }

    let mut ancestry = configure(bare(repo));
    ancestry.args([
        "merge-base",
        "--is-ancestor",
        &branch_ref,
        "refs/heads/sleek-base",
    ]);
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
    Ok(CloseSafety {
        discard_scratch,
        unshared_history,
    })
}

fn layout(home: &Path, project: &Project) -> Result<Option<(PathBuf, PathBuf)>, String> {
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
    if !existing_dir(&worktrees)? || !existing_dir(&directory)? {
        return Err("managed Git repository exists but its worktree root is missing".into());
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
                "detached" | "HEAD" => {}
                _ => return Err("unexpected Git worktree attribute".into()),
            }
        }
        result.push(record);
    }
    Ok(result)
}

fn gitdir(repo: &Path, path: &Path) -> Result<PathBuf, String> {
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
    if !is_child(&control, &prefix) || !existing_dir(&control)? {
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
            &link,
        )
    {
        return Err("Git worktree reverse link does not match this workspace".into());
    }
    Ok(control)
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

fn tracked_scratch(path: &Path) -> Result<bool, String> {
    let index = run(
        configure(git(path)).args(["ls-files", "-z"]),
        "check project-owned scratch paths",
    )?;
    let collision = entries(&index).any(|name| {
        let name = name.to_ascii_lowercase();
        name == b".sleek" || name == b".sleek/scratch" || name.starts_with(b".sleek/scratch/")
    });
    Ok(collision)
}

fn scan_scratch(path: &Path) -> Result<(), String> {
    let mut pending = vec![path.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).map_err(|err| at(&dir, err))? {
            let entry = entry.map_err(|err| at(&dir, err))?;
            if entry.file_name().eq_ignore_ascii_case(".git") {
                return Err(
                    "scratch contains nested Git metadata; keep it outside disposable data".into(),
                );
            }
            let kind = entry.file_type().map_err(|err| at(&entry.path(), err))?;
            if kind.is_dir() {
                pending.push(entry.path());
            } else if !kind.is_file() {
                return Err("scratch contains a symlink or special file".into());
            }
        }
    }
    Ok(())
}

fn configure(mut command: Command) -> Command {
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

fn create_file(path: &Path, data: &str) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|err| at(path, err))?;
    file.write_all(data.as_bytes()).map_err(|err| at(path, err))
}

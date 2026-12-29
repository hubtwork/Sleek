//! Read committed content from an explicitly inspected project snapshot.
use super::git::{bare, prepare_repo, refresh, run, GitWorktrees, WORKSPACE_BASE};
use super::{dir, existing_dir, full_hash, sandbox, Lock};
use sleek_core::workspace::{
    Inspected, InspectionMode, Project, ProjectRead, SearchMatch, SearchResults, SnapshotReadError,
    TaskSnapshotRead,
};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const INSPECTION_HEAD: &str = "refs/sleek/inspection-head";
const MAX_TEXT_BYTES: usize = 1024 * 1024;
const MAX_ROW_BYTES: usize = 64 * 1024;
const MAX_PATH_BYTES: usize = 4096 + 65;

impl ProjectRead for GitWorktrees {
    fn require_snapshot(&self, project: &Project, commit: &str) -> Result<(), SnapshotReadError> {
        checked_snapshot(&self.home, project, commit).map(|_| ())
    }

    fn inspect(&self, project: &Project, mode: InspectionMode) -> Result<Inspected, String> {
        let root = sandbox(&self.home, true)?.ok_or("missing sandbox directory")?;
        let projects = root.join("projects");
        dir(&projects)?;
        let id = project.id().as_str();
        let (_guard, lock_file) = Lock::acquire(projects.join(format!("{id}.lock")))?;
        drop(lock_file);
        let repo = prepare_repo(&projects, id)?;
        let baseline = refresh(&repo, project, INSPECTION_HEAD)?;
        let commit = object(&repo, INSPECTION_HEAD)?;
        if mode == InspectionMode::RefreshWorkspaceBaseline {
            run(
                bare(&repo).args(["update-ref", "--no-deref", WORKSPACE_BASE, &commit]),
                "update the workspace baseline",
            )?;
        }
        Ok(Inspected { commit, baseline })
    }

    fn read(
        &self,
        project: &Project,
        commit: &str,
        path: &str,
    ) -> Result<String, SnapshotReadError> {
        let repo = checked_snapshot(&self.home, project, commit)?;
        read_blob(&repo, commit, path)
    }

    fn search(
        &self,
        project: &Project,
        commit: &str,
        literal: &str,
        limit: usize,
        scope: Option<&str>,
    ) -> Result<SearchResults, String> {
        let repo = checked_snapshot(&self.home, project, commit)?;
        let mut command = local(&repo);
        if let Some(path) = scope {
            check_search_scope(&repo, commit, path)?;
            command.arg("--literal-pathspecs");
        }
        let mut child = command
            .args([
                "grep",
                "--no-color",
                "--no-textconv",
                "--no-recurse-submodules",
                "--no-column",
                "--full-name",
                "--threads=1",
                "-I",
                "-F",
                "-n",
                "-z",
                "-e",
                literal,
                commit,
                "--",
            ])
            .args(scope)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("start Git snapshot search: {err}"))?;
        let mut output = BufReader::new(child.stdout.take().expect("piped Git stdout"));
        let rows = search_rows(&mut output, commit, limit);
        drop(output);
        if !matches!(&rows, Ok(result) if !result.truncated) {
            // Stop the producer after an intentional cap or malformed output.
            let _ = child.kill();
        }
        let status = child
            .wait()
            .map_err(|err| format!("complete Git snapshot search: {err}"))?;
        let rows = rows?;
        if rows.truncated || status.success() || status.code() == Some(1) && rows.matches.is_empty()
        {
            Ok(rows)
        } else {
            Err(format!("Git snapshot search failed ({status})"))
        }
    }
}

fn check_search_scope(repo: &Path, commit: &str, path: &str) -> Result<(), String> {
    let entry = tree_entry(repo, commit, path)?;
    if entry.is_empty() {
        return Err("search scope does not exist at the pinned commit".into());
    }
    let header = entry_header(&entry, path).unwrap_or_default();
    if !header.starts_with("040000 tree ") && regular_blob(header).is_none() {
        return Err(
            "search scope must be a tracked regular file or directory at the pinned commit".into(),
        );
    }
    Ok(())
}

impl TaskSnapshotRead for GitWorktrees {
    fn read_task_tip(
        &self,
        project: &Project,
        branch: &str,
        commit: &str,
        path: &str,
    ) -> Result<String, String> {
        let repo = snapshot_repo(&self.home, project)?.ok_or("missing managed project cache")?;
        let reference = format!("refs/heads/{branch}");
        if !full_hash(commit) || object(&repo, &reference).as_deref() != Ok(commit) {
            return Err("commit is not the exact tip of this managed task branch".into());
        }
        read_blob(&repo, commit, path).map_err(String::from)
    }
}

pub(super) fn read_blob(
    repo: &Path,
    commit: &str,
    path: &str,
) -> Result<String, SnapshotReadError> {
    let entry = tree_entry(repo, commit, path)?;
    let blob = entry_header(&entry, path)
        .and_then(regular_blob)
        .ok_or_else(|| {
            SnapshotReadError::DocumentUnavailable(
                "path is not a regular tracked file at the pinned commit".into(),
            )
        })?;
    let bytes = capture(
        local(repo).args(["cat-file", "-s", blob]),
        "check Git blob size",
        32,
    )?;
    let size = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .ok_or_else(|| "invalid Git blob size".to_owned())?;
    if size > MAX_TEXT_BYTES {
        return Err(SnapshotReadError::DocumentUnavailable(
            "file exceeds the 1 MiB read limit".into(),
        ));
    }
    let body = capture(
        local(repo).args(["cat-file", "blob", blob]),
        "read Git blob",
        MAX_TEXT_BYTES,
    )?;
    if body.len() != size || body.contains(&0) {
        return Err(unreadable_text());
    }
    String::from_utf8(body).map_err(|_| unreadable_text())
}

fn unreadable_text() -> SnapshotReadError {
    SnapshotReadError::DocumentUnavailable("path is not a readable UTF-8 text file".into())
}

fn object(repo: &Path, reference: &str) -> Result<String, String> {
    let output = capture(
        local(repo).args([
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{reference}^{{commit}}"),
        ]),
        "resolve Git snapshot commit",
        128,
    )?;
    let hash = std::str::from_utf8(&output)
        .map_err(|_| "invalid Git commit hash")?
        .trim();
    if !full_hash(hash) {
        return Err("invalid Git commit hash".into());
    }
    Ok(hash.into())
}

fn checked_snapshot(
    home: &Path,
    project: &Project,
    commit: &str,
) -> Result<PathBuf, SnapshotReadError> {
    let unavailable = || {
        SnapshotReadError::SnapshotUnavailable(
            "commit is not reachable from this project's latest inspected baseline".into(),
        )
    };
    if !full_hash(commit) {
        return Err(unavailable());
    }
    let repo = snapshot_repo(home, project)?.ok_or_else(unavailable)?;
    // Resolve once, so a concurrent inspection cannot change the ancestry
    // constraint halfway through this read even if it moves the ref.
    let latest = object(&repo, INSPECTION_HEAD).map_err(|_| unavailable())?;
    if object(&repo, commit).as_deref() != Ok(commit) {
        return Err(unavailable());
    }
    let status = local(&repo)
        .args(["merge-base", "--is-ancestor", commit, &latest])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|err| format!("check inspection ancestry: {err}"))?;
    match status.code() {
        Some(0) => Ok(repo),
        Some(1) => Err(unavailable()),
        _ => Err(format!("cannot verify inspection ancestry (Git {status})").into()),
    }
}

fn snapshot_repo(home: &Path, project: &Project) -> Result<Option<PathBuf>, String> {
    let Some(root) = sandbox(home, false)? else {
        return Ok(None);
    };
    let projects = root.join("projects");
    if !existing_dir(&projects)? {
        return Ok(None);
    }
    let repo = projects.join(project.id().as_str());
    Ok(existing_dir(&repo)?.then_some(repo))
}

fn tree_entry(repo: &Path, commit: &str, path: &str) -> Result<Vec<u8>, String> {
    capture(
        local(repo).arg("--literal-pathspecs").args([
            "ls-tree",
            "--full-tree",
            "-z",
            commit,
            "--",
            path,
        ]),
        "find the file in the pinned snapshot",
        MAX_PATH_BYTES + 100,
    )
}

fn entry_header<'a>(entry: &'a [u8], path: &str) -> Option<&'a str> {
    let mut fields = entry.strip_suffix(&[0])?.splitn(2, |b| *b == b'\t');
    let header = fields.next()?;
    if fields.next()? != path.as_bytes() {
        return None;
    }
    std::str::from_utf8(header).ok()
}

fn regular_blob(header: &str) -> Option<&str> {
    header
        .strip_prefix("100644 blob ")
        .or_else(|| header.strip_prefix("100755 blob "))
        .filter(|v| full_hash(v))
}

fn local(repo: &Path) -> Command {
    let disabled = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let mut command = bare(repo);
    command
        .env("LC_ALL", "C")
        .env("GIT_CONFIG_GLOBAL", disabled)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ATTR_NOSYSTEM", "1")
        .args(["-c", &format!("core.attributesFile={disabled}")])
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env_remove("GIT_GRAFT_FILE")
        .env_remove("GIT_SHALLOW_FILE")
        .env_remove("GIT_REPLACE_REF_BASE");
    command
}

fn capture(command: &mut Command, stage: &str, max: usize) -> Result<Vec<u8>, String> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("{stage}: {err}"))?;
    let mut bytes = Vec::new();
    let read = child
        .stdout
        .take()
        .expect("piped Git stdout")
        .take((max + 1) as u64)
        .read_to_end(&mut bytes);
    if read.is_err() || bytes.len() > max {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|err| format!("{stage}: {err}"))?;
    read.map_err(|err| format!("{stage}: {err}"))?;
    if bytes.len() > max {
        return Err(format!("{stage}: output exceeds safe limit"));
    }
    if !status.success() {
        return Err(format!("{stage} failed (Git {status})"));
    }
    Ok(bytes)
}

fn field(reader: &mut impl BufRead, delimiter: u8, max: usize) -> Result<Option<Vec<u8>>, String> {
    let mut bytes = Vec::new();
    reader
        .take((max + 1) as u64)
        .read_until(delimiter, &mut bytes)
        .map_err(|err| format!("read Git search output: {err}"))?;
    if bytes.is_empty() {
        return Ok(None);
    }
    if bytes.pop() != Some(delimiter) {
        return Err("Git search produced an oversized or incomplete result".into());
    }
    Ok(Some(bytes))
}

fn search_rows(
    reader: &mut impl BufRead,
    commit: &str,
    limit: usize,
) -> Result<SearchResults, String> {
    let mut matches = Vec::new();
    while let Some(path) = field(reader, 0, MAX_PATH_BYTES)? {
        if matches.len() == limit {
            return Ok(SearchResults {
                matches,
                truncated: true,
            });
        }
        let invalid = "Git search produced an invalid result";
        let path = path
            .strip_prefix(commit.as_bytes())
            .and_then(|name| name.strip_prefix(b":"))
            .ok_or(invalid)?;
        let path = std::str::from_utf8(path).map_err(|_| "search returned a non-UTF-8 path")?;
        let number = field(reader, 0, 20)?.ok_or(invalid)?;
        let line = std::str::from_utf8(&number)
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|n| *n > 0)
            .ok_or(invalid)?;
        let body = field(reader, b'\n', MAX_ROW_BYTES)?.ok_or(invalid)?;
        if body.contains(&0) {
            return Err("search returned a binary line".into());
        }
        let text = String::from_utf8(body).map_err(|_| "search returned a non-UTF-8 line")?;
        matches.push(SearchMatch {
            path: path.into(),
            line,
            text,
        });
    }
    Ok(SearchResults {
        matches,
        truncated: false,
    })
}

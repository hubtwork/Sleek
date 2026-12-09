use super::lifecycle;
use super::{at, dir, existing_dir, sandbox, Lock};
use sleek_core::workspace::{
    CloseError, CloseMode, CloseSafety, HistoryPolicy, Listed, Project, Source, WorkspaceGit,
};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub(super) const WORKSPACE_BASE: &str = "refs/heads/sleek-base";

pub struct GitWorktrees {
    pub(super) home: PathBuf,
}

impl GitWorktrees {
    pub fn new(home: PathBuf) -> Self {
        Self { home }
    }
}

pub(super) fn git(cwd: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .current_dir(cwd)
        .stdin(Stdio::null())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ALLOW_PROTOCOL", "file:https:ssh");
    for key in [
        "GIT_CONFIG",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_NAMESPACE",
        "GIT_QUARANTINE_PATH",
    ] {
        command.env_remove(key);
    }
    command
}

pub(super) fn run(command: &mut Command, stage: &str) -> Result<Vec<u8>, String> {
    let out = command.output().map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            String::from("Git is required to manage workspaces; install Git and try again")
        } else {
            format!("{stage}: {err}")
        }
    })?;
    if !out.status.success() {
        // Transport diagnostics may contain credential-helper or remote output.
        return Err(format!("{stage} failed (Git {})", out.status));
    }
    Ok(out.stdout)
}

pub(super) fn bare(path: &Path) -> Command {
    let mut command = git(path);
    command.arg("--git-dir").arg(path);
    command
}

fn baseline(repo: &Path, project: &Project) -> Result<(OsString, String), String> {
    match project.source() {
        Source::Local { path, branch } => {
            if !path.is_dir() {
                return Err("registered local repository directory does not exist".into());
            }
            Ok((path.as_os_str().to_owned(), format!("refs/heads/{branch}")))
        }
        Source::Remote { url } => {
            let result = run(
                bare(repo).args(["ls-remote", "--symref", "--", url, "HEAD"]),
                "resolve remote default branch",
            )?;
            let output = String::from_utf8(result).map_err(|_| "remote HEAD is not UTF-8")?;
            let line = output.lines().find_map(|line| {
                line.strip_prefix("ref: ")
                    .and_then(|v| v.strip_suffix("\tHEAD"))
            });
            let head = line
                .filter(|v| v.starts_with("refs/heads/"))
                .ok_or("remote HEAD is not a branch")?;
            Ok((url.into(), head.into()))
        }
    }
}

pub(super) fn prepare_repo(projects: &Path, id: &str) -> Result<PathBuf, String> {
    let repo = projects.join(id);
    if !existing_dir(&repo)? {
        dir(&repo)?;
    }
    let repo_head = repo.join("HEAD");
    match fs::symlink_metadata(&repo_head) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err("managed Git HEAD must be a regular file".into()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            run(
                git(&repo).args([
                    "init",
                    "--bare",
                    "--template=",
                    "--initial-branch=sleek-base",
                    ".",
                ]),
                "initialize the managed Git repository",
            )?;
        }
        Err(err) => return Err(at(&repo_head, err)),
    }

    Ok(repo)
}

pub(super) fn refresh(repo: &Path, project: &Project, destination: &str) -> Result<String, String> {
    let (source, reference) = baseline(repo, project)?;
    run(
        bare(repo).args(["check-ref-format", &reference]),
        "validate baseline branch",
    )?;
    let refspec = format!("+{reference}:{destination}");
    run(
        bare(repo)
            .args([
                "fetch",
                "--no-tags",
                "--no-prune",
                "--no-auto-gc",
                "--no-write-fetch-head",
                "--no-recurse-submodules",
                "--",
            ])
            .arg(source)
            .arg(refspec),
        "fetch the registered baseline",
    )?;

    Ok(reference)
}

fn prepare_open_base<'a>(
    repo: &Path,
    project: &Project,
    expected: Option<&'a str>,
) -> Result<&'a str, String> {
    const CANDIDATE: &str = "refs/sleek/open-candidate";
    let Some(expected) = expected else {
        refresh(repo, project, WORKSPACE_BASE)?;
        return Ok(WORKSPACE_BASE);
    };

    refresh(repo, project, CANDIDATE)?;
    let actual = run(
        bare(repo).args(["show-ref", "--verify", "--hash", CANDIDATE]),
        "resolve the freshly fetched baseline",
    )?;
    let actual = std::str::from_utf8(&actual)
        .map_err(|_| "invalid Git commit hash")?
        .trim();
    if actual != expected {
        return Err(format!(
            "workspace base changed: expected {expected}, found {actual}; inspect the project again before opening"
        ));
    }

    run(
        bare(repo).args(["update-ref", WORKSPACE_BASE, expected]),
        "record the verified workspace baseline",
    )?;
    Ok(expected)
}

impl WorkspaceGit for GitWorktrees {
    fn open(
        &self,
        project: &Project,
        branch: &str,
        path: &Path,
        expected_base: Option<&str>,
    ) -> Result<(), String> {
        let root = sandbox(&self.home, true)?.ok_or("missing sandbox directory")?;
        let id = project.id().as_str();
        let projects = root.join("projects");
        let worktrees = root.join("worktrees");
        dir(&projects)?;
        dir(&worktrees)?;
        let project_worktrees = worktrees.join(id);
        dir(&project_worktrees)?;
        if path.parent() != Some(project_worktrees.as_path()) {
            return Err("workspace path is outside the managed project directory".into());
        }

        let (_guard, lock_file) = Lock::acquire(projects.join(format!("{id}.lock")))?;
        drop(lock_file);
        match fs::symlink_metadata(path) {
            Ok(_) => return Err("workspace path already exists; pick a new task ID".into()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(at(path, err)),
        }

        let repo = prepare_repo(&projects, id)?;
        let start = prepare_open_base(&repo, project, expected_base)?;

        let mut no_hooks = OsString::from("core.hooksPath=");
        no_hooks.push(repo.join("sleek-disabled-hooks"));
        let no_config = if cfg!(windows) {
            OsStr::new("NUL")
        } else {
            OsStr::new("/dev/null")
        };
        run(
            bare(&repo)
                .arg("-c")
                .arg(no_hooks)
                .env("GIT_CONFIG_GLOBAL", no_config)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .args(["worktree", "add", "-b", branch, "--"])
                .arg(path)
                .arg(start),
            "create the task worktree",
        )?;
        Ok(())
    }

    fn set_title(
        &self,
        project: &Project,
        path: &Path,
        branch: &str,
        title: &sleek_core::workspace::Title,
    ) -> Result<(), String> {
        lifecycle::set_title(&self.home, project, path, branch, title)
    }

    fn list(&self, project: &Project, path: &Path) -> Result<Vec<Listed>, String> {
        lifecycle::list(&self.home, project, path)
    }

    fn close(
        &self,
        project: &Project,
        branch: &str,
        path: &Path,
        mode: CloseMode,
        history: HistoryPolicy,
    ) -> Result<CloseSafety, CloseError> {
        lifecycle::close(&self.home, project, branch, path, mode, history)
    }
}

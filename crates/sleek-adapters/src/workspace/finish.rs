use super::finish_write::ensure_exact_git_bytes;
use super::git::{git, run, GitWorktrees};
use super::lifecycle::{configure, finish_target, gitdir};
use super::read::read_blob;
use sleek_core::workspace::{
    FinishChange, FinishRead, FinishSnapshot, Project, WorkspaceGitInspect, WorkspaceGitPaths,
};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

const MAX_BYTES: u64 = 1024 * 1024;

impl WorkspaceGitInspect for GitWorktrees {
    fn inspect_git_paths(
        &self,
        project: &Project,
        workspace: &Path,
        branch: &str,
    ) -> Result<WorkspaceGitPaths, String> {
        let managed = finish_target(&self.home, project, workspace, branch)?;
        let control = gitdir(&managed, workspace)?;
        let result = run(
            configure(git(workspace)).args([
                "rev-parse",
                "--path-format=absolute",
                "--show-toplevel",
                "--git-common-dir",
                "--git-path",
                "index",
            ]),
            "inspect managed workspace Git paths",
        )?;
        let text = std::str::from_utf8(&result).map_err(|_| "Git paths are not UTF-8")?;
        let [checkout, shared, index]: [&str; 3] = text
            .lines()
            .collect::<Vec<_>>()
            .try_into()
            .map_err(|_| "unexpected workspace Git paths")?;
        let canonical = |path: &Path| {
            path.canonicalize()
                .map_err(|_| "managed workspace Git path is unavailable")
        };
        let checkout = canonical(Path::new(checkout))?;
        let shared_git_dir = canonical(Path::new(shared))?;
        let task_git_dir = canonical(&control)?;
        let index = canonical(Path::new(index))?;
        if checkout != canonical(workspace)?
            || shared_git_dir != canonical(&managed)?
            || index != task_git_dir.join("index")
        {
            return Err("Git paths do not match the managed workspace".into());
        }
        Ok(WorkspaceGitPaths {
            checkout,
            task_git_dir,
            shared_git_dir,
            index,
            task_ref: format!("refs/heads/{branch}"),
        })
    }
}

impl FinishRead for GitWorktrees {
    fn read_finish(
        &self,
        project: &Project,
        workspace: &Path,
        branch: &str,
        files: &[&str],
    ) -> Result<FinishSnapshot, String> {
        let repo = finish_target(&self.home, project, workspace, branch)?;
        let (commit, tree) = identify(workspace, branch)?;
        check_change(workspace, files)?;
        let root = workspace
            .canonicalize()
            .map_err(|_| "worktree is unavailable")?;
        let changes = files
            .iter()
            .map(|file| {
                let after = working_text(&root, file)?;
                ensure_exact_git_bytes(workspace, file, after.as_bytes())?;
                Ok(FinishChange {
                    path: (*file).into(),
                    before: read_blob(&repo, &commit, file).map_err(String::from)?,
                    after,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        check_change(workspace, files)?;
        if identify(workspace, branch)? != (commit.clone(), tree.clone()) {
            return Err("workspace changed while reading the preview; retry".into());
        }
        for change in &changes {
            if working_text(&root, &change.path)? != change.after {
                return Err("workspace changed while reading the preview; retry".into());
            }
        }
        Ok(FinishSnapshot {
            commit,
            tree,
            changes,
        })
    }
}

fn identify(path: &Path, branch: &str) -> Result<(String, String), String> {
    let current_branch = run(
        configure(git(path)).args(["symbolic-ref", "--quiet", "--short", "HEAD"]),
        "read task branch",
    )?;
    if std::str::from_utf8(&current_branch)
        .map_err(|_| "task branch is not UTF-8")?
        .trim_end_matches(['\r', '\n'])
        != branch
    {
        return Err("task branch changed".into());
    }
    let result = run(
        configure(git(path)).args(["rev-parse", "HEAD", "HEAD^{tree}"]),
        "read task revision",
    )?;
    let text = std::str::from_utf8(&result).map_err(|_| "Git revision is not UTF-8")?;
    let [commit, tree]: [&str; 2] = text
        .lines()
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| "unexpected task revision data")?;
    Ok((commit.into(), tree.into()))
}

fn check_change(root: &Path, files: &[&str]) -> Result<(), String> {
    let status = run(
        configure(git(root)).args([
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=no",
            "--no-renames",
            "--ignore-submodules=none",
        ]),
        "inspect changes without writing the index",
    )?;
    let mut actual: Vec<_> = status
        .strip_suffix(&[0])
        .unwrap_or(&status)
        .split(|byte| *byte == 0)
        .map(|line| line.strip_prefix(b" M "))
        .collect::<Option<Vec<_>>>()
        .ok_or("preview requires only unstaged tracked file changes")?;
    actual.sort_unstable();
    if !actual
        .iter()
        .copied()
        .eq(files.iter().map(|file| file.as_bytes()))
    {
        return Err("preview requires exactly the selected unstaged tracked file changes".into());
    }
    let mode_diff = run(
        configure(git(root))
            .args([
                "--literal-pathspecs",
                "diff",
                "--summary",
                "--no-ext-diff",
                "--no-textconv",
                "--",
            ])
            .args(files),
        "check file modes",
    )?;
    if !mode_diff.is_empty() {
        return Err("preview cannot accept file mode or type changes".into());
    }
    Ok(())
}

fn working_text(root: &Path, file: &str) -> Result<String, String> {
    let mut path = root.to_path_buf();
    for part in file.split('/') {
        path.push(part);
        if fs::symlink_metadata(&path)
            .map_err(|_| "selected file is unavailable")?
            .file_type()
            .is_symlink()
        {
            return Err("selected file must not traverse a symbolic link".into());
        }
    }
    let absolute = path
        .canonicalize()
        .map_err(|_| "selected file is unavailable")?;
    if !absolute.starts_with(root) || !absolute.is_file() {
        return Err("select a regular file inside the worktree".into());
    }
    let mut bytes = Vec::new();
    File::open(absolute)
        .map_err(|_| "selected file cannot be opened")?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "selected file cannot be read")?;
    if bytes.len() as u64 > MAX_BYTES || bytes.contains(&0) {
        return Err("preview supports UTF-8 text up to 1 MiB".into());
    }
    String::from_utf8(bytes).map_err(|_| "selected file must be UTF-8 text".into())
}

use super::inspection::{check_commit, check_path};
use super::{task_branch, Id, Project, ProjectRegistry, Workspace, WorkspaceGit};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[derive(PartialEq, Eq)]
pub struct FinishChange {
    pub path: String,
    pub before: String,
    pub after: String,
}

impl FinishChange {
    pub fn before_sha256(&self) -> String {
        format!("{:x}", Sha256::digest(self.before.as_bytes()))
    }

    pub fn after_sha256(&self) -> String {
        format!("{:x}", Sha256::digest(self.after.as_bytes()))
    }
}

#[derive(PartialEq, Eq)]
pub struct FinishSnapshot {
    pub commit: String,
    pub tree: String,
    pub changes: Vec<FinishChange>,
}

pub struct FinishPlan {
    pub workspace: PathBuf,
    pub branch: String,
    pub snapshot: FinishSnapshot,
    pub id: String,
}

pub trait FinishRead {
    fn read_finish(
        &self,
        project: &Project,
        workspace: &Path,
        branch: &str,
        files: &[&str],
    ) -> Result<FinishSnapshot, String>;
}

pub trait FinishWrite: FinishRead {
    fn apply_finish(
        &self,
        project: &Project,
        plan: &FinishPlan,
        message: &str,
    ) -> Result<AppliedFinish, String>;
}

pub struct AppliedFinish {
    pub commit: String,
    pub index_synchronized: bool,
}

const MAX_FILES: usize = 16;

impl<R: ProjectRegistry, G: WorkspaceGit + FinishRead> Workspace<R, G> {
    pub fn finish_plan(
        &self,
        project: &Id,
        task: &Id,
        files: &[&str],
    ) -> Result<FinishPlan, String> {
        if files.is_empty() || files.len() > MAX_FILES {
            return Err("select between 1 and 16 tracked files to review".into());
        }
        let mut files = files.to_vec();
        files.sort_unstable();
        if files.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err("select each reviewed file only once".into());
        }
        for file in &files {
            check_path(file)?;
            if file.contains(':')
                || file
                    .split('/')
                    .any(|part| part.eq_ignore_ascii_case(".git"))
            {
                return Err("use a regular repository file, not Git metadata".into());
            }
        }
        let source = self.registered(project)?;
        let workspace = self.worktrees.join(project.as_str()).join(task.as_str());
        let branch = task_branch(task);
        let snapshot = self.git.read_finish(&source, &workspace, &branch, &files)?;
        check_commit(&snapshot.commit)?;
        check_commit(&snapshot.tree)?;
        if !snapshot
            .changes
            .iter()
            .map(|change| change.path.as_str())
            .eq(files)
        {
            return Err("preview did not return exactly the selected files".into());
        }
        if snapshot
            .changes
            .iter()
            .any(|change| change.before == change.after)
        {
            return Err("a selected file is unchanged".into());
        }
        let path = workspace.to_str().ok_or("workspace path must be UTF-8")?;
        let version = if snapshot.changes.len() == 1 {
            "sleek-finish-plan-v1"
        } else {
            "sleek-finish-plan-v2"
        };
        let mut digest = Sha256::new();
        let mut field = |value: &str| {
            digest.update((value.len() as u64).to_be_bytes());
            digest.update(value.as_bytes());
        };
        for value in [
            version,
            project.as_str(),
            task.as_str(),
            path,
            &branch,
            &snapshot.commit,
            &snapshot.tree,
        ] {
            field(value);
        }
        for change in &snapshot.changes {
            field(&change.path);
            field(&change.before_sha256());
            field(&change.after_sha256());
        }
        let id = format!("{:x}", digest.finalize());
        Ok(FinishPlan {
            workspace,
            branch,
            snapshot,
            id,
        })
    }
}

impl<R: ProjectRegistry, G: WorkspaceGit + FinishWrite> Workspace<R, G> {
    pub fn finish_apply(
        &self,
        project: &Id,
        task: &Id,
        files: &[&str],
        expected_plan: &str,
        message: &str,
    ) -> Result<AppliedFinish, String> {
        if message.trim().is_empty() || message.len() > 512 || message.chars().any(char::is_control)
        {
            return Err("provide a one-line commit message up to 512 bytes".into());
        }
        let plan = self.finish_plan(project, task, files)?;
        if plan.id != expected_plan {
            return Err(
                "finish plan no longer matches this task and change; review a new preview".into(),
            );
        }
        self.git
            .apply_finish(&self.registered(project)?, &plan, message)
    }
}

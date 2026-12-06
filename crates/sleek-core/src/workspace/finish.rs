use super::inspection::{check_commit, check_path};
use super::{task_branch, Id, Project, ProjectRegistry, Workspace, WorkspaceGit};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[derive(PartialEq, Eq)]
pub struct FinishSnapshot {
    pub commit: String,
    pub tree: String,
    pub before: String,
    pub after: String,
}

pub struct FinishPlan {
    pub workspace: PathBuf,
    pub branch: String,
    pub snapshot: FinishSnapshot,
    pub id: String,
    pub before_sha256: String,
    pub after_sha256: String,
}

pub trait FinishRead {
    fn read_finish(
        &self,
        project: &Project,
        workspace: &Path,
        branch: &str,
        file: &str,
    ) -> Result<FinishSnapshot, String>;
}

pub trait FinishWrite: FinishRead {
    fn apply_finish(
        &self,
        project: &Project,
        plan: &FinishPlan,
        file: &str,
        message: &str,
    ) -> Result<AppliedFinish, String>;
}

pub struct AppliedFinish {
    pub commit: String,
    pub index_synchronized: bool,
}

impl<R: ProjectRegistry, G: WorkspaceGit + FinishRead> Workspace<R, G> {
    pub fn finish_plan(&self, project: &Id, task: &Id, file: &str) -> Result<FinishPlan, String> {
        check_path(file)?;
        if file.contains(':')
            || file
                .split('/')
                .any(|part| part.eq_ignore_ascii_case(".git"))
        {
            return Err("use a regular repository file, not Git metadata".into());
        }
        let source = self.registered(project)?;
        let workspace = self.worktrees.join(project.as_str()).join(task.as_str());
        let branch = task_branch(task);
        let snapshot = self.git.read_finish(&source, &workspace, &branch, file)?;
        check_commit(&snapshot.commit)?;
        check_commit(&snapshot.tree)?;
        if snapshot.before == snapshot.after {
            return Err("the selected file is unchanged".into());
        }
        let before_sha256 = format!("{:x}", Sha256::digest(snapshot.before.as_bytes()));
        let after_sha256 = format!("{:x}", Sha256::digest(snapshot.after.as_bytes()));
        let path = workspace.to_str().ok_or("workspace path must be UTF-8")?;
        let mut digest = Sha256::new();
        for field in [
            "sleek-finish-plan-v1",
            project.as_str(),
            task.as_str(),
            path,
            &branch,
            &snapshot.commit,
            &snapshot.tree,
            file,
            &before_sha256,
            &after_sha256,
        ] {
            digest.update((field.len() as u64).to_be_bytes());
            digest.update(field.as_bytes());
        }
        let id = format!("{:x}", digest.finalize());
        Ok(FinishPlan {
            workspace,
            branch,
            snapshot,
            id,
            before_sha256,
            after_sha256,
        })
    }
}

impl<R: ProjectRegistry, G: WorkspaceGit + FinishWrite> Workspace<R, G> {
    pub fn finish_apply(
        &self,
        project: &Id,
        task: &Id,
        file: &str,
        expected_plan: &str,
        message: &str,
    ) -> Result<AppliedFinish, String> {
        if message.trim().is_empty() || message.len() > 512 || message.chars().any(char::is_control)
        {
            return Err("provide a one-line commit message up to 512 bytes".into());
        }
        let plan = self.finish_plan(project, task, file)?;
        if plan.id != expected_plan {
            return Err(
                "finish plan no longer matches this task and change; review a new preview".into(),
            );
        }
        self.git
            .apply_finish(&self.registered(project)?, &plan, file, message)
    }
}

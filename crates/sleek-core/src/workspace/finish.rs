use super::inspection::{check_commit, check_path};
use super::{task_branch, Id, Project, ProjectRegistry, Workspace, WorkspaceGit};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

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
        Ok(FinishPlan {
            workspace,
            branch,
            snapshot,
            before_sha256,
            after_sha256,
        })
    }
}

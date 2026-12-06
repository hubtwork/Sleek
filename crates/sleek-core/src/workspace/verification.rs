use super::inspection::{check_commit, check_path};
use super::{task_branch, Id, Project, ProjectRead, ProjectRegistry, Workspace, WorkspaceGit};

pub const UNCHANGED_TEXT_CHECK: &str = "unchanged-text-v1";

pub enum Verification {
    Passed,
    Failed,
    NotVerified(String),
}

pub trait TaskSnapshotRead {
    /// Read a tracked text file from the exact tip of the named managed branch.
    fn read_task_tip(
        &self,
        project: &Project,
        branch: &str,
        commit: &str,
        path: &str,
    ) -> Result<String, String>;
}

impl<R: ProjectRegistry, G: WorkspaceGit + ProjectRead + TaskSnapshotRead> Workspace<R, G> {
    pub fn verify_unchanged(
        &self,
        project: &Id,
        task: &Id,
        reference: &str,
        target: &str,
        path: &str,
    ) -> Result<Verification, String> {
        check_commit(reference)?;
        check_commit(target).map_err(|_| "use the full commit hash of the managed task tip")?;
        check_path(path)?;
        let project = match self.registered(project) {
            Ok(project) => project,
            Err(error) => return Ok(Verification::NotVerified(error)),
        };
        let reference = match self.git.read(&project, reference, path) {
            Ok(text) => text,
            Err(error) => {
                return Ok(Verification::NotVerified(format!(
                    "reference: {}",
                    String::from(error)
                )))
            }
        };
        let resolved = self
            .git
            .read_task_tip(&project, &task_branch(task), target, path);
        Ok(match resolved {
            Ok(text) if text == reference => Verification::Passed,
            Ok(_) => Verification::Failed,
            Err(error) => Verification::NotVerified(format!("target: {error}")),
        })
    }
}

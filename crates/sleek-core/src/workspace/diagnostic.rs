use super::{task_branch, Id, Project, ProjectRegistry, Workspace, WorkspaceGit};
use std::path::{Path, PathBuf};

pub struct WorkspaceGitPaths {
    pub checkout: PathBuf,
    pub task_git_dir: PathBuf,
    pub shared_git_dir: PathBuf,
    pub index: PathBuf,
    pub task_ref: String,
}

pub trait WorkspaceGitInspect {
    fn inspect_git_paths(
        &self,
        project: &Project,
        workspace: &Path,
        branch: &str,
    ) -> Result<WorkspaceGitPaths, String>;
}

impl<R: ProjectRegistry, G: WorkspaceGit + WorkspaceGitInspect> Workspace<R, G> {
    pub fn inspect_git_paths(&self, project: &Id, task: &Id) -> Result<WorkspaceGitPaths, String> {
        let registered = self.registered(project)?;
        self.git
            .inspect_git_paths(&registered, &self.path(project, task), &task_branch(task))
    }
}

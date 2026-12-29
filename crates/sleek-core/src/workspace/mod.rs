//! Project registration and lifecycle of managed Git workspaces.
mod close_error;
mod diagnostic;
mod finish;
mod github;
mod inspection;
pub(crate) use inspection::{check_commit, check_path};
mod verification;

pub use close_error::{CloseBlocker, CloseError};
pub use diagnostic::{WorkspaceGitInspect, WorkspaceGitPaths};
pub use finish::{
    AppliedFinish, FinishChange, FinishPlan, FinishRead, FinishSnapshot, FinishWrite,
};
pub use github::{GitHubRead, GitHubRepository, GitHubTarget};
pub use inspection::{
    AcceptedDecision, Inspected, InspectionMode, LineRange, ProjectRead, ReadLines, SearchMatch,
    SearchResults, SnapshotReadError,
};
use std::path::{Path, PathBuf};
pub use verification::{
    Handoff, HostReport, ReportStatus, SpecLine, TaskSnapshotRead, Verification,
    UNCHANGED_TEXT_CHECK,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Id(String);

impl Id {
    pub fn parse(input: &str) -> Result<Self, String> {
        let reserved = matches!(input, "aux" | "con" | "nul" | "prn")
            || (input.len() == 4
                && (input.starts_with("com") || input.starts_with("lpt"))
                && input.as_bytes()[3].is_ascii_digit());
        if input.is_empty()
            || input.len() > 63
            || !input.as_bytes()[0].is_ascii_alphanumeric()
            || reserved
            || !input.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
            })
        {
            return Err(String::from(
                "use a portable lowercase ID (1–63 letters, digits, hyphens or underscores)",
            ));
        }
        Ok(Self(input.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Source {
    Local { path: PathBuf, branch: String },
    Remote { url: String },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Project {
    id: Id,
    description: String,
    source: Source,
    github: Option<GitHubTarget>,
}

impl Project {
    pub fn new(id: Id, description: String, source: Source) -> Result<Self, String> {
        match &source {
            Source::Local { path, branch } => {
                if !path.is_absolute()
                    || branch.is_empty()
                    || branch.starts_with('-')
                    || branch.chars().any(char::is_whitespace)
                {
                    return Err("local projects need an absolute path and a branch name".into());
                }
            }
            Source::Remote { url } => {
                let https = url.strip_prefix("https://").is_some_and(|value| {
                    let host = value.split('/').next().unwrap_or_default();
                    !host.is_empty() && !host.contains('@')
                });
                if !(https || url.starts_with("ssh://") || url.starts_with("file://"))
                    || url.chars().any(char::is_whitespace)
                    || url.contains(['?', '#'])
                    || url.strip_prefix("ssh://").is_some_and(|value| {
                        value
                            .split('/')
                            .next()
                            .unwrap_or_default()
                            .split('@')
                            .count()
                            > 2
                            || value
                                .split('@')
                                .next()
                                .is_some_and(|user| value.contains('@') && user.contains(':'))
                    })
                {
                    return Err("use an https://, ssh:// or file:// URL without credentials, query, or fragment".into());
                }
            }
        }
        Ok(Self {
            id,
            description,
            source,
            github: None,
        })
    }

    pub fn with_github(mut self, github: Option<GitHubTarget>) -> Self {
        self.github = github;
        self
    }

    pub fn github_target(&self) -> Option<&GitHubTarget> {
        self.github.as_ref()
    }

    pub fn id(&self) -> &Id {
        &self.id
    }
    pub fn description(&self) -> &str {
        &self.description
    }
    pub fn source(&self) -> &Source {
        &self.source
    }
}

pub struct Opened {
    pub path: PathBuf,
    pub branch: String,
}

/// Whether a workspace close request may change disk and Git records.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CloseMode {
    Preview,
    Apply,
}

/// Explicit opt-in to the local task branch being the only retained copy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HistoryPolicy {
    RequireIntegrated,
    KeepUnsharedBranch,
}

pub struct CloseSafety {
    pub unshared_history: bool,
    pub equivalent_snapshot: bool,
}

pub struct Closed {
    pub path: PathBuf,
    pub branch: String,
    pub mode: CloseMode,
    pub unshared_history: bool,
    pub equivalent_snapshot: bool,
}

pub struct Title(String);

impl Title {
    pub const MAX_BYTES: usize = 256;

    pub fn parse(value: &str) -> Result<Self, String> {
        if value.len() > Self::MAX_BYTES
            || value.trim().is_empty()
            || value.chars().any(|c| {
                c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
        {
            return Err("workspace title must be a nonempty single line of at most 256 UTF-8 bytes".into());
        }
        Ok(Self(value.trim().to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

pub struct Listed {
    pub project: Id,
    pub task: Id,
    pub path: PathBuf,
    pub branch: Option<String>,
    pub head: Option<String>,
    pub locked: bool,
    pub prunable: bool,
    pub title: Option<Title>,
}

pub trait ProjectRegistry {
    fn list(&self) -> Result<Vec<Project>, String>;
    fn insert(&self, project: &Project) -> Result<(), String>;
}

pub trait WorkspaceGit {
    /// Refresh the registered source. If an expected base is given, refuse
    /// before creating a worktree or replacing the cleanup baseline on mismatch.
    fn open(
        &self,
        project: &Project,
        branch: &str,
        path: &Path,
        expected_base: Option<&str>,
    ) -> Result<(), String>;
    /// Report Git-native records under the expected managed project directory.
    fn list(&self, project: &Project, path: &Path) -> Result<Vec<Listed>, String>;
    fn set_title(
        &self,
        project: &Project,
        path: &Path,
        branch: &str,
        title: &Title,
    ) -> Result<(), String>;
    /// Preview or perform a checked removal. Keep the branch and verify both
    /// the Git record and directory are gone after Apply.
    fn close(
        &self,
        project: &Project,
        branch: &str,
        path: &Path,
        mode: CloseMode,
        history: HistoryPolicy,
    ) -> Result<CloseSafety, CloseError>;
}

pub struct Workspace<R, G> {
    registry: R,
    git: G,
    worktrees: PathBuf,
}

impl<R: ProjectRegistry, G: WorkspaceGit> Workspace<R, G> {
    pub fn new(registry: R, git: G, worktrees: PathBuf) -> Self {
        Self {
            registry,
            git,
            worktrees,
        }
    }

    pub fn register(&self, project: &Project) -> Result<(), String> {
        self.registry.insert(project)
    }

    pub fn projects(&self) -> Result<Vec<Project>, String> {
        self.registry.list()
    }

    pub fn open(
        &self,
        project: &Id,
        task: &Id,
        expected_base: Option<&str>,
    ) -> Result<Opened, String> {
        if let Some(commit) = expected_base {
            inspection::check_commit(commit)?;
        }
        let registered = self.registered(project)?;
        let path = self.path(project, task);
        let branch = task_branch(task);
        self.git.open(&registered, &branch, &path, expected_base)?;
        Ok(Opened { path, branch })
    }

    pub fn list(&self, project: Option<&Id>) -> Result<Vec<Listed>, String> {
        let projects = if let Some(id) = project {
            vec![self.registered(id)?]
        } else {
            self.projects()?
        };
        let mut workspaces = Vec::new();
        for registered in projects {
            workspaces.extend(
                self.git
                    .list(&registered, &self.worktrees.join(registered.id().as_str()))?,
            );
        }
        workspaces.sort_by(|a, b| {
            (a.project.as_str(), a.task.as_str()).cmp(&(b.project.as_str(), b.task.as_str()))
        });
        Ok(workspaces)
    }

    pub fn set_title(&self, project: &Id, task: &Id, title: &Title) -> Result<(), String> {
        let registered = self.registered(project)?;
        self.git.set_title(
            &registered,
            &self.path(project, task),
            &task_branch(task),
            title,
        )
    }

    pub fn close(
        &self,
        project: &Id,
        task: &Id,
        mode: CloseMode,
        history: HistoryPolicy,
    ) -> Result<Closed, CloseError> {
        let registered = self.registered(project)?;
        let path = self.path(project, task);
        let branch = task_branch(task);
        let safety = self.git.close(&registered, &branch, &path, mode, history)?;
        Ok(Closed {
            path,
            branch,
            mode,
            unshared_history: safety.unshared_history,
            equivalent_snapshot: safety.equivalent_snapshot,
        })
    }

    pub(crate) fn registered(&self, project: &Id) -> Result<Project, String> {
        self.projects()?
            .into_iter()
            .find(|registered| registered.id() == project)
            .ok_or_else(|| format!("project '{}' is not registered", project.as_str()))
    }

    fn path(&self, project: &Id, task: &Id) -> PathBuf {
        self.worktrees.join(project.as_str()).join(task.as_str())
    }
}

fn task_branch(id: &Id) -> String {
    format!("sleek/{}", id.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_not_paths_or_reserved_names() {
        for bad in [
            "",
            "../outside",
            "a/b",
            "abc.lock",
            "-x",
            "UPPER",
            "nul",
            "com1",
        ] {
            assert!(Id::parse(bad).is_err(), "{bad}");
        }
        assert!(Id::parse("payments-api_2").is_ok());
    }

    #[test]
    fn embedded_https_credentials_are_rejected() {
        let id = Id::parse("demo").unwrap();
        let source = Source::Remote {
            url: "https://user:token@example.invalid/repo".into(),
        };
        assert!(Project::new(id, String::new(), source).is_err());
    }
}

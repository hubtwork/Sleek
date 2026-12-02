//! Project registration and opening a managed Git workspace.
use std::path::{Path, PathBuf};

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
        })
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

pub trait ProjectRegistry {
    fn list(&self) -> Result<Vec<Project>, String>;
    fn insert(&self, project: &Project) -> Result<(), String>;
}

pub trait WorkspaceGit {
    /// Refresh the project's baseline and create a new worktree from it.
    /// Implementations must not create a worktree from a stale baseline.
    fn open(&self, project: &Project, branch: &str, path: &Path) -> Result<(), String>;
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

    pub fn open(&self, project: &Id, task: &Id) -> Result<Opened, String> {
        let registered = self
            .projects()?
            .into_iter()
            .find(|p| p.id() == project)
            .ok_or_else(|| format!("project '{}' is not registered", project.as_str()))?;
        let path = self.worktrees.join(project.as_str()).join(task.as_str());
        let branch = format!("sleek/{}", task.as_str());
        self.git.open(&registered, &branch, &path)?;
        Ok(Opened { path, branch })
    }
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

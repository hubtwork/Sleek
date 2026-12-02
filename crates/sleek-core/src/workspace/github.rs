//! An explicit GitHub API identity, independent of a project's Git transport.
use super::{Id, ProjectRegistry, Workspace, WorkspaceGit};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GitHubTarget {
    hostname: String,
    repository: String,
}

impl GitHubTarget {
    pub fn parse(hostname: &str, repository: &str) -> Result<Self, String> {
        if hostname.len() > 253
            || !hostname.contains('.')
            || hostname.split('.').any(|part| {
                part.is_empty()
                    || part.len() > 63
                    || part.starts_with('-')
                    || part.ends_with('-')
                    || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return Err("GitHub host must be a hostname without a scheme, port or path".into());
        }
        let Some((owner, name)) = repository.split_once('/') else {
            return Err("GitHub repository must be OWNER/REPO".into());
        };
        if owner.is_empty()
            || owner.len() > 100
            || owner.starts_with('-')
            || !owner
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || name.is_empty()
            || name.len() > 100
            || matches!(name, "." | "..")
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        {
            return Err("GitHub repository must be OWNER/REPO".into());
        }
        Ok(Self {
            hostname: hostname.to_ascii_lowercase(),
            repository: repository.into(),
        })
    }
    pub fn hostname(&self) -> &str {
        &self.hostname
    }
    pub fn repository(&self) -> &str {
        &self.repository
    }
}

pub struct GitHubRepository {
    pub full_name: String,
    pub default_branch: String,
    pub private: bool,
}

pub trait GitHubRead {
    fn repository(&self, target: &GitHubTarget) -> Result<GitHubRepository, String>;
}

impl<R: ProjectRegistry, G: WorkspaceGit> Workspace<R, G> {
    pub fn github(
        &self,
        project: &Id,
        gh: &impl GitHubRead,
    ) -> Result<(GitHubTarget, GitHubRepository), String> {
        let registered = self.registered(project)?;
        let target = registered
            .github_target()
            .ok_or("project has no explicit GitHub host and repository")?;
        Ok((target.clone(), gh.repository(target)?))
    }
}

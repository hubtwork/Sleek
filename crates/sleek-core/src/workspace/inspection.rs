//! Resolve and read an explicitly pinned revision of a registered project.
use super::{Id, Project, ProjectRegistry, Workspace};

pub struct Inspected {
    pub commit: String,
    pub baseline: String,
}

pub struct AcceptedDecision {
    pub anchor: String,
    pub path: String,
    pub text: String,
}

pub struct SearchMatch {
    pub path: String,
    pub line: usize,
    pub text: String,
}

pub struct SearchResults {
    pub matches: Vec<SearchMatch>,
    pub truncated: bool,
}

pub trait ProjectRead {
    /// Fetch a registered baseline. Never substitute a cached revision when fetching fails.
    fn inspect(&self, project: &Project) -> Result<Inspected, String>;
    /// Read a regular UTF-8 file from an exact revision reachable from the inspected baseline.
    fn read(&self, project: &Project, commit: &str, path: &str) -> Result<String, String>;
    /// Search literal, case-sensitive text at an exact revision reachable from the inspected baseline.
    fn search(
        &self,
        project: &Project,
        commit: &str,
        literal: &str,
        limit: usize,
    ) -> Result<SearchResults, String>;
}

impl<R: ProjectRegistry, G: super::WorkspaceGit + ProjectRead> Workspace<R, G> {
    pub fn inspect(&self, project: &Id) -> Result<Inspected, String> {
        self.git.inspect(&self.registered(project)?)
    }

    pub fn read(&self, project: &Id, commit: &str, path: &str) -> Result<String, String> {
        check_commit(commit)?;
        check_path(path)?;
        self.git.read(&self.registered(project)?, commit, path)
    }

    pub fn accepted_decision(
        &self,
        project: &Id,
        commit: &str,
        key: &Id,
    ) -> Result<AcceptedDecision, String> {
        check_commit(commit)?;
        let project = self.registered(project)?;
        let anchor = format!(".sleek/decisions/{}.ref", key.as_str());
        let reference = self
            .git
            .read(&project, commit, &anchor)
            .map_err(|err| format!("cannot resolve accepted decision at {anchor}: {err}"))?;
        let mut lines = reference.lines();
        let path = lines
            .next()
            .filter(|line| !line.is_empty() && line.trim() == *line);
        let Some(path) = path.filter(|_| lines.next().is_none()) else {
            return Err(format!(
                "{anchor} must contain exactly one repository-relative path"
            ));
        };
        check_path(path).map_err(|err| format!("invalid target in {anchor}: {err}"))?;
        if path.starts_with(".sleek/decisions/") {
            return Err(format!(
                "{anchor} must point to a document, not another decision reference"
            ));
        }
        let text = self.git.read(&project, commit, path).map_err(|err| {
            format!("cannot read the accepted document referenced by {anchor}: {err}")
        })?;
        Ok(AcceptedDecision {
            anchor,
            path: path.into(),
            text,
        })
    }

    pub fn search(
        &self,
        project: &Id,
        commit: &str,
        literal: &str,
        limit: usize,
    ) -> Result<SearchResults, String> {
        check_commit(commit)?;
        if literal.is_empty()
            || literal.len() > 1024
            || literal.chars().any(|c| matches!(c, '\n' | '\r' | '\0'))
        {
            return Err("search needs one nonempty literal line (up to 1024 bytes)".into());
        }
        if !(1..=100).contains(&limit) {
            return Err("search limit must be 1–100".into());
        }
        self.git
            .search(&self.registered(project)?, commit, literal, limit)
    }
}

pub(super) fn check_commit(commit: &str) -> Result<(), String> {
    if !matches!(commit.len(), 40 | 64)
        || !commit
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err("use the full commit hash returned by project inspect".into());
    }
    Ok(())
}

pub(super) fn check_path(path: &str) -> Result<(), String> {
    if path.is_empty()
        || path.len() > 4096
        || path.chars().any(char::is_control)
        || path.contains('\\')
        || path.split('/').any(|part| matches!(part, "" | "." | ".."))
        || path.as_bytes().get(1) == Some(&b':')
    {
        return Err("file path must be a repository-relative path without dot segments".into());
    }
    Ok(())
}

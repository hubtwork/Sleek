//! Resolve and read an explicitly pinned revision of a registered project.
use super::{Id, Project, ProjectRegistry, Workspace};

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum InspectionMode {
    SnapshotOnly,
    RefreshWorkspaceBaseline,
}

pub struct Inspected {
    pub commit: String,
    pub baseline: String,
}

pub struct AcceptedDecision {
    pub anchor: String,
    pub path: String,
    pub text: String,
}

/// Inclusive, one-based source coordinates.
pub struct LineRange {
    start: usize,
    end: usize,
}

impl LineRange {
    pub fn new(start: usize, end: usize) -> Result<Self, &'static str> {
        if start == 0 || end < start {
            return Err("line range requires 1 <= START <= END");
        }
        Ok(Self { start, end })
    }
}

pub struct ReadLines {
    pub text: String,
    pub actual: Option<(usize, usize)>,
    pub has_before: bool,
    pub eof: bool,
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

pub enum SnapshotReadError {
    SnapshotUnavailable(String),
    DocumentUnavailable(String),
    Other(String),
}

impl SnapshotReadError {
    fn with_context(self, wrap: impl FnOnce(String) -> String) -> Self {
        match self {
            Self::SnapshotUnavailable(message) => Self::SnapshotUnavailable(wrap(message)),
            Self::DocumentUnavailable(message) => Self::DocumentUnavailable(wrap(message)),
            Self::Other(message) => Self::Other(wrap(message)),
        }
    }
}

impl From<String> for SnapshotReadError {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}

impl From<SnapshotReadError> for String {
    fn from(error: SnapshotReadError) -> Self {
        match error {
            SnapshotReadError::SnapshotUnavailable(message)
            | SnapshotReadError::DocumentUnavailable(message)
            | SnapshotReadError::Other(message) => message,
        }
    }
}

pub trait ProjectRead {
    fn require_snapshot(&self, project: &Project, commit: &str) -> Result<(), SnapshotReadError>;
    /// Fetch a registered baseline. Never substitute a cached revision when fetching fails.
    fn inspect(&self, project: &Project, mode: InspectionMode) -> Result<Inspected, String>;
    /// Read a regular UTF-8 file from an exact revision reachable from the inspected baseline.
    fn read(
        &self,
        project: &Project,
        commit: &str,
        path: &str,
    ) -> Result<String, SnapshotReadError>;
    /// Search literal, case-sensitive text at an exact revision reachable from the inspected baseline.
    fn search(
        &self,
        project: &Project,
        commit: &str,
        literal: &str,
        limit: usize,
        scope: Option<&str>,
    ) -> Result<SearchResults, String>;
}

impl<R: ProjectRegistry, G: super::WorkspaceGit + ProjectRead> Workspace<R, G> {
    pub fn inspect(&self, project: &Id, mode: InspectionMode) -> Result<Inspected, String> {
        self.git.inspect(&self.registered(project)?, mode)
    }

    pub fn read(&self, project: &Id, commit: &str, path: &str) -> Result<String, String> {
        self.read_snapshot(project, commit, path)
            .map_err(String::from)
    }

    pub(crate) fn require_snapshot(&self, project: &Project, commit: &str) -> Result<(), String> {
        check_commit(commit)?;
        self.git
            .require_snapshot(project, commit)
            .map_err(String::from)
    }

    pub(crate) fn read_snapshot(
        &self,
        project: &Id,
        commit: &str,
        path: &str,
    ) -> Result<String, SnapshotReadError> {
        check_commit(commit)?;
        check_path(path)?;
        self.git.read(&self.registered(project)?, commit, path)
    }

    pub fn read_lines(
        &self,
        project: &Id,
        commit: &str,
        path: &str,
        range: LineRange,
    ) -> Result<ReadLines, SnapshotReadError> {
        let body = self.read_snapshot(project, commit, path)?;
        let mut lines = body.split_inclusive('\n').enumerate().peekable();
        let mut text = String::new();
        let mut last = None;
        for (index, line) in lines.by_ref().take(range.end) {
            if index + 1 >= range.start {
                text.push_str(line);
                last = Some(index + 1);
            }
        }
        Ok(ReadLines {
            actual: last.map(|end| (range.start, end)),
            text,
            has_before: range.start > 1 && !body.is_empty(),
            eof: lines.peek().is_none(),
        })
    }

    pub fn accepted_decision(
        &self,
        project: &Id,
        commit: &str,
        key: &Id,
    ) -> Result<AcceptedDecision, SnapshotReadError> {
        check_commit(commit)?;
        let project = self.registered(project)?;
        let anchor = format!(".sleek/decisions/{}.ref", key.as_str());
        let reference = self.git.read(&project, commit, &anchor).map_err(|err| {
            err.with_context(|message| {
                format!("cannot resolve accepted decision at {anchor}: {message}")
            })
        })?;
        let mut lines = reference.lines();
        let path = lines
            .next()
            .filter(|line| !line.is_empty() && line.trim() == *line);
        let Some(path) = path.filter(|_| lines.next().is_none()) else {
            return Err(SnapshotReadError::DocumentUnavailable(format!(
                "{anchor} must contain exactly one repository-relative path"
            )));
        };
        check_path(path).map_err(|err| {
            SnapshotReadError::DocumentUnavailable(format!("invalid target in {anchor}: {err}"))
        })?;
        if path.starts_with(".sleek/decisions/") {
            return Err(SnapshotReadError::DocumentUnavailable(format!(
                "{anchor} must point to a document, not another decision reference"
            )));
        }
        let text = self.git.read(&project, commit, path).map_err(|err| {
            err.with_context(|message| {
                format!("cannot read the accepted document referenced by {anchor}: {message}")
            })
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
        scope: Option<&str>,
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
        if let Some(path) = scope {
            check_path(path)?;
        }
        self.git
            .search(&self.registered(project)?, commit, literal, limit, scope)
    }
}

pub(crate) fn check_commit(commit: &str) -> Result<(), String> {
    if !matches!(commit.len(), 40 | 64)
        || !commit
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err("use the full commit hash returned by project inspect".into());
    }
    Ok(())
}

pub(crate) fn check_path(path: &str) -> Result<(), String> {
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

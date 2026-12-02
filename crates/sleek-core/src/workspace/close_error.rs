//! Typed workspace safety refusals with separate human diagnostics.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CloseBlocker {
    MissingWorktree,
    UnsafeWorktree,
    InsideWorktree,
    LockedWorktree,
    ActiveGitOperation,
    TrackedChanges,
    UnsupportedIndex,
    LocalFiles,
    UnsharedCommits,
}

impl CloseBlocker {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MissingWorktree => "missing_worktree",
            Self::UnsafeWorktree => "unsafe_worktree",
            Self::InsideWorktree => "inside_worktree",
            Self::LockedWorktree => "locked_worktree",
            Self::ActiveGitOperation => "active_git_operation",
            Self::TrackedChanges => "tracked_changes",
            Self::UnsupportedIndex => "unsupported_index",
            Self::LocalFiles => "local_files",
            Self::UnsharedCommits => "unshared_commits",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        [
            Self::MissingWorktree,
            Self::UnsafeWorktree,
            Self::InsideWorktree,
            Self::LockedWorktree,
            Self::ActiveGitOperation,
            Self::TrackedChanges,
            Self::UnsupportedIndex,
            Self::LocalFiles,
            Self::UnsharedCommits,
        ]
        .into_iter()
        .find(|reason| reason.as_str() == value)
    }
}

pub struct CloseError {
    blocker: Option<CloseBlocker>,
    message: String,
}

impl CloseError {
    pub fn blocked(blocker: CloseBlocker, message: impl Into<String>) -> Self {
        Self {
            blocker: Some(blocker),
            message: message.into(),
        }
    }

    pub fn blocker(&self) -> Option<CloseBlocker> {
        self.blocker
    }

    pub fn into_message(self) -> String {
        self.message
    }
}

impl From<String> for CloseError {
    fn from(message: String) -> Self {
        Self {
            blocker: None,
            message,
        }
    }
}

impl From<&str> for CloseError {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

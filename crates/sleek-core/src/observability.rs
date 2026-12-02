//! Privacy-minimal Sleek outcomes and explicitly scoped host observations.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    ProjectInspect,
    WorkspaceOpen,
    WorkspaceClosePreview,
    WorkspaceClose,
}

impl Operation {
    pub const ALL: [Self; 4] = [
        Self::ProjectInspect,
        Self::WorkspaceOpen,
        Self::WorkspaceClosePreview,
        Self::WorkspaceClose,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ProjectInspect => "project_inspect",
            Self::WorkspaceOpen => "workspace_open",
            Self::WorkspaceClosePreview => "workspace_close_preview",
            Self::WorkspaceClose => "workspace_close",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == value)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    Blocked(crate::workspace::CloseBlocker),
    Succeeded,
    Failed,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Blocked(_) => "blocked",
            Self::Failed => "failed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "succeeded" => Some(Self::Succeeded),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Event {
    pub timestamp_unix_ms: u64,
    pub sleek_version: String,
    pub operation: Operation,
    pub outcome: Outcome,
    pub duration_ms: u64,
}

/// Codex invoked its Bash PostToolUse callback. This does not attest to
/// successful exit, elapsed execution time, or complete tool coverage.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CodexBashCompleted {
    pub timestamp_unix_ms: u64,
    pub sleek_version: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum JournalEvent {
    Cli(Event),
    CodexBash(CodexBashCompleted),
}

impl JournalEvent {
    pub fn timestamp_unix_ms(&self) -> u64 {
        match self {
            Self::Cli(event) => event.timestamp_unix_ms,
            Self::CodexBash(event) => event.timestamp_unix_ms,
        }
    }
}

impl From<Event> for JournalEvent {
    fn from(event: Event) -> Self {
        Self::Cli(event)
    }
}

pub struct OperationStats {
    pub operation: Operation,
    pub succeeded: usize,
    pub failed: usize,
    pub blocked: usize,
    pub duration_p50_ms: Option<u64>,
    pub duration_p95_ms: Option<u64>,
}

pub fn summarize(events: &[Event]) -> [OperationStats; 4] {
    Operation::ALL.map(|operation| {
        let mut durations = Vec::new();
        let mut succeeded = 0;
        let mut blocked = 0;
        for event in events.iter().filter(|event| event.operation == operation) {
            durations.push(event.duration_ms);
            match event.outcome {
                Outcome::Succeeded => succeeded += 1,
                Outcome::Blocked(_) => blocked += 1,
                Outcome::Failed => {}
            }
        }
        durations.sort_unstable();
        let n = durations.len();
        let percentile =
            |p: usize| (!durations.is_empty()).then(|| durations[(p * n).div_ceil(100) - 1]);
        OperationStats {
            operation,
            succeeded,
            failed: n - succeeded - blocked,
            blocked,
            duration_p50_ms: percentile(50),
            duration_p95_ms: percentile(95),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_include_both_outcomes_and_keep_preview_separate() {
        let events = [10, 30, 20].map(|duration_ms| Event {
            timestamp_unix_ms: 0,
            sleek_version: "test".into(),
            operation: Operation::WorkspaceClosePreview,
            outcome: if duration_ms == 30 {
                Outcome::Failed
            } else {
                Outcome::Succeeded
            },
            duration_ms,
        });
        let stats = summarize(&events);
        assert_eq!((stats[2].succeeded, stats[2].failed), (2, 1));
        assert_eq!(stats[2].duration_p50_ms, Some(20));
        assert_eq!(stats[2].duration_p95_ms, Some(30));
        assert_eq!(stats[3].duration_p50_ms, None);
    }
}

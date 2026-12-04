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

pub const UTC_DAY_MS: u64 = 86_400_000;

#[derive(Default)]
pub struct DailyObservation {
    pub utc_day: u64,
    pub succeeded: usize,
    pub blocked: usize,
    pub failed: usize,
    pub codex_callbacks: usize,
    pub duration_p50_ms: Option<u64>,
    pub duration_p95_ms: Option<u64>,
}

/// Keep host callbacks out of CLI latency and outcome metrics.
pub fn summarize_daily(events: &[JournalEvent], now_unix_ms: u64) -> Vec<DailyObservation> {
    let end = now_unix_ms / UTC_DAY_MS;
    let start = end.saturating_sub(6);
    let mut buckets: Vec<_> = (start..=end)
        .map(|utc_day| {
            (
                DailyObservation {
                    utc_day,
                    ..Default::default()
                },
                Vec::new(),
            )
        })
        .collect();
    for event in events {
        let event_day = event.timestamp_unix_ms() / UTC_DAY_MS;
        if event_day < start || event.timestamp_unix_ms() > now_unix_ms {
            continue;
        }
        let (meta, durations) = &mut buckets[(event_day - start) as usize];
        match event {
            JournalEvent::Cli(row) => {
                durations.push(row.duration_ms);
                match row.outcome {
                    Outcome::Succeeded => meta.succeeded += 1,
                    Outcome::Blocked(_) => meta.blocked += 1,
                    Outcome::Failed => meta.failed += 1,
                }
            }
            JournalEvent::CodexBash(_) => meta.codex_callbacks += 1,
        }
    }
    buckets
        .into_iter()
        .map(|(mut meta, mut durations)| {
            durations.sort_unstable();
            let n = durations.len();
            if n > 0 {
                meta.duration_p50_ms = Some(durations[(50 * n).div_ceil(100) - 1]);
                meta.duration_p95_ms = Some(durations[(95 * n).div_ceil(100) - 1]);
            }
            meta
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daily_observations_split_at_utc_midnight_and_exclude_host_timings() {
        let day = 20_000;
        let today = day * UTC_DAY_MS;
        let make_cli = |t, duration_ms| {
            Event {
                timestamp_unix_ms: t,
                sleek_version: "test".into(),
                operation: Operation::ProjectInspect,
                outcome: Outcome::Succeeded,
                duration_ms,
            }
            .into()
        };
        let events = [
            make_cli(today - 1, 321),
            make_cli(today, 7),
            make_cli(today + 3, 1000),
            JournalEvent::CodexBash(CodexBashCompleted {
                timestamp_unix_ms: today,
                sleek_version: "test".into(),
            }),
        ];
        let buckets = summarize_daily(&events, today + 1);
        assert_eq!(buckets.len(), 7);
        assert_eq!(buckets[0].utc_day, day - 6);
        assert_eq!(buckets[5].duration_p95_ms, Some(321));
        assert_eq!((buckets[6].succeeded, buckets[6].codex_callbacks), (1, 1));
        assert_eq!(buckets[6].duration_p95_ms, Some(7));
        assert_eq!(buckets[4].duration_p95_ms, None);
    }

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

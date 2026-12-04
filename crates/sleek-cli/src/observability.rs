use serde_json::json;
use sleek_adapters::observability::{
    is_bash_completion, LocalJournal, Record, Snapshot, DEFAULT_RETENTION_DAYS,
};
use sleek_core::observability::{
    summarize, CodexBashCompleted, Event, JournalEvent, Operation, OperationStats, Outcome,
};
use std::io::Write;
use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub(super) fn enabled() -> bool {
    std::env::var_os("SLEEK_OBSERVABILITY").as_deref() != Some(std::ffi::OsStr::new("off"))
}

fn codex_enabled() -> bool {
    enabled()
        && std::env::var_os("SLEEK_CODEX_OBSERVATION").as_deref()
            == Some(std::ffi::OsStr::new("on"))
}

pub fn observe(args: &[String]) -> Result<(), String> {
    if !matches!(args, [source] if source == "codex-post-tool-use") {
        return Err("use sleek observe codex-post-tool-use".into());
    }
    if codex_enabled() && is_bash_completion(std::io::stdin().lock()) {
        // A hook is observational only. Read/write failures cannot block the host.
        if let Ok(home) = super::sleek_home() {
            let _ = journal(&home).append(JournalEvent::CodexBash(CodexBashCompleted {
                timestamp_unix_ms: now(),
                sleek_version: env!("CARGO_PKG_VERSION").into(),
            }));
        }
    }
    Ok(())
}

fn journal(home: &Path) -> LocalJournal {
    let retention_days = std::env::var("SLEEK_EVENTS_RETENTION_DAYS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(DEFAULT_RETENTION_DAYS);
    LocalJournal::new(home.to_owned(), retention_days)
}

pub fn measure<T, E>(
    home: &Path,
    operation: Operation,
    action: impl FnOnce() -> Result<T, E>,
    failed: impl FnOnce(&E) -> Outcome,
) -> Result<T, E> {
    if !enabled() {
        return action();
    }
    let start = Instant::now();
    let result = action();
    let event = Event {
        timestamp_unix_ms: now(),
        sleek_version: env!("CARGO_PKG_VERSION").into(),
        operation,
        outcome: result.as_ref().err().map_or(Outcome::Succeeded, failed),
        duration_ms: millis(start.elapsed().as_millis()),
    };
    if journal(home).append(event).is_err() {
        // A telemetry problem never changes command exit or JSON stdout.
        let _ = writeln!(
            std::io::stderr().lock(),
            "sleek: local observation could not be recorded"
        );
    }
    result
}

fn millis(value: u128) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

fn now() -> u64 {
    millis(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
}

pub fn run(command: &str, args: &[String]) -> Result<(), String> {
    let json_output = args.last().is_some_and(|arg| arg == "--json");
    let args = if json_output {
        &args[..args.len() - 1]
    } else {
        args
    };
    let limit = match (command, args) {
        ("stats", []) => None,
        ("events", []) => Some(50),
        ("events", [flag, limit]) if flag == "--limit" => Some(
            limit
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=1000).contains(n))
                .ok_or("events limit must be 1–1000")?,
        ),
        _ => return Err("use sleek events [--limit N] [--json] or sleek stats [--json]".into()),
    };
    let snapshot = read_snapshot()?;
    let malformed = snapshot.malformed_rows;
    if let Some(limit) = limit {
        let events = snapshot.events.into_iter().take(limit);
        if json_output {
            let records: Vec<_> = events.map(Record::from).collect();
            println!(
                "{}",
                json!({"recording_enabled":enabled(), "malformed_rows":malformed, "events":records})
            );
        } else {
            let mut any = false;
            for event in events {
                any = true;
                let JournalEvent::Cli(event) = event else {
                    println!(
                        "{}\ttool.completed\tcodex_hook\tshell",
                        event.timestamp_unix_ms()
                    );
                    continue;
                };
                let reason = match event.outcome {
                    Outcome::Blocked(reason) => reason.as_str(),
                    _ => "-",
                };
                println!(
                    "{}\t{}\t{}\t{}ms\t{}",
                    event.timestamp_unix_ms,
                    event.operation.as_str(),
                    event.outcome.as_str(),
                    event.duration_ms,
                    reason
                );
            }
            if !any {
                println!("no local observations");
            }
            if malformed > 0 {
                println!("skipped {malformed} malformed rows or segments");
            }
        }
    } else {
        let Summary {
            operations: stats,
            cli_total,
            codex_completions: completions,
        } = summary(&snapshot.events);
        if json_output {
            let operations: Vec<_> = stats
                .into_iter()
                .map(|op| {
                    json!({
                        "operation":op.operation.as_str(), "succeeded":op.succeeded,
                        "failed":op.failed, "blocked":op.blocked,
                        "duration_p50_ms":op.duration_p50_ms, "duration_p95_ms":op.duration_p95_ms
                    })
                })
                .collect();
            println!(
                "{}",
                json!({"recording_enabled":enabled(), "malformed_rows":malformed,
                "total":cli_total, "operations":operations,
                "host_observations":{"codex_bash_completions":completions}})
            );
        } else {
            for op in stats {
                let duration =
                    |ms: Option<u64>| ms.map_or_else(|| "-".into(), |ms| format!("{ms}ms"));
                println!(
                    "{}: {} succeeded, {} blocked, {} failed; p50 {}, p95 {}",
                    op.operation.as_str(),
                    op.succeeded,
                    op.blocked,
                    op.failed,
                    duration(op.duration_p50_ms),
                    duration(op.duration_p95_ms)
                );
            }
            println!("codex_hook: {completions} Bash completion callbacks observed (no exit status or duration)");
            if malformed > 0 {
                println!("skipped {malformed} malformed rows or segments");
            }
        }
    }
    Ok(())
}

pub(super) fn read_snapshot() -> Result<Snapshot, String> {
    let home = super::sleek_home()?;
    journal(&home)
        .snapshot(now())
        .map_err(|_| "could not read local observations".into())
}

pub(super) struct Summary {
    pub(super) operations: [OperationStats; 4],
    pub(super) cli_total: usize,
    pub(super) codex_completions: usize,
}

pub(super) fn summary(events: &[JournalEvent]) -> Summary {
    let cli_events: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            JournalEvent::Cli(event) => Some(event.clone()),
            JournalEvent::CodexBash(_) => None,
        })
        .collect();
    Summary {
        operations: summarize(&cli_events),
        cli_total: cli_events.len(),
        codex_completions: events.len() - cli_events.len(),
    }
}

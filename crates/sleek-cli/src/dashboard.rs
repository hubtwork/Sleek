//! Render local observations using static, typed aggregates.
mod server;
use crate::observability::{self, Summary};
use sleek_adapters::observability::Snapshot;
use sleek_core::observability::{
    summarize_daily, DailyObservation, JournalEvent, Operation, Outcome, UTC_DAY_MS,
};
use sleek_core::workspace::CloseBlocker;
use std::fmt::Write as _;
use std::io::Write as _;

const RECENT_LIMIT: usize = 50;
const LIVE_REFRESH: &str = r#"<meta http-equiv="refresh" content="5">"#;

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Offline,
    Auto,
    Paused,
}

impl View {
    fn links(self) -> &'static str {
        match self {
            Self::Offline => "",
            Self::Auto => r#"<p><a href="/paused">Pause auto-refresh</a></p>"#,
            Self::Paused => {
                r#"<p><a href="/paused">Refresh now</a> · <a href="/">Resume auto-refresh</a></p>"#
            }
        }
    }
}

fn unavailable(view: View) -> String {
    let (refresh, status, retry) = if view == View::Auto {
        (
            LIVE_REFRESH,
            "The live dashboard will retry every 5 seconds.",
            r#"<p><a href="/">Retry now</a></p>"#,
        )
    } else {
        ("", "Auto-refresh is paused.", "")
    };
    format!(
        r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8">{refresh}
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Sleek dashboard temporarily unavailable</title></head>
<body><main><h1>Local journal unavailable</h1>
<p role="status">{status}</p>
{retry}{}</main></body></html>"#,
        view.links()
    )
}

pub(super) fn run(args: &[String]) -> Result<(), String> {
    match args {
        [] => server::serve(true),
        [mode] if mode == "--no-browser" => server::serve(false),
        [mode] if mode == "--html" => write_html(),
        _ => Err("use sleek dashboard [--no-browser | --html]".into()),
    }
}

fn now_unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|value| u64::try_from(value.as_millis()).ok())
        .unwrap_or_default()
}

fn write_html() -> Result<(), String> {
    let snapshot = observability::read_snapshot()?;
    let html = render(
        &snapshot,
        observability::enabled(),
        View::Offline,
        now_unix_ms(),
    );
    std::io::stdout()
        .lock()
        .write_all(html.as_bytes())
        .map_err(|_| "could not write dashboard HTML".into())
}

fn render(snapshot: &Snapshot, recording: bool, view: View, time: u64) -> String {
    let Summary {
        operations,
        cli_total,
        codex_completions,
    } = observability::summary(&snapshot.events);
    let mut page = String::from(include_str!("dashboard/head.html"));
    if view == View::Auto {
        page = page.replace("</head>", &format!("{LIVE_REFRESH}\n</head>"));
    }
    page.push_str(match view {
        View::Auto => "<p>Live local view · Refreshes every 5 seconds. Generated ",
        View::Paused => "<p>Live local view · Auto-refresh is paused. Generated ",
        View::Offline => "<p>Offline, read-only snapshot. Generated ",
    });
    write!(page, "{} UTC.</p>{}</header>", utc(time), view.links()).unwrap();
    write!(page, r#"<section class="cards" aria-label="Overview">
        <article><span>Sleek operations</span><strong id="cli-total">{cli_total}</strong><small>Recorded CLI outcomes</small></article>
        <article><span>Codex Bash callbacks</span><strong id="codex-completions">{codex_completions}</strong><small>Received callbacks, not command success or coverage</small></article>
        </section>"#).unwrap();

    if !recording {
        page.push_str(r#"<p class="notice" role="status">Recording is off for this process. Historical records are shown.</p>"#);
    }
    if snapshot.malformed_rows > 0 {
        write!(page, r#"<p class="notice" role="status">Skipped {} unreadable or unsupported rows/segments. Totals may be incomplete.</p>"#, snapshot.malformed_rows).unwrap();
    }

    activity(&mut page, &snapshot.events, time);

    page.push_str(r#"<section class="panel" aria-labelledby="ops"><h2 id="ops">Command outcomes</h2>
        <p>p50 and p95 include every recorded outcome. These are Sleek command timings, not model timings.</p>
        <div class="scroll"><table><thead><tr><th scope="col">Operation</th><th scope="col">Success</th><th scope="col">Blocked</th><th scope="col">Failed</th><th scope="col">p50</th><th scope="col">p95</th></tr></thead><tbody>"#);
    for op in operations {
        // Use integer input in the DOM; there is no reason, path, version, or raw event payload here.
        write!(page, r#"<tr><th scope="row">{}<div class="bar" aria-hidden="true">{}</div></th><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
            operation_label(op.operation), bar(op.succeeded, op.blocked, op.failed),
            op.succeeded, op.blocked, op.failed, millis(op.duration_p50_ms), millis(op.duration_p95_ms)).unwrap();
    }
    page.push_str("</tbody></table></div></section>");

    page.push_str(r#"<section class="panel" aria-labelledby="recent"><h2 id="recent">Recent observations</h2><p>Newest first, up to 50. Times are UTC.</p>"#);
    if snapshot.events.is_empty() {
        page.push_str("<p>No records in the current retention window.</p>");
    } else {
        page.push_str(r#"<div class="scroll"><table><thead><tr><th scope="col">Observed at</th><th scope="col">Event</th><th scope="col">Outcome</th><th scope="col">Duration</th></tr></thead><tbody>"#);
        for event in snapshot.events.iter().take(RECENT_LIMIT) {
            let (label, state, tone, detail, duration) = match event {
                JournalEvent::Cli(event) => {
                    let (state, tone, detail) = match event.outcome {
                        Outcome::Succeeded => ("Success", "ok", None),
                        Outcome::Blocked(reason) => {
                            ("Blocked", "blocked", Some(blocker_label(reason)))
                        }
                        Outcome::Failed => ("Failed", "failed", None),
                    };
                    (
                        operation_label(event.operation),
                        state,
                        tone,
                        detail,
                        Some(event.duration_ms),
                    )
                }
                JournalEvent::CodexBash(_) => {
                    ("Codex Bash callback", "Received", "observed", None, None)
                }
            };
            write!(page, "<tr><td>{}</td><th scope=\"row\">{label}</th><td><span class=\"badge {tone}\">{state}</span>",
                utc(event.timestamp_unix_ms())).unwrap();
            if let Some(detail) = detail {
                write!(page, r#"<small class="outcome-detail">{detail}</small>"#).unwrap();
            }
            write!(page, "</td><td>{}</td></tr>", millis(duration)).unwrap();
        }
        page.push_str("</tbody></table></div>");
    }
    page.push_str(if view != View::Offline {
        "</section><footer>Read-only. Stop Sleek in the terminal to close the viewer.</footer></main></body></html>\n"
    } else {
        "</section><footer>Generated from one local snapshot. Regenerate the file to include new records.</footer></main></body></html>\n"
    });
    page
}

fn blocker_label(reason: CloseBlocker) -> &'static str {
    match reason {
        CloseBlocker::MissingWorktree => "Worktree missing",
        CloseBlocker::UnsafeWorktree => "Unsafe worktree state",
        CloseBlocker::InsideWorktree => "Command run inside worktree",
        CloseBlocker::LockedWorktree => "Worktree locked",
        CloseBlocker::ActiveGitOperation => "Git operation in progress",
        CloseBlocker::TrackedChanges => "Uncommitted tracked changes",
        CloseBlocker::UnsupportedIndex => "Unsupported Git index",
        CloseBlocker::LocalFiles => "Untracked or ignored files",
        CloseBlocker::UnsharedCommits => "Unshared task commits",
    }
}

fn activity(page: &mut String, events: &[JournalEvent], now: u64) {
    let series = summarize_daily(events, now);
    let cli_max = series
        .iter()
        .map(|day| day.succeeded + day.blocked + day.failed)
        .max()
        .unwrap_or(1)
        .max(1);
    let codex_max = series
        .iter()
        .map(|day| day.codex_callbacks)
        .max()
        .unwrap_or(1)
        .max(1);
    page.push_str(r#"<section class="panel" aria-labelledby="trend"><h2 id="trend">Activity over time</h2>
        <p>Last 7 UTC calendar days, including the partial day in progress. Zeros mean no retained records in that bucket. CLI and callback charts have separate scales.</p>"#);
    chart(page, &series, cli_max, false);
    chart(page, &series, codex_max, true);
    page.push_str(r#"<div class="scroll"><table><thead><tr><th scope="col">Date (UTC)</th><th scope="col">CLI success</th><th scope="col">CLI blocked</th><th scope="col">CLI failed</th><th scope="col">CLI p50</th><th scope="col">CLI p95</th><th scope="col">Codex callbacks</th></tr></thead><tbody>"#);
    for day in series {
        let datetime = utc(day.utc_day * UTC_DAY_MS);
        let date = datetime.split(' ').next().unwrap_or("—");
        let partial = if day.utc_day == now / UTC_DAY_MS {
            " <small>(partial)</small>"
        } else {
            ""
        };
        let cli_fill = (day.succeeded + day.blocked + day.failed) * 100 / cli_max;
        let codex_fill = day.codex_callbacks * 100 / codex_max;
        write!(page, r#"<tr data-utc-date="{date}"><th scope="row">{date}{partial}<div class="bar" aria-hidden="true" style="width:{cli_fill}%">{}</div></th><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}<div class="bar codex" aria-hidden="true" style="width:{codex_fill}%"></div></td></tr>"#,
            bar(day.succeeded, day.blocked, day.failed), day.succeeded, day.blocked,
            day.failed, millis(day.duration_p50_ms), millis(day.duration_p95_ms), day.codex_callbacks).unwrap();
    }
    page.push_str("</tbody></table></div></section>");
}

/// The adjacent table is the accessible equivalent; the charts use fixed
/// labels and integer geometry only.
fn chart(page: &mut String, series: &[DailyObservation], scale: usize, codex: bool) {
    let (title, legend) = if codex {
        (
            "Codex Bash callbacks",
            r#"<span class="badge observed">Received</span>"#,
        )
    } else {
        (
            "Sleek CLI outcomes",
            r#"<span class="badge ok">Success</span> <span class="badge blocked">Blocked</span> <span class="badge failed">Failed</span>"#,
        )
    };
    write!(page, r#"<div class="chart" aria-hidden="true"><div class="chart-label"><b>{title}</b> {legend} <small>0 to {scale}</small></div><div class="chart-cols">"#).unwrap();
    for day in series {
        let datetime = utc(day.utc_day * UTC_DAY_MS);
        let label = datetime.get(5..10).unwrap_or("—");
        let total = if codex {
            day.codex_callbacks
        } else {
            day.succeeded + day.blocked + day.failed
        };
        let height = total * 100 / scale;
        let stack = if codex {
            r#"<i class="observed" style="flex:1"></i>"#.to_owned()
        } else {
            bar(day.succeeded, day.blocked, day.failed)
        };
        write!(page, r#"<div class="chart-col"><div class="chart-track"><div class="chart-stack" style="height:{height}%">{stack}</div></div><small>{label}</small></div>"#).unwrap();
    }
    page.push_str("</div></div>");
}

fn operation_label(op: Operation) -> &'static str {
    match op {
        Operation::ProjectInspect => "Inspect project",
        Operation::WorkspaceOpen => "Open workspace",
        Operation::WorkspaceClosePreview => "Preview close",
        Operation::WorkspaceClose => "Close workspace",
    }
}

fn millis(value: Option<u64>) -> String {
    value.map_or_else(|| "—".into(), |ms| format!("{ms} ms"))
}

fn bar(ok: usize, blocked: usize, failed: usize) -> String {
    format!("<i class=\"ok\" style=\"flex:{ok}\"></i><i class=\"blocked\" style=\"flex:{blocked}\"></i><i class=\"failed\" style=\"flex:{failed}\"></i>")
}

// Civil date from days since Unix epoch. Keep the dependency-free display
// separate from journal bucketing and cap the year in the rendered UI.
fn utc(ms: u64) -> String {
    let seconds = ms / 1000;
    let z = seconds / 86_400 + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let start = 365 * yoe + yoe / 4 - yoe / 100;
    let doy = doe - start;
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    if year > 9999 {
        return "—".into();
    }
    let day = doy - (153 * mp + 2) / 5 + 1;
    let (h, m, s) = (seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    format!("{year:04}-{month:02}-{day:02} {h:02}:{m:02}:{s:02}")
}

#[cfg(test)]
mod tests {
    use super::utc;

    #[test]
    fn formats_utc_at_day_and_leap_year_boundaries() {
        assert_eq!(utc(0), "1970-01-01 00:00:00");
        assert_eq!(utc(86_399_999), "1970-01-01 23:59:59");
        assert_eq!(utc(1_709_164_800_000), "2024-02-29 00:00:00");
        assert_eq!(utc(u64::MAX), "—");
    }
}

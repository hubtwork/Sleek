//! Render a read-only snapshot for an offline browser. No stored text enters the HTML.
use crate::observability::{self, Summary};
use sleek_adapters::observability::Snapshot;
use sleek_core::observability::{JournalEvent, Operation, Outcome};
use std::fmt::Write as _;
use std::io::Write as _;

const RECENT_LIMIT: usize = 50;

pub(super) fn run() -> Result<(), String> {
    let snapshot = observability::read_snapshot()?;
    let html = render(&snapshot, observability::enabled());
    std::io::stdout()
        .lock()
        .write_all(html.as_bytes())
        .map_err(|_| "could not write dashboard HTML".into())
}

fn render(snapshot: &Snapshot, recording: bool) -> String {
    let Summary {
        operations,
        cli_total,
        codex_completions,
    } = observability::summary(&snapshot.events);
    let mut page = String::from(include_str!("dashboard/head.html"));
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
            let (label, state, tone, duration) = match event {
                JournalEvent::Cli(event) => {
                    let (state, tone) = match event.outcome {
                        Outcome::Succeeded => ("Success", "ok"),
                        Outcome::Blocked(_) => ("Blocked", "blocked"),
                        Outcome::Failed => ("Failed", "failed"),
                    };
                    (
                        operation_label(event.operation),
                        state,
                        tone,
                        Some(event.duration_ms),
                    )
                }
                JournalEvent::CodexBash(_) => ("Codex Bash callback", "Received", "observed", None),
            };
            write!(page, "<tr><td>{}</td><th scope=\"row\">{label}</th><td><span class=\"badge {tone}\">{state}</span></td><td>{}</td></tr>",
                utc(event.timestamp_unix_ms()), millis(duration)).unwrap();
        }
        page.push_str("</tbody></table></div>");
    }
    page.push_str("</section><footer>Generated from one local snapshot. Regenerate the file to include new records.</footer></main></body></html>\n");
    page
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

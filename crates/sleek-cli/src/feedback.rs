//! Explicit feedback commands. The dashboard and hooks never write this inbox.

use serde_json::json;
use sleek_adapters::feedback::{Inbox, SCHEMA_VERSION};
use sleek_core::feedback::{Category, CorrectionPreview, CorrectionTemplate, Id};
use std::time::{SystemTime, UNIX_EPOCH};

const USAGE: &str = "use sleek feedback add --kind <category>, list [--kind <category>] [--json], remove <id>, or preview <id> --template <accepted-decision-v1|stale-e2e-v1> [--json]";

pub(super) fn run(args: &[String]) -> Result<(), String> {
    match args {
        [command, flag, value] if command == "add" && flag == "--kind" => {
            let category = parse_category(value)?;
            if !super::observability::enabled() {
                return Err("feedback was not saved: SLEEK_OBSERVABILITY=off".into());
            }
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| "feedback was not saved: system clock precedes Unix epoch")?;
            let minute_ms = (now.as_secs() / 60).saturating_mul(60_000);
            let id = inbox()?
                .add(category, minute_ms)
                .map_err(|err| format!("feedback was not saved: {err}"))?;
            println!("saved {} {}", id.as_str(), category.as_str());
        }
        [command, rest @ ..] if command == "list" => {
            let (rest, json_output) = match rest.split_last() {
                Some((flag, tail)) if flag == "--json" => (tail, true),
                _ => (rest, false),
            };
            let filter = match rest {
                [] => None,
                [flag, kind] if flag == "--kind" => Some(parse_category(kind)?),
                _ => return Err(USAGE.into()),
            };
            let snapshot = inbox()?
                .snapshot()
                .map_err(|err| format!("could not list feedback: {err}"))?;
            let entries: Vec<_> = snapshot
                .entries
                .into_iter()
                .filter(|entry| filter.map_or(true, |category| entry.category == category))
                .collect();
            if json_output {
                let records: Vec<_> = entries
                    .into_iter()
                    .map(|entry| {
                        json!({
                            "id": entry.id.as_str(), "kind": entry.category.as_str(),
                            "timestamp_unix_ms": entry.timestamp_unix_ms
                        })
                    })
                    .collect();
                println!(
                    "{}",
                    json!({"schema_version": SCHEMA_VERSION, "skipped": snapshot.skipped, "entries": records})
                );
            } else {
                if entries.is_empty() {
                    println!("no matching local feedback");
                }
                for entry in entries {
                    println!(
                        "{}\t{}\t{}",
                        entry.id.as_str(),
                        entry.timestamp_unix_ms,
                        entry.category.as_str()
                    );
                }
                if snapshot.skipped != 0 {
                    eprintln!(
                        "sleek: skipped {} unreadable or unsupported feedback entries",
                        snapshot.skipped
                    );
                }
            }
        }
        [command, id, flag, template, rest @ ..]
            if command == "preview" && flag == "--template" =>
        {
            let json_output = match rest {
                [] => false,
                [flag] if flag == "--json" => true,
                _ => return Err(USAGE.into()),
            };
            preview(id, template, json_output)?;
        }
        [command, id] if command == "remove" => {
            let id: Id = id.parse()?;
            if !inbox()?
                .remove(&id)
                .map_err(|err| format!("could not remove feedback: {err}"))?
            {
                return Err("feedback entry not found".into());
            }
            println!("removed {}", id.as_str());
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn preview(id: &str, template: &str, json_output: bool) -> Result<(), String> {
    let id: Id = id.parse()?;
    let template: CorrectionTemplate = template.parse()?;
    let entry = inbox()?
        .find(id)
        .map_err(|err| format!("could not read selected feedback: {err}"))?
        .ok_or("feedback entry not found")?;
    let candidate = template.preview(&entry)?;
    let review_ref = candidate.review_ref();
    if json_output {
        println!(
            "{}",
            json!({
                "feedback_id": candidate.feedback_id(), "kind": candidate.category(),
                "template": candidate.template, "scope": CorrectionPreview::SCOPE,
                "review_ref": review_ref,
                "verification": "not_verified", "active": false,
                "rule": candidate.rule, "replay_cases": candidate.replay_cases
            })
        );
    } else {
        println!(
            "Personal candidate: {} (not verified, inactive)",
            candidate.template
        );
        println!(
            "Feedback: {} ({})",
            candidate.feedback_id(),
            candidate.category()
        );
        println!("Review reference (not approval): {review_ref}");
        println!("Proposed rule: {}", candidate.rule);
        println!("Before activation, check:");
        for case in candidate.replay_cases {
            println!("- {case}");
        }
    }
    Ok(())
}

fn inbox() -> Result<Inbox, String> {
    super::sleek_home().map(Inbox::new)
}

fn parse_category(input: &str) -> Result<Category, String> {
    input
        .parse()
        .map_err(|_| format!("choose a feedback category: {}", Category::OPTIONS))
}

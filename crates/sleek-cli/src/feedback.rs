//! Explicit feedback commands. The dashboard and hooks never write this inbox.

use serde_json::json;
use sleek_adapters::feedback::{Inbox, SCHEMA_VERSION};
use sleek_core::feedback::{Category, Entry, Id};
use std::time::{SystemTime, UNIX_EPOCH};

const USAGE: &str = "use sleek feedback add --kind <category>, sleek feedback list [--kind <category>] [--json], or sleek feedback remove <id>";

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
            let entry = Entry::new(
                category,
                u64::try_from(now.as_millis()).unwrap_or(u64::MAX),
                now.as_nanos(),
            );
            inbox()?
                .add(&entry)
                .map_err(|err| format!("feedback was not saved: {err}"))?;
            println!("saved {} {}", entry.id.as_str(), category.as_str());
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

fn inbox() -> Result<Inbox, String> {
    super::sleek_home().map(Inbox::new)
}

fn parse_category(input: &str) -> Result<Category, String> {
    input
        .parse()
        .map_err(|_| format!("choose a feedback category: {}", Category::OPTIONS))
}

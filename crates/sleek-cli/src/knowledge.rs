use serde_json::json;
use sleek_core::{knowledge::Submission, workspace::Id};
use std::io::{self, Read};

use sleek_adapters::workspace::LocalLedger;
use sleek_core::knowledge::Change;

pub(super) fn run(args: &[String]) -> Result<(), String> {
    let home = super::sleek_home()?;
    let service = super::workspace::service(&home);
    let store = LocalLedger(home);
    let Some((_, parts)) = args.split_last().filter(|(flag, _)| *flag == "--json") else {
        return Err("knowledge requires --json".into());
    };
    let mut warn = false;
    let mut result = match parts {
        [action, project, commit] if action == "preview" => {
            let id = Id::parse(project)?;
            let input = submission()?;
            warn = input.requires_decision_support();
            let view = service.preview_knowledge(&id, commit, input)?;
            json!({"project":project,"commit":commit,"authority":"none","preview":view})
        }
        [action, project, commit] if action == "list" => {
            let view = service.list_knowledge(&store, &Id::parse(project)?, commit)?;
            json!({"project":project,"commit":commit,"authority":"none","ledger":view})
        }
        [action, project, commit, path, opt, expected]
            if action == "reframe" && opt == "--expect" =>
        {
            let generation = expected.parse().map_err(|_| "expected ledger generation")?;
            let view = service.reframe_knowledge(
                &store,
                &Id::parse(project)?,
                commit,
                path,
                generation,
            )?;
            json!({"project":project,"commit":commit,"authority":"none","ledger":view})
        }
        [action, project, key, opt, expected, rest @ ..] if opt == "--expect" => {
            let id = Id::parse(project)?;
            let candidate = Id::parse(key)?;
            let generation = expected.parse().map_err(|_| "expected ledger generation")?;
            let change = match (action.as_str(), rest) {
                ("create", []) => Change::Create(submission()?),
                ("update", []) => Change::Update(submission()?),
                ("update", [flag, pin]) if flag == "--expect-frame" => {
                    Change::Update(submission()?.expect_frame(pin)?)
                }
                ("delete", []) => Change::Delete,
                _ => return Err("see sleek --help for knowledge commands".into()),
            };
            warn = matches!(
                &change,
                Change::Create(s) | Change::Update(s) if s.requires_decision_support()
            );
            let receipt = service.change_knowledge(&store, &id, &candidate, generation, change)?;
            json!({"project":project,"id":key,"action":action,"authority":"none","receipt":receipt})
        }
        _ => return Err("see sleek --help for knowledge commands".into()),
    };
    if warn {
        result["compatibility_warning"] = json!({
            "code": "decision_source_requires_compatible_cli",
            "scope": "project_ledger",
            "message": concat!(
                "While any decision source is saved, older clients cannot read or modify ",
                "this entire project ledger. Before downgrading, use a compatible CLI to ",
                "back up and explicitly remove only decision entries."
            )
        });
    }
    println!("{result}");
    Ok(())
}

fn submission() -> Result<Submission, String> {
    let mut bytes = vec![];
    io::stdin()
        .take(65537)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 65536 {
        return Err("snapshot exceeds 64 KiB".into());
    }
    let input: Submission = serde_json::from_slice(&bytes)
        .map_err(|e| format!("invalid candidate snapshot at {}:{}", e.line(), e.column()))?;
    Ok(input)
}

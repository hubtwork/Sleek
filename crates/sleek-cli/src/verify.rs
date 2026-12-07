use serde_json::json;
use sleek_core::workspace::{Id, Verification, UNCHANGED_TEXT_CHECK};

pub(super) fn run(args: &[String]) -> Result<(), String> {
    let json_output = args.last().is_some_and(|arg| arg == "--json");
    let args = if json_output {
        &args[..args.len() - 1]
    } else {
        args
    };
    let [kind, project, task, reference, target, path] = args else {
        return Err("use verify unchanged PROJECT TASK REFERENCE COMMIT PATH [--json]".into());
    };
    if kind != "unchanged" {
        return Err("only the unchanged check is supported".into());
    }
    let service = super::workspace::service(&super::sleek_home()?);
    let result = service.verify_unchanged(
        &Id::parse(project)?,
        &Id::parse(task)?,
        reference,
        target,
        path,
    )?;
    let (outcome, detail) = match &result {
        Verification::Passed => ("passed", None),
        Verification::Failed => ("failed", Some("committed text differs")),
        Verification::NotVerified(reason) => ("not_verified", Some(reason.as_str())),
    };
    if json_output {
        println!(
            "{}",
            json!({
                "check": UNCHANGED_TEXT_CHECK,
                "scope": "task_commit",
                "project": project,
                "task": task,
                "commit": target,
                "reference_commit": reference,
                "path": path,
                "outcome": outcome,
                "detail": detail
            })
        );
    } else {
        println!(
            "{UNCHANGED_TEXT_CHECK}: {outcome} for {project}/{task} at {target}; path {path:?}, reference {reference} (committed text only)"
        );
    }
    if matches!(result, Verification::Passed) {
        Ok(())
    } else {
        Err(detail.unwrap_or("verification did not pass").into())
    }
}

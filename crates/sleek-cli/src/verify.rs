use serde_json::json;
use sleek_core::workspace::{Id, SpecLine, Verification, UNCHANGED_TEXT_CHECK};

pub(super) fn run(args: &[String]) -> Result<(), String> {
    if args.first().is_some_and(|kind| kind == "handoff") {
        return match args {
            [_, project, task, flag] if flag == "--json" => handoff(project, task, None),
            [_, project, task, opt, commit, path, line, flag]
                if opt == "--spec" && flag == "--json" =>
            {
                let line = line.parse().map_err(|_| "expected a one-based spec line")?;
                handoff(project, task, Some(SpecLine { commit, path, line }))
            }
            _ => Err("use verify handoff PROJECT TASK --spec COMMIT PATH LINE --json".into()),
        };
    }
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
        return Err("use verify unchanged or verify handoff".into());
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

fn handoff(project: &str, task: &str, spec: Option<SpecLine<'_>>) -> Result<(), String> {
    use sleek_core::workspace::{HostReport, ReportStatus};
    use std::io::Read;

    #[derive(serde::Deserialize, serde::Serialize)]
    #[serde(deny_unknown_fields)]
    struct Report {
        project: String,
        task: String,
        commit: String,
        criterion: String,
        check: String,
        outcome: String,
        evidence: Option<String>,
    }
    let mut input = Vec::new();
    std::io::stdin()
        .lock()
        .take(8193)
        .read_to_end(&mut input)
        .map_err(|_| "cannot read host report")?;
    if input.len() > 8192 {
        return Err("host report exceeds 8192 bytes".into());
    }
    let report: Report =
        serde_json::from_slice(&input).map_err(|_| "expected one JSON host report on stdin")?;
    let service = super::workspace::service(&super::sleek_home()?);
    let result = service.review_report(
        &Id::parse(project)?,
        &Id::parse(task)?,
        HostReport {
            project: &report.project,
            task: &report.task,
            commit: &report.commit,
            criterion: &report.criterion,
            check: &report.check,
            outcome: &report.outcome,
            evidence: report.evidence.as_deref(),
        },
        spec.as_ref(),
    )?;
    let status = match result.status {
        ReportStatus::ReportedPass => "reported_pass",
        ReportStatus::ReportedFailure => "reported_failure",
        ReportStatus::NotVerified => "not_verified",
        ReportStatus::Stale => "stale",
    };
    println!(
        "{}",
        json!({
            "independent_verification":"not_performed",
            "host_report":report,"task_head":result.head,"status":status,"authority":"none",
            "spec":spec.map(|s| json!({"commit":s.commit,"path":s.path,"line":s.line})),
            "spec_status":result.spec_status,"evidence_authenticity":"unverified"
        })
    );
    if matches!(result.status, ReportStatus::ReportedPass) {
        Ok(())
    } else {
        Err(format!("host evidence: {status}"))
    }
}

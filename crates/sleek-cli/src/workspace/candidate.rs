use super::{display_text, RequestError};
use serde_json::{json, Value};
use sleek_core::workspace::{Candidate, CandidateError, CandidatePreview, Id};
use std::io::Read;

impl From<CandidateError> for RequestError {
    fn from(error: CandidateError) -> Self {
        let (code, message) = match error {
            CandidateError::InvalidRange => return super::invalid_range(),
            CandidateError::Invalid => ("invalid_candidate", "use one to sixteen intact JSON previews and a nonempty single-line finding and query up to 1024 bytes each"),
            CandidateError::Scope => ("invalid_scope", "all candidates must belong to the requested project"),
            CandidateError::Unavailable => ("unverifiable_source", "check the registered project, inspected commits, tracked path and complete line range"),
            CandidateError::Changed => ("stale_source", "the cited lines changed at the requested commit"),
        };
        Self {
            code,
            ..RequestError::from(message)
        }
    }
}

pub(super) fn render(p: &CandidatePreview) -> (Value, String) {
    let c = &p.candidate;
    let project = c.project.as_str();
    let value = json!({"status":"candidate","authority":"none","project":project,
        "commit":c.commit,"path":c.path,"start":c.start,"end":c.end,
        "finding":c.finding,"text":p.text,"reference":p.reference});
    let human = format!(
        "Candidate (unapproved, unsaved) {project} {} {}:{}-{}\n{}\n{}",
        c.commit,
        display_text(&c.path, false),
        c.start,
        c.end,
        display_text(&c.finding, false),
        display_text(&p.text, true)
    );
    (value, human)
}

pub(super) fn input() -> Result<Vec<CandidatePreview>, CandidateError> {
    const MAX: usize = 8 * 1024 * 1024;
    let mut input = String::new();
    std::io::stdin()
        .take((MAX + 1) as u64)
        .read_to_string(&mut input)
        .map_err(|_| CandidateError::Invalid)?;
    if input.len() > MAX || input.lines().count() > 16 {
        return Err(CandidateError::Invalid);
    }
    input.lines().map(parse_preview).collect()
}

fn parse_preview(line: &str) -> Result<CandidatePreview, CandidateError> {
    let mut fields: serde_json::Map<String, Value> =
        serde_json::from_str(line).map_err(|_| CandidateError::Invalid)?;
    let mut number = |key: &str| {
        fields
            .remove(key)
            .and_then(|v| v.as_u64())
            .and_then(|n| usize::try_from(n).ok())
            .ok_or(CandidateError::Invalid)
    };
    let start = number("start")?;
    let end = number("end")?;
    let mut field = |key: &str| match fields.remove(key) {
        Some(Value::String(value)) => Ok(value),
        _ => Err(CandidateError::Invalid),
    };
    if field("status")? != "candidate" || field("authority")? != "none" {
        return Err(CandidateError::Invalid);
    }
    let preview = CandidatePreview {
        candidate: Candidate {
            project: Id::parse(&field("project")?).map_err(|_| CandidateError::Scope)?,
            commit: field("commit")?,
            path: field("path")?,
            start,
            end,
            finding: field("finding")?,
        },
        reference: field("reference")?,
        text: field("text")?,
    };
    if !fields.is_empty() {
        return Err(CandidateError::Invalid);
    }
    Ok(preview)
}

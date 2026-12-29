//! Rebuild a review view from an explicit snapshot. No candidate carries approval.
mod ledger;
use crate::workspace::{Id, ProjectRead, ProjectRegistry, Workspace, WorkspaceGit};
pub use ledger::{Change, Ledger, LedgerStore, LedgerView, Receipt};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Submission {
    project: String,
    frame_path: String,
    frame_commit: String,
    candidates: Vec<Candidate>,
}

#[derive(Deserialize, Serialize, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
struct Classification {
    kind: String,
    relation: String,
    scope: String,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
struct Candidate {
    id: String,
    revision: String,
    concept: String,
    target: String,
    class: Classification,
    claim: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    task: Option<String>,
    source: Source,
    state: State,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "snake_case")]
enum State {
    Unreviewed,
    Withdrawn,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Source {
    Git { commit: String, path: String },
    External { reference: String, version: String },
}

impl Source {
    fn check_git_reference(&self) -> Result<(), String> {
        if let Self::Git { commit, path } = self {
            crate::workspace::check_commit(commit)?;
            crate::workspace::check_path(path)?;
        }
        Ok(())
    }
}

#[derive(Serialize)]
pub struct Preview {
    frame_commit: String,
    frame_path: String,
    by_concept: BTreeMap<String, Vec<String>>,
    review: Vec<Review>,
    withdrawn: Vec<String>,
}

#[derive(Serialize)]
struct Review {
    candidate: Candidate,
    classification: &'static str,
    evidence: Evidence,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Evidence {
    NotChecked,
    Matched,
    Changed,
    Unavailable,
    UnverifiedExternal,
}

fn required(fields: &[&str]) -> Result<(), String> {
    if fields
        .iter()
        .any(|s| s.trim().is_empty() || s.trim() != *s || s.chars().any(char::is_control))
    {
        return Err("expected nonempty single-line fields without outer whitespace".into());
    }
    Ok(())
}

impl<R: ProjectRegistry, G: WorkspaceGit + ProjectRead> Workspace<R, G> {
    pub fn preview_knowledge(
        &self,
        project: &Id,
        at: &str,
        input: Submission,
    ) -> Result<Preview, String> {
        if input.project != project.as_str() || input.candidates.len() > 32 {
            return Err("expected the selected project and at most 32 candidates".into());
        }
        let frame = self.read(project, at, &input.frame_path)?;
        if input.frame_commit != at
            && self.read(project, &input.frame_commit, &input.frame_path)? != frame
        {
            return Err("classification frame changed; review before resubmitting".into());
        }
        let rules: Vec<Classification> =
            serde_json::from_str(&frame).map_err(|_| "invalid project classification frame")?;
        let mut ids = BTreeSet::new();
        let mut view = Preview {
            frame_commit: input.frame_commit,
            frame_path: input.frame_path,
            by_concept: BTreeMap::new(),
            review: vec![],
            withdrawn: vec![],
        };
        for c in input.candidates {
            required(&[
                &c.id,
                &c.revision,
                &c.concept,
                &c.target,
                &c.class.kind,
                &c.class.relation,
                &c.class.scope,
                &c.claim,
            ])?;
            if let Some(task) = &c.task {
                Id::parse(task)?;
            }
            if !ids.insert(c.id.clone()) {
                return Err("multiple candidates with the same id; select one revision".into());
            }
            if matches!(c.state, State::Withdrawn) {
                view.withdrawn.push(c.id);
                continue;
            }
            let evidence = match &c.source {
                Source::External { reference, version } => {
                    required(&[reference, version])?;
                    Evidence::UnverifiedExternal
                }
                Source::Git { commit, path } => {
                    c.source.check_git_reference()?;
                    required(&[commit, path])?;
                    match self.read(project, commit, path) {
                        Err(_) => Evidence::Unavailable,
                        Ok(_) if commit == at => Evidence::Matched,
                        Ok(original) => match self.read(project, at, path) {
                            Ok(now) if now == original => Evidence::Matched,
                            Ok(_) => Evidence::Changed,
                            Err(_) => Evidence::Unavailable,
                        },
                    }
                }
            };
            let classified = rules.contains(&c.class);
            if classified && matches!(evidence, Evidence::Matched) {
                view.by_concept
                    .entry(c.concept.clone())
                    .or_default()
                    .push(c.id.clone());
            }
            view.review.push(Review {
                candidate: c,
                classification: if classified {
                    "in_frame"
                } else {
                    "needs_classification"
                },
                evidence,
            });
        }
        Ok(view)
    }
}

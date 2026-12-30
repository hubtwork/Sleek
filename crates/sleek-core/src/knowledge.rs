//! Rebuild a review view from an explicit snapshot. No candidate carries approval.
mod ledger;
use crate::workspace::{
    Id, ProjectRead, ProjectRegistry, SnapshotReadError, Workspace, WorkspaceGit,
};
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

impl Submission {
    pub fn expect_frame(self, pin: &str) -> Result<Self, String> {
        crate::workspace::check_commit(pin)?;
        if self.frame_commit != pin {
            return Err(
                "frame_commit differs from --expect-frame; review and preview again".into(),
            );
        }
        Ok(self)
    }

    pub fn requires_decision_support(&self) -> bool {
        self.candidates.iter().any(|c| {
            matches!(c.state, State::Unreviewed) && matches!(c.source, Source::Decision { .. })
        })
    }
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

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Source {
    Git { commit: String, path: String },
    Decision { commit: String, decision: String },
    External { reference: String, version: String },
}

impl Source {
    fn check_git_reference(&self) -> Result<(), String> {
        match self {
            Self::Git { commit, path } => {
                crate::workspace::check_commit(commit)?;
                crate::workspace::check_path(path)?;
            }
            Self::Decision { commit, decision } => {
                crate::workspace::check_commit(commit)?;
                Id::parse(decision)?;
            }
            Self::External { .. } => {}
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

fn compare_source<T: PartialEq>(
    commit: &str,
    at: &str,
    read: impl Fn(&str) -> Result<T, SnapshotReadError>,
) -> Result<Evidence, String> {
    let original = match read(commit) {
        Ok(value) => value,
        Err(SnapshotReadError::Other(e)) => return Err(e),
        Err(_) => return Ok(Evidence::Unavailable),
    };
    if commit == at {
        return Ok(Evidence::Matched);
    }
    match read(at) {
        Ok(now) if now == original => Ok(Evidence::Matched),
        Ok(_) => Ok(Evidence::Changed),
        Err(SnapshotReadError::DocumentUnavailable(_)) => Ok(Evidence::Unavailable),
        Err(e) => Err(e.into()),
    }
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

enum Frame {
    Ready(Vec<Classification>),
    Hold(&'static str),
}

impl<R: ProjectRegistry, G: WorkspaceGit + ProjectRead> Workspace<R, G> {
    pub fn preview_knowledge(
        &self,
        project: &Id,
        at: &str,
        input: Submission,
    ) -> Result<Preview, String> {
        let rules = self.submission_rules(project, at, &input)?;
        self.classify(project, at, input, &rules)
    }

    fn submission_rules(
        &self,
        project: &Id,
        at: &str,
        input: &Submission,
    ) -> Result<Vec<Classification>, String> {
        if input.project != project.as_str() || input.candidates.len() > 32 {
            return Err("expected the selected project and at most 32 candidates".into());
        }
        match self.frame(project, at, input)? {
            Frame::Ready(rules) => Ok(rules),
            Frame::Hold(reason) => Err(format!(
                "{reason}: review the classification frame before resubmitting"
            )),
        }
    }

    fn frame(&self, project: &Id, at: &str, input: &Submission) -> Result<Frame, String> {
        let frame = match self.read_snapshot(project, at, &input.frame_path) {
            Ok(body) => body,
            Err(SnapshotReadError::DocumentUnavailable(_)) => {
                return Ok(Frame::Hold("frame_unavailable"))
            }
            Err(error) => return Err(error.into()),
        };
        if input.frame_commit != at {
            match self.read_snapshot(project, &input.frame_commit, &input.frame_path) {
                Ok(original) if original == frame => {}
                Ok(_) => return Ok(Frame::Hold("frame_review_required")),
                Err(SnapshotReadError::DocumentUnavailable(_)) => {
                    return Ok(Frame::Hold("original_frame_unavailable"))
                }
                Err(SnapshotReadError::SnapshotUnavailable(_)) => {
                    return Ok(Frame::Hold("original_snapshot_unavailable"))
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(match serde_json::from_str(&frame) {
            Ok(rules) => Frame::Ready(rules),
            Err(_) => Frame::Hold("invalid_frame"),
        })
    }

    fn classify(
        &self,
        project: &Id,
        at: &str,
        input: Submission,
        rules: &[Classification],
    ) -> Result<Preview, String> {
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
            Id::parse(&c.id)?;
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
                    compare_source(commit, at, |pin| self.read_snapshot(project, pin, path))?
                }
                Source::Decision { commit, decision } => {
                    let key = Id::parse(decision)?;
                    crate::workspace::check_commit(commit)?;
                    compare_source(commit, at, |pin| {
                        self.accepted_decision(project, pin, &key)
                            .map(|doc| (doc.path, doc.text))
                    })?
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

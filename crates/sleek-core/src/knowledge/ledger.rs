use super::*;
use crate::workspace::Project;

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Ledger {
    generation: u64,
    entries: BTreeMap<String, Submission>,
}

impl Ledger {
    pub fn generation(&self) -> u64 {
        self.generation
    }
}

pub trait LedgerStore {
    fn load(&self, project: &Project) -> Result<Ledger, String>;
    /// Compare the persisted generation under the writer lock before replacement.
    fn replace(&self, project: &Project, expected: u64, next: &Ledger) -> Result<(), String>;
}

pub enum Change {
    Create(Submission),
    Update(Submission),
    Delete,
}

#[derive(Serialize)]
pub struct Receipt {
    generation: u64,
    review: Option<Entry>,
}

#[derive(Serialize)]
pub struct LedgerView {
    generation: u64,
    by_concept: BTreeMap<String, Vec<String>>,
    review: Vec<Entry>,
}

#[derive(Serialize)]
struct Entry {
    frame_commit: String,
    frame_path: String,
    #[serde(flatten)]
    review: Review,
}

impl<R: ProjectRegistry, G: WorkspaceGit + ProjectRead> Workspace<R, G> {
    pub fn change_knowledge(
        &self,
        store: &impl LedgerStore,
        id: &Id,
        key: &Id,
        expected: u64,
        change: Change,
    ) -> Result<Receipt, String> {
        let project = self.registered(id)?;
        let mut ledger = store.load(&project)?;
        if ledger.generation != expected {
            return Err("ledger changed; list before retrying".into());
        }
        let exists = ledger.entries.contains_key(key.as_str());
        match (&change, exists) {
            (Change::Create(_), true) => return Err("candidate already exists".into()),
            (Change::Update(_) | Change::Delete, false) => return Err("missing candidate".into()),
            _ => {}
        }
        let review = match change {
            Change::Delete => {
                ledger.entries.remove(key.as_str());
                None
            }
            Change::Create(input) | Change::Update(input) => {
                let [candidate] = input.candidates.as_slice() else {
                    return Err("submit exactly one candidate".into());
                };
                if candidate.id != key.as_str() || !matches!(candidate.state, State::Unreviewed) {
                    return Err("expected the selected unreviewed candidate".into());
                }
                if let Some(entry) = ledger.entries.values().next() {
                    if entry.frame_path != input.frame_path {
                        return Err("different project frame path".into());
                    }
                }
                let saved = ledger.entries.get(key.as_str());
                let previous = saved.and_then(|entry| entry.candidates.first());
                if previous.is_some_and(|c| c.revision == candidate.revision) {
                    return Err("supply a new candidate revision".into());
                }
                if let Some(Source::Decision { decision, .. }) = previous.map(|c| &c.source) {
                    if !matches!(&candidate.source, Source::Decision { decision: next, .. } if next == decision)
                    {
                        return Err(
                            "keep the named decision on update or create a separate proposal"
                                .into(),
                        );
                    }
                }
                let rules = self.submission_rules(id, &input.frame_commit, &input)?;
                let preview = self.classify(id, &input.frame_commit, input.clone(), &rules)?;
                let review = preview
                    .review
                    .into_iter()
                    .next()
                    .ok_or("expected a candidate")?;
                match (exists, &review.evidence) {
                    (true, Evidence::Changed) => {
                        return Err(
                            "source changed at the supplied frame commit; review before updating"
                                .into(),
                        );
                    }
                    (true, Evidence::Unavailable) => {
                        return Err("Git source unavailable; check the pin and path or create a separate proposal".into());
                    }
                    _ => {}
                }
                if let Some(entry) = saved.filter(|_| !rules.contains(&candidate.class)) {
                    let same_class = previous.is_some_and(|c| c.class == candidate.class);
                    let same_frame = entry.frame_commit == input.frame_commit
                        || matches!(self.frame(id, &input.frame_commit, entry)?, Frame::Ready(_));
                    if !same_class || !same_frame {
                        return Err(
                            "classification outside frame; correct it or create a separate proposal"
                                .into(),
                        );
                    }
                }
                ledger.entries.insert(key.as_str().into(), input);
                Some(Entry {
                    frame_commit: preview.frame_commit,
                    frame_path: preview.frame_path,
                    review,
                })
            }
        };
        ledger.generation = expected
            .checked_add(1)
            .ok_or("ledger generation exhausted")?;
        store.replace(&project, expected, &ledger)?;
        Ok(Receipt {
            generation: ledger.generation,
            review,
        })
    }

    pub fn list_knowledge(
        &self,
        store: &impl LedgerStore,
        id: &Id,
        at: &str,
    ) -> Result<LedgerView, String> {
        let project = self.registered(id)?;
        self.require_snapshot(&project, at)?;
        let ledger = store.load(&project)?;
        self.ledger_view(id, at, &ledger)
    }

    pub fn reframe_knowledge(
        &self,
        store: &impl LedgerStore,
        id: &Id,
        at: &str,
        path: &str,
        expected: u64,
    ) -> Result<LedgerView, String> {
        let project = self.registered(id)?;
        let mut ledger = store.load(&project)?;
        if ledger.generation != expected {
            return Err("ledger changed; list before retrying".into());
        }
        if ledger.entries.is_empty() {
            return Err("no candidates to reclassify".into());
        }
        for entry in ledger.entries.values_mut() {
            entry.frame_commit = at.to_owned();
            entry.frame_path = path.to_owned();
        }
        ledger.generation = expected
            .checked_add(1)
            .ok_or("ledger generation exhausted")?;
        let view = self.ledger_view(id, at, &ledger)?;
        if let Some(held) = view
            .review
            .iter()
            .find(|e| matches!(e.review.evidence, Evidence::NotChecked))
        {
            return Err(format!("cannot reclassify: {}", held.review.classification));
        }
        store.replace(&project, expected, &ledger)?;
        Ok(view)
    }

    fn ledger_view(&self, id: &Id, at: &str, ledger: &Ledger) -> Result<LedgerView, String> {
        let mut view = LedgerView {
            generation: ledger.generation,
            by_concept: BTreeMap::new(),
            review: vec![],
        };
        for (key, input) in &ledger.entries {
            let [candidate] = input.candidates.as_slice() else {
                return Err("invalid saved candidate".into());
            };
            if input.project != id.as_str()
                || candidate.id != *key
                || !matches!(candidate.state, State::Unreviewed)
            {
                return Err("invalid saved candidate scope".into());
            }
            let review = match self.frame(id, at, input)? {
                Frame::Ready(_) if candidate.source.check_git_reference().is_err() => Review {
                    candidate: candidate.clone(),
                    classification: "invalid_source",
                    evidence: Evidence::NotChecked,
                },
                Frame::Ready(rules) => {
                    let mut preview = self.classify(id, at, input.clone(), &rules)?;
                    for (concept, ids) in preview.by_concept {
                        view.by_concept.entry(concept).or_default().extend(ids);
                    }
                    preview.review.pop().ok_or("expected a saved candidate")?
                }
                Frame::Hold(reason) => Review {
                    candidate: candidate.clone(),
                    classification: reason,
                    evidence: Evidence::NotChecked,
                },
            };
            view.review.push(Entry {
                frame_path: input.frame_path.clone(),
                frame_commit: input.frame_commit.clone(),
                review,
            });
        }
        Ok(view)
    }
}

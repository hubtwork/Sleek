use super::*;
use crate::workspace::Project;

#[derive(Default, Deserialize, Serialize)]
#[serde(try_from = "Stored")]
pub struct Ledger {
    generation: u64,
    entries: BTreeMap<String, Submission>,
    last_change: Changes,
}

type Changes = BTreeMap<String, Option<Stamp>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    generation: u64,
    #[serde(deserialize_with = "unique_map")]
    entries: BTreeMap<String, Submission>,
    #[serde(default, deserialize_with = "read_changes")]
    last_change: Option<Changes>,
}

fn unique_map<'de, D: serde::Deserializer<'de>, V: Deserialize<'de>>(
    d: D,
) -> Result<BTreeMap<String, V>, D::Error> {
    struct Map<V>(std::marker::PhantomData<V>);
    impl<'de, V: Deserialize<'de>> serde::de::Visitor<'de> for Map<V> {
        type Value = BTreeMap<String, V>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("unique candidate keys")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut input: A,
        ) -> Result<Self::Value, A::Error> {
            let mut values = BTreeMap::new();
            while let Some((k, v)) = input.next_entry()? {
                if values.insert(k, v).is_some() {
                    return Err(serde::de::Error::custom("duplicate candidate key"));
                }
            }
            Ok(values)
        }
    }
    d.deserialize_map(Map(std::marker::PhantomData))
}

// Only an absent map denotes a legacy file. Explicit null is not a migration request.
fn read_changes<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Changes>, D::Error> {
    unique_map(d).map(Some)
}

impl TryFrom<Stored> for Ledger {
    type Error = &'static str;
    fn try_from(saved: Stored) -> Result<Self, Self::Error> {
        let Stored {
            generation,
            entries,
            last_change,
        } = saved;
        if generation < entries.len() as u64 || entries.iter().any(|(key,entry)| {
            !matches!(entry.candidates.as_slice(), [c] if c.id == *key && matches!(c.state, State::Unreviewed))
        }) {
            return Err("invalid candidate entries");
        }
        let last_change =
            last_change.unwrap_or_else(|| entries.keys().map(|k| (k.clone(), None)).collect());
        let mut generations = BTreeMap::new();
        if !entries.keys().eq(last_change.keys())
            || last_change.values().flatten().any(|s| {
                let reframe_time =
                    matches!(s.action, Action::Reframe).then_some(s.observed_unix_ms);
                !s.valid(generation)
                    || generations
                        .insert(s.generation, reframe_time)
                        .is_some_and(|prior| prior.is_none() || prior != reframe_time)
            })
        {
            return Err("invalid candidate metadata");
        }
        Ok(Self {
            generation,
            entries,
            last_change,
        })
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
enum Field {
    Revision,
    Concept,
    Target,
    Class,
    Claim,
    Task,
    Source,
    FrameCommit,
    FramePath,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Create,
    Update,
    Reframe,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stamp {
    generation: u64,
    observed_unix_ms: std::num::NonZeroU64,
    action: Action,
    fields: Vec<Field>,
}

impl Stamp {
    fn valid(&self, generation: u64) -> bool {
        use Field::*;
        let fields = &self.fields;
        (1..=generation).contains(&self.generation)
            && fields.iter().collect::<BTreeSet<_>>().len() == fields.len()
            && match self.action {
                Action::Create => fields.is_empty(),
                Action::Update => {
                    self.generation > 1
                        && fields.contains(&Revision)
                        && !fields.contains(&FramePath)
                }
                Action::Reframe => {
                    self.generation > 1
                        && !fields.is_empty()
                        && fields.iter().all(|f| matches!(f, FramePath | FrameCommit))
                }
            }
    }
}

fn observed() -> Result<std::num::NonZeroU64, String> {
    let ms: u64 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis()
        .try_into()
        .map_err(|_| "clock overflow")?;
    std::num::NonZeroU64::new(ms).ok_or_else(|| "invalid clock".into())
}

fn frame_fields(old: &Submission, pin: &str, path: &str) -> Vec<Field> {
    let mut fields = vec![];
    if old.frame_commit != pin {
        fields.push(Field::FrameCommit);
    }
    if old.frame_path != path {
        fields.push(Field::FramePath);
    }
    fields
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
    last_change: Option<Stamp>,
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
        ledger.generation = expected
            .checked_add(1)
            .ok_or("ledger generation exhausted")?;
        let review = match change {
            Change::Delete => {
                ledger.entries.remove(key.as_str());
                ledger.last_change.remove(key.as_str());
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
                    (true, Evidence::UnverifiedExternal)
                        if matches!(previous.map(|c| &c.source), Some(Source::Git { .. })) =>
                    {
                        return Err("keep the Git citation or create a separate proposal for unverified external evidence".into());
                    }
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
                let (action, fields) = match (saved, previous) {
                    (None, None) => (Action::Create, vec![]),
                    (Some(old), Some(c)) => {
                        let mut fields = frame_fields(old, &input.frame_commit, &input.frame_path);
                        fields.push(Field::Revision);
                        for (changed, field) in [
                            (c.concept != candidate.concept, Field::Concept),
                            (c.target != candidate.target, Field::Target),
                            (c.class != candidate.class, Field::Class),
                            (c.claim != candidate.claim, Field::Claim),
                            (c.task != candidate.task, Field::Task),
                            (c.source != candidate.source, Field::Source),
                        ] {
                            if changed {
                                fields.push(field);
                            }
                        }
                        (Action::Update, fields)
                    }
                    _ => return Err("invalid saved candidate".into()),
                };
                let stamp = Stamp {
                    generation: ledger.generation,
                    observed_unix_ms: observed()?,
                    action,
                    fields,
                };
                ledger
                    .last_change
                    .insert(key.as_str().into(), Some(stamp.clone()));
                ledger.entries.insert(key.as_str().into(), input);
                Some(Entry {
                    last_change: Some(stamp),
                    frame_commit: preview.frame_commit,
                    frame_path: preview.frame_path,
                    review,
                })
            }
        };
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
        let changed = ledger
            .entries
            .values()
            .any(|entry| entry.frame_commit != at || entry.frame_path != path);
        if changed {
            ledger.generation = expected
                .checked_add(1)
                .ok_or("ledger generation exhausted")?;
            let now = observed()?;
            for (key, entry) in &mut ledger.entries {
                let fields = frame_fields(entry, at, path);
                if !fields.is_empty() {
                    ledger.last_change.insert(
                        key.clone(),
                        Some(Stamp {
                            generation: ledger.generation,
                            observed_unix_ms: now,
                            action: Action::Reframe,
                            fields,
                        }),
                    );
                }
                entry.frame_commit = at.to_owned();
                entry.frame_path = path.to_owned();
            }
        }
        let view = self.ledger_view(id, at, &ledger)?;
        if let Some(held) = view
            .review
            .iter()
            .find(|e| matches!(e.review.evidence, Evidence::NotChecked))
        {
            return Err(format!("cannot reclassify: {}", held.review.classification));
        }
        if changed {
            store.replace(&project, expected, &ledger)?;
        }
        Ok(view)
    }

    fn ledger_view(&self, id: &Id, at: &str, ledger: &Ledger) -> Result<LedgerView, String> {
        let mut view = LedgerView {
            generation: ledger.generation,
            by_concept: BTreeMap::new(),
            review: vec![],
        };
        // Keep at most one parsed frame per view. Evidence is still checked per candidate.
        let mut previous = None;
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
            let reference = (&input.frame_commit, &input.frame_path);
            let frame = match previous {
                Some((prior, frame)) if prior == reference => frame,
                _ => self.frame(id, at, input)?,
            };
            let review = match &frame {
                Frame::Ready(_) if candidate.source.check_git_reference().is_err() => Review {
                    candidate: candidate.clone(),
                    classification: "invalid_source",
                    evidence: Evidence::NotChecked,
                },
                Frame::Ready(rules) => {
                    let mut preview = self.classify(id, at, input.clone(), rules)?;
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
            previous = Some((reference, frame));
            view.review.push(Entry {
                last_change: ledger.last_change[key].clone(),
                frame_path: input.frame_path.clone(),
                frame_commit: input.frame_commit.clone(),
                review,
            });
        }
        Ok(view)
    }
}

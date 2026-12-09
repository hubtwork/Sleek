use super::{Category, Entry, Id};
use sha2::{Digest, Sha256};
use std::str::FromStr;

pub enum CorrectionTemplate {
    StaleE2e,
    AcceptedDecision,
}

impl FromStr for CorrectionTemplate {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "stale-e2e-v1" => Ok(Self::StaleE2e),
            "accepted-decision-v1" => Ok(Self::AcceptedDecision),
            _ => Err("unknown correction template; choose accepted-decision-v1 or stale-e2e-v1"),
        }
    }
}

pub struct CorrectionPreview {
    feedback_id: Id,
    category: Category,
    pub template: &'static str,
    pub rule: &'static str,
    pub replay_cases: [&'static str; 3],
}

impl CorrectionPreview {
    pub const SCOPE: &'static str = "personal";

    pub fn feedback_id(&self) -> &str {
        self.feedback_id.as_str()
    }

    pub fn category(&self) -> &str {
        self.category.as_str()
    }

    /// Identifies reviewed material only, not the current policy or an approval.
    pub fn review_ref(&self) -> String {
        let mut digest = Sha256::new();
        digest.update(b"sleek.feedback.review.v1\0");
        for field in [
            self.feedback_id(),
            self.category(),
            Self::SCOPE,
            self.template,
            self.rule,
        ]
        .into_iter()
        .chain(self.replay_cases)
        {
            digest.update((field.len() as u64).to_be_bytes());
            digest.update(field.as_bytes());
        }
        format!("review-v1:{:x}", digest.finalize())
    }
}

impl CorrectionTemplate {
    pub fn preview(self, entry: &Entry) -> Result<CorrectionPreview, &'static str> {
        match self {
            Self::StaleE2e if entry.category == Category::VerificationGap => Ok(CorrectionPreview {
                feedback_id: entry.id.clone(),
                category: entry.category,
                template: "stale-e2e-v1",
                rule: "Report verification only for the exact commit tested by the approved check. If the commit or check changed, mark the result unverified and rerun.",
                replay_cases: [
                    "A pass recorded for an earlier commit must not verify the current commit.",
                    "A pass from a different checker must not verify the current commit.",
                    "A fresh pass from the approved checker on the exact commit can verify it.",
                ],
            }),
            Self::AcceptedDecision if entry.category == Category::ContextMissing => {
                Ok(CorrectionPreview {
                    feedback_id: entry.id.clone(),
                    category: entry.category,
                    template: "accepted-decision-v1",
                    rule: "Before acting, resolve the accepted decision at the intended baseline commit. If Sleek asks to refresh the baseline, inspect once and retry. For an explicit commit, retry the same commit and stop if it is still unavailable. Only use a new pin when the task asks for the latest baseline. If the accepted decision is missing, ask instead of substituting a draft or local edit.",
                    replay_cases: [
                        "Use the accepted decision at the requested commit even when a newer draft or local edit exists.",
                        "After refreshing once, report an explicit commit that is still unavailable; do not retry indefinitely or substitute the new baseline.",
                        "Stop and ask when the requested commit has no accepted decision.",
                    ],
                })
            }
            Self::StaleE2e => Err("stale-e2e-v1 requires verification_gap feedback"),
            Self::AcceptedDecision => Err("accepted-decision-v1 requires context_missing feedback"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_reviewed_rule_or_any_case_changes_the_review_reference() {
        let entry = Entry {
            id: Id::from_bytes([0; 16]),
            timestamp_unix_ms: 0,
            category: Category::VerificationGap,
        };
        let mut preview = CorrectionTemplate::StaleE2e.preview(&entry).unwrap();
        let reference = preview.review_ref();
        preview.rule = "A different instruction";
        assert_ne!(preview.review_ref(), reference);
        preview = CorrectionTemplate::StaleE2e.preview(&entry).unwrap();
        preview.replay_cases.swap(0, 1);
        assert_ne!(preview.review_ref(), reference);
    }
}

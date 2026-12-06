use super::{Category, Entry};
use std::str::FromStr;

pub enum CorrectionTemplate {
    StaleE2e,
}

impl FromStr for CorrectionTemplate {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "stale-e2e-v1" => Ok(Self::StaleE2e),
            _ => Err("unknown correction template; choose stale-e2e-v1"),
        }
    }
}

pub struct CorrectionPreview {
    pub template: &'static str,
    pub rule: &'static str,
    pub replay_cases: [&'static str; 3],
}

impl CorrectionTemplate {
    pub fn preview(self, entry: &Entry) -> Result<CorrectionPreview, &'static str> {
        match self {
            Self::StaleE2e if entry.category == Category::VerificationGap => Ok(CorrectionPreview {
                template: "stale-e2e-v1",
                rule: "Report verification only for the exact commit tested by the approved check. If the commit or check changed, mark the result unverified and rerun.",
                replay_cases: [
                    "A pass recorded for an earlier commit must not verify the current commit.",
                    "A pass from a different checker must not verify the current commit.",
                    "A fresh pass from the approved checker on the exact commit can verify it.",
                ],
            }),
            Self::StaleE2e => Err("stale-e2e-v1 requires verification_gap feedback"),
        }
    }
}

use super::inspection::{check_commit, check_literal};
use super::{Id, LineRange, ProjectRead, ProjectRegistry, Workspace, WorkspaceGit};
use sha2::{Digest, Sha256};

pub struct Candidate {
    pub project: Id,
    pub commit: String,
    pub path: String,
    pub start: usize,
    pub end: usize,
    pub finding: String,
}

pub struct CandidatePreview {
    pub candidate: Candidate,
    pub text: String,
    pub reference: String,
}

pub enum CandidateError {
    Invalid,
    InvalidRange,
    Scope,
    Unavailable,
    Changed,
}

impl<R: ProjectRegistry, G: WorkspaceGit + ProjectRead> Workspace<R, G> {
    fn evidence(&self, candidate: &Candidate, commit: &str) -> Result<String, CandidateError> {
        let range = LineRange::new(candidate.start, candidate.end)
            .map_err(|_| CandidateError::InvalidRange)?;
        let result = self
            .read_lines(&candidate.project, commit, &candidate.path, range)
            .map_err(|_| CandidateError::Unavailable)?;
        if result.actual != Some((candidate.start, candidate.end)) {
            return Err(CandidateError::Unavailable);
        }
        Ok(result.text)
    }

    pub fn preview_candidate(
        &self,
        candidate: Candidate,
    ) -> Result<CandidatePreview, CandidateError> {
        if candidate.finding.trim().is_empty()
            || candidate.finding.len() > 1024
            || candidate.finding.chars().any(char::is_control)
        {
            return Err(CandidateError::Invalid);
        }
        let text = self.evidence(&candidate, &candidate.commit)?;
        let mut digest = Sha256::new();
        for field in [
            "sleek-candidate-v1",
            candidate.project.as_str(),
            &candidate.commit,
            &candidate.path,
            &candidate.start.to_string(),
            &candidate.end.to_string(),
            &candidate.finding,
            &text,
        ] {
            digest.update((field.len() as u64).to_be_bytes());
            digest.update(field.as_bytes());
        }
        Ok(CandidatePreview {
            candidate,
            text,
            reference: format!("{:x}", digest.finalize()),
        })
    }

    pub fn lookup_candidates(
        &self,
        project: &Id,
        commit: &str,
        literal: &str,
        previews: Vec<CandidatePreview>,
    ) -> Result<Vec<CandidatePreview>, CandidateError> {
        check_commit(commit).map_err(|_| CandidateError::Unavailable)?;
        check_literal(literal).map_err(|_| CandidateError::Invalid)?;
        if previews.is_empty() || previews.len() > 16 {
            return Err(CandidateError::Invalid);
        }
        if previews.iter().any(|p| &p.candidate.project != project) {
            return Err(CandidateError::Scope);
        }
        let mut matches: Vec<CandidatePreview> = Vec::new();
        for supplied in previews {
            let preview = self.preview_candidate(supplied.candidate)?;
            if preview.reference != supplied.reference || preview.text != supplied.text {
                return Err(CandidateError::Invalid);
            }
            if preview.candidate.commit != commit
                && self.evidence(&preview.candidate, commit)? != preview.text
            {
                return Err(CandidateError::Changed);
            }
            if (preview.candidate.finding.contains(literal) || preview.text.contains(literal))
                && !matches.iter().any(|p| p.reference == preview.reference)
            {
                matches.push(preview);
            }
        }
        Ok(matches)
    }
}

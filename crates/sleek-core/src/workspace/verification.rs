use super::inspection::{check_commit, check_path};
use super::{task_branch, Id, Project, ProjectRead, ProjectRegistry, Workspace, WorkspaceGit};

pub const UNCHANGED_TEXT_CHECK: &str = "unchanged-text-v1";

pub enum Verification {
    Passed,
    Failed,
    NotVerified(String),
}

pub struct HostReport<'a> {
    pub project: &'a str,
    pub task: &'a str,
    pub commit: &'a str,
    pub criterion: &'a str,
    pub check: &'a str,
    pub outcome: &'a str,
    pub evidence: Option<&'a str>,
}

pub struct SpecLine<'a> {
    pub commit: &'a str,
    pub path: &'a str,
    pub line: usize,
}

pub struct Handoff {
    pub spec_status: &'static str,
    pub head: Option<String>,
    pub status: ReportStatus,
}

pub enum ReportStatus {
    ReportedPass,
    ReportedFailure,
    NotVerified,
    Stale,
}

impl<R: ProjectRegistry, G: WorkspaceGit + ProjectRead + TaskSnapshotRead> Workspace<R, G> {
    /// Match a host assertion to the managed tip without executing or authenticating it.
    pub fn review_report(
        &self,
        project: &Id,
        task: &Id,
        report: HostReport<'_>,
        spec: Option<&SpecLine<'_>>,
    ) -> Result<Handoff, String> {
        if report.project != project.as_str() || report.task != task.as_str() {
            return Err("report belongs to another project or task".into());
        }
        check_commit(report.commit).map_err(|_| "report requires a full task commit")?;
        let valid = |s: &str| !s.trim().is_empty() && !s.chars().any(char::is_control);
        if !valid(report.criterion) || !valid(report.check) {
            return Err("provide a single-line criterion and check".into());
        }
        let status = match report.outcome {
            "passed" | "failed" if !report.evidence.is_some_and(valid) => ReportStatus::NotVerified,
            "passed" => ReportStatus::ReportedPass,
            "failed" => ReportStatus::ReportedFailure,
            "not_verified" => ReportStatus::NotVerified,
            _ => return Err("expected passed, failed or not_verified".into()),
        };
        let branch = task_branch(task);
        let head = self
            .list(Some(project))?
            .into_iter()
            .find(|item| {
                item.task == *task && !item.prunable && item.branch.as_ref() == Some(&branch)
            })
            .and_then(|item| item.head);
        let spec_status = match spec {
            None => "missing",
            Some(_) if head.as_deref() != Some(report.commit) => "not_checked",
            Some(spec) => self.compare_criterion(project, &branch, &report, spec),
        };
        let status = match head.as_deref() {
            None => ReportStatus::NotVerified,
            Some(tip) if tip != report.commit => ReportStatus::Stale,
            Some(_) if spec_status == "matched" => status,
            Some(_) => ReportStatus::NotVerified,
        };
        Ok(Handoff {
            head,
            status,
            spec_status,
        })
    }

    fn compare_criterion(
        &self,
        project: &Id,
        branch: &str,
        report: &HostReport<'_>,
        spec: &SpecLine<'_>,
    ) -> &'static str {
        let Ok(range) = super::LineRange::new(spec.line, spec.line) else {
            return "invalid_line";
        };
        let Ok(source) = self.read_lines(project, spec.commit, spec.path, range) else {
            return "source_unavailable";
        };
        if source.actual.is_none() {
            return "source_unavailable";
        }
        if source.text.lines().next() != Some(report.criterion) {
            return "criterion_mismatch";
        }
        let Ok(registered) = self.registered(project) else {
            return "task_unavailable";
        };
        match self
            .git
            .read_task_tip(&registered, branch, report.commit, spec.path)
        {
            Ok(body) if body.lines().nth(spec.line - 1) == Some(report.criterion) => "matched",
            Ok(_) => "task_line_changed",
            Err(_) => "task_unavailable",
        }
    }
}

pub trait TaskSnapshotRead {
    /// Read a tracked text file from the exact tip of the named managed branch.
    fn read_task_tip(
        &self,
        project: &Project,
        branch: &str,
        commit: &str,
        path: &str,
    ) -> Result<String, String>;
}

impl<R: ProjectRegistry, G: WorkspaceGit + ProjectRead + TaskSnapshotRead> Workspace<R, G> {
    pub fn verify_unchanged(
        &self,
        project: &Id,
        task: &Id,
        reference: &str,
        target: &str,
        path: &str,
    ) -> Result<Verification, String> {
        check_commit(reference)?;
        check_commit(target).map_err(|_| "use the full commit hash of the managed task tip")?;
        check_path(path)?;
        let project = match self.registered(project) {
            Ok(project) => project,
            Err(error) => return Ok(Verification::NotVerified(error)),
        };
        let reference = match self.git.read(&project, reference, path) {
            Ok(text) => text,
            Err(error) => {
                return Ok(Verification::NotVerified(format!(
                    "reference: {}",
                    String::from(error)
                )))
            }
        };
        let resolved = self
            .git
            .read_task_tip(&project, &task_branch(task), target, path);
        Ok(match resolved {
            Ok(text) if text == reference => Verification::Passed,
            Ok(_) => Verification::Failed,
            Err(error) => Verification::NotVerified(format!("target: {error}")),
        })
    }
}

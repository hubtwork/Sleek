mod candidate;
use serde_json::{json, Value};
use sleek_adapters::workspace::{GitWorktrees, TomlRegistry};
use sleek_adapters::GhRepository;
use sleek_core::observability::{Operation, Outcome};
use sleek_core::workspace::{
    Candidate, CandidateError, CloseBlocker, CloseError, CloseMode, GitHubTarget, HistoryPolicy,
    Id, InspectionMode, LineRange, Project, SnapshotReadError, Source, Title, Workspace,
};
use std::path::Path;

const SKILL: &str = include_str!("../skills/workspace/SKILL.md");

struct RequestError {
    code: &'static str,
    message: String,
    close_blocker: Option<CloseBlocker>,
    next: Option<&'static str>,
}

impl From<String> for RequestError {
    fn from(message: String) -> Self {
        Self {
            code: "workspace_request_failed",
            message,
            close_blocker: None,
            next: None,
        }
    }
}

impl From<&str> for RequestError {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

impl From<CloseError> for RequestError {
    fn from(error: CloseError) -> Self {
        Self {
            code: "workspace_request_failed",
            close_blocker: error.blocker(),
            next: None,
            message: error.into_message(),
        }
    }
}

impl From<SnapshotReadError> for RequestError {
    fn from(error: SnapshotReadError) -> Self {
        let next = match &error {
            SnapshotReadError::SnapshotUnavailable(_) => Some("inspect_project"),
            SnapshotReadError::DocumentUnavailable(_) => Some("confirm_decision"),
            SnapshotReadError::Other(_) => None,
        };
        Self {
            code: "workspace_request_failed",
            message: error.into(),
            close_blocker: None,
            next,
        }
    }
}

pub fn run(command: &str, args: &[String]) -> Result<(), String> {
    if command == "workspace" && matches!(args, [one] if one == "skill") {
        print!("{SKILL}");
        return Ok(());
    }
    let json_output = args.last().is_some_and(|arg| arg == "--json");
    let args = if json_output {
        &args[..args.len() - 1]
    } else {
        args
    };
    match execute(command, args) {
        Ok((value, human)) => {
            let index_pending = value["status"] == "committed_index_pending";
            if json_output {
                println!("{value}");
            } else {
                println!("{human}");
            }
            if index_pending {
                Err(
                    "commit exists; verify the Git index before continuing instead of retrying"
                        .into(),
                )
            } else {
                Ok(())
            }
        }
        Err(error) if json_output => {
            let mut body = json!({"code": error.code, "message": error.message});
            if let Some(blocker) = error.close_blocker {
                body["decision"] = json!(match blocker {
                    CloseBlocker::UnsharedCommits => "approval_required",
                    _ => "blocked",
                });
                body["reason"] = json!(blocker.as_str());
            }
            if let Some(next) = error.next {
                body["next"] = json!(next);
            }
            println!("{}", json!({"error": body}));
            Err("workspace request failed (see JSON result)".into())
        }
        Err(error) => Err(error.message),
    }
}

pub(super) fn service(home: &Path) -> Workspace<TomlRegistry, GitWorktrees> {
    Workspace::new(
        TomlRegistry::new(home.to_path_buf()),
        GitWorktrees::new(home.to_path_buf()),
        home.join("sandbox").join("worktrees"),
    )
}

fn invalid_range() -> RequestError {
    RequestError {
        code: "invalid_line_range",
        ..RequestError::from("use --lines START-END with positive inclusive decimal bounds")
    }
}

fn line_bounds(value: &str) -> Result<(usize, usize), RequestError> {
    let (start, end) = value.split_once('-').ok_or_else(invalid_range)?;
    let number = |s: &str| {
        if !s.bytes().all(|b| b.is_ascii_digit()) {
            return Err(invalid_range());
        }
        s.parse::<usize>().map_err(|_| invalid_range())
    };
    Ok((number(start)?, number(end)?))
}

fn execute(command: &str, args: &[String]) -> Result<(Value, String), RequestError> {
    let home = super::sleek_home()?;
    if home.to_str().is_none() {
        return Err("Sleek Home path must be UTF-8 for workspace JSON".into());
    }
    let service = service(&home);
    match (command, args) {
        ("doctor", [flag, project, task]) if flag == "--workspace" => {
            let paths = service.inspect_git_paths(&Id::parse(project)?, &Id::parse(task)?)?;
            let guidance = "If writes are blocked, review the finish plan and request approval for that one finish-apply action in your host. These paths are not a grant.";
            Ok((
                json!({
                    "project": project, "task": task,
                    "checkout": paths.checkout, "task_git_dir": paths.task_git_dir,
                    "shared_git_dir": paths.shared_git_dir, "index": paths.index,
                    "task_ref": paths.task_ref, "commit_permission": "not_verified",
                    "next": "review_finish_plan"
                }),
                format!(
                    "Checkout: {}\nTask Git metadata: {}\nShared Git storage: {}\nTask index: {}\nTask ref: {}\nCommit permission: not verified. {guidance}",
                    paths.checkout.display(), paths.task_git_dir.display(),
                    paths.shared_git_dir.display(), paths.index.display(), paths.task_ref
                ),
            ))
        }
        ("project", [action]) if action == "list" => {
            let projects = service.projects()?;
            let value = projects
                .iter()
                .map(|p| {
                    let mut row = json!({"id": p.id().as_str(), "description": p.description()});
                    if let Some(target) = p.github_target() {
                        row["github"] =
                            json!({"host": target.hostname(), "repo": target.repository()});
                    }
                    row
                })
                .collect::<Vec<_>>();
            let human = if projects.is_empty() {
                "no registered projects".into()
            } else {
                projects
                    .iter()
                    .map(|p| format!("{}\t{}", p.id().as_str(), p.description()))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            Ok((json!({"projects": value}), human))
        }
        ("project", [action, id, desc, description, kind, location, rest @ ..])
            if action == "add" && desc == "--description" =>
        {
            let (source, extra) = match (kind.as_str(), rest) {
                ("--local", [flag, branch, extra @ ..]) if flag == "--branch" => (
                    Source::Local {
                        path: location.into(),
                        branch: branch.clone(),
                    },
                    extra,
                ),
                ("--remote", extra) => (
                    Source::Remote {
                        url: location.clone(),
                    },
                    extra,
                ),
                _ => return Err("use --local PATH --branch BRANCH or --remote URL".into()),
            };
            let github = match extra {
                [] => None,
                [flag1, host, flag2, repo]
                    if flag1 == "--github-host" && flag2 == "--github-repo" =>
                {
                    Some(GitHubTarget::parse(host, repo)?)
                }
                [flag1, repo, flag2, host]
                    if flag1 == "--github-repo" && flag2 == "--github-host" =>
                {
                    Some(GitHubTarget::parse(host, repo)?)
                }
                _ => {
                    return Err(
                        "declare --github-host HOST and --github-repo OWNER/REPO together".into(),
                    )
                }
            };
            let project =
                Project::new(Id::parse(id)?, description.clone(), source)?.with_github(github);
            service.register(&project)?;
            Ok((json!({"id": id}), format!("registered {id}")))
        }
        ("project", [action, project, rest @ ..]) if action == "inspect" => {
            let mode = match rest {
                [] => InspectionMode::SnapshotOnly,
                [flag] if flag == "--refresh" => InspectionMode::RefreshWorkspaceBaseline,
                _ => return Err("use project inspect PROJECT [--refresh] [--json]".into()),
            };
            let id = Id::parse(project)?;
            let snapshot = super::observability::measure(
                &home,
                Operation::ProjectInspect,
                || service.inspect(&id, mode),
                |_| Outcome::Failed,
            )?;
            let mut value = json!({
                "project":project, "commit":snapshot.commit, "baseline":snapshot.baseline
            });
            let mut human = format!("{project}\t{}\t{}", snapshot.commit, snapshot.baseline);
            if mode == InspectionMode::RefreshWorkspaceBaseline {
                value["workspace_baseline_updated"] = json!(true);
                human.push_str("\nWorkspace baseline updated; no worktree changed.");
            }
            Ok((value, human))
        }
        ("project", [action, project, commit, path, lines, range, flag, finding])
            if action == "preview" && lines == "--lines" && flag == "--finding" =>
        {
            let (start, end) = line_bounds(range)?;
            let preview = service.preview_candidate(Candidate {
                project: Id::parse(project).map_err(|_| CandidateError::Scope)?,
                commit: commit.clone(),
                path: path.clone(),
                start,
                end,
                finding: finding.clone(),
            })?;
            Ok(candidate::render(&preview))
        }
        ("project", [action, project, commit, literal, flag])
            if action == "lookup" && flag == "--stdin" =>
        {
            let id = Id::parse(project).map_err(|_| CandidateError::Scope)?;
            let hits = service.lookup_candidates(&id, commit, literal, candidate::input()?)?;
            let (rows, lines): (Vec<_>, Vec<_>) = hits.iter().map(candidate::render).unzip();
            let status = if rows.is_empty() {
                "not_found"
            } else {
                "matches"
            };
            let human = if lines.is_empty() {
                "no matching candidates".into()
            } else {
                format!("Checked at {commit}\n{}", lines.join("\n"))
            };
            Ok((
                json!({"project":project,"checked_at":commit,"status":status,"matches":rows}),
                human,
            ))
        }
        ("project", [action, project, commit, key]) if action == "decision" => {
            let decision =
                service.accepted_decision(&Id::parse(project)?, commit, &Id::parse(key)?)?;
            Ok((
                json!({"project":project, "commit":commit, "decision":key,
                    "anchor":decision.anchor, "path":decision.path, "text":decision.text}),
                format!(
                    "{project} {commit} {} → {}\n{}",
                    decision.anchor,
                    decision.path,
                    display_text(&decision.text, true)
                ),
            ))
        }
        ("project", [action, project, commit, path]) if action == "read" => {
            let text = service.read(&Id::parse(project)?, commit, path)?;
            Ok((
                json!({"project":project, "commit":commit, "path":path, "text":text}),
                display_text(&text, true),
            ))
        }
        ("project", [action, project, commit, path, flags @ ..]) if action == "read" => {
            let [flag, value] = flags else {
                return Err(invalid_range());
            };
            if flag != "--lines" {
                return Err(invalid_range());
            }
            let (start, end) = line_bounds(value)?;
            let range = LineRange::new(start, end).map_err(|_| invalid_range())?;
            let result = service
                .read_lines(&Id::parse(project)?, commit, path, range)
                .map_err(|err| {
                    let code = match &err {
                        SnapshotReadError::SnapshotUnavailable(_) => "snapshot_unavailable",
                        SnapshotReadError::DocumentUnavailable(_) => "document_unavailable",
                        SnapshotReadError::Other(_) => "workspace_request_failed",
                    };
                    RequestError {
                        code,
                        ..RequestError::from(String::from(err))
                    }
                })?;
            let extent = result
                .actual
                .map(|(first, last)| json!({"start":first, "end":last}));
            let label = result
                .actual
                .map_or_else(|| "empty".into(), |(a, b)| format!("{a}-{b}"));
            let human = format!(
                "{project} {commit} {} lines {label} (requested {start}-{end}, EOF {})\n{}",
                display_text(path, false),
                result.eof,
                display_text(&result.text, true)
            );
            Ok((
                json!({"project":project,"commit":commit,"path":path,"text":result.text,
                "requested":{"start":start,"end":end},"actual":extent,"has_before":result.has_before,
                "eof":result.eof}),
                human,
            ))
        }
        ("project", [action, project, commit, literal, flags @ ..]) if action == "search" => {
            let mut limit = None;
            let mut scope = None;
            for pair in flags.chunks(2) {
                match pair {
                    [flag, value] if flag == "--limit" && limit.is_none() => {
                        limit = Some(value.parse().map_err(|_| "search limit must be 1–100")?);
                    }
                    [flag, value] if flag == "--path" && scope.is_none() => {
                        scope = Some(value.as_str())
                    }
                    _ => {
                        return Err(
                            "use project search PROJECT COMMIT LITERAL [--limit N] [--path PATH]"
                                .into(),
                        )
                    }
                }
            }
            let results = service.search(
                &Id::parse(project)?,
                commit,
                literal,
                limit.unwrap_or(30),
                scope,
            )?;
            let matches = results
                .matches
                .iter()
                .map(|line| {
                    json!({
                        "path":line.path, "line":line.line, "text":line.text
                    })
                })
                .collect::<Vec<_>>();
            let mut human = results
                .matches
                .iter()
                .map(|hit| {
                    format!(
                        "{}:{}:{}",
                        display_text(&hit.path, false),
                        hit.line,
                        display_text(&hit.text, false)
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            if human.is_empty() {
                human.push_str("no literal matches");
            }
            if results.truncated {
                human.push_str("\n(output truncated)");
            }
            let mut response = json!({"project":project, "commit":commit, "matches":matches, "truncated":results.truncated});
            if let Some(path) = scope {
                response["scope"] = json!(path);
            }
            Ok((response, human))
        }
        ("project", [action, project]) if action == "github" => {
            let (target, metadata) = service.github(&Id::parse(project)?, &GhRepository)?;
            Ok((
                json!({"project":project, "host":target.hostname(), "repo":metadata.full_name,
                    "default_branch":metadata.default_branch, "private":metadata.private}),
                format!(
                    "{} {} (default branch {})",
                    target.hostname(),
                    metadata.full_name,
                    metadata.default_branch
                ),
            ))
        }
        ("workspace", [action, project, task, options @ ..]) if action == "open" => {
            let expected = match options {
                [] => None,
                [flag, commit] if flag == "--expect-base" => Some(commit.as_str()),
                _ => return Err("use workspace open PROJECT TASK [--expect-base COMMIT]".into()),
            };
            let (project_id, task_id) = (Id::parse(project)?, Id::parse(task)?);
            let opened = super::observability::measure(
                &home,
                Operation::WorkspaceOpen,
                || service.open(&project_id, &task_id, expected),
                |_| Outcome::Failed,
            )?;
            Ok((
                json!({"project": project, "task": task, "path": opened.path, "branch": opened.branch}),
                format!("opened {} at {}", opened.branch, opened.path.display()),
            ))
        }
        ("workspace", [action, project, task, files @ ..]) if action == "finish-plan" => {
            let selection: Vec<_> = files.iter().map(String::as_str).collect();
            let plan = service.finish_plan(&Id::parse(project)?, &Id::parse(task)?, &selection)?;
            let mut value = json!({
                "project": project, "task": task, "workspace": plan.workspace, "branch": plan.branch,
                "commit": plan.snapshot.commit, "tree": plan.snapshot.tree, "plan_id": plan.id,
                "status": "preview"
            });
            let entry = |change: &sleek_core::workspace::FinishChange| {
                json!({
                    "path": change.path, "before": change.before, "after": change.after,
                    "before_sha256": change.before_sha256(), "after_sha256": change.after_sha256()
                })
            };
            if let [one] = plan.snapshot.changes.as_slice() {
                for (key, field) in entry(one).as_object().expect("file preview is an object") {
                    value[key] = field.clone();
                }
            } else {
                value["changes"] =
                    json!(plan.snapshot.changes.iter().map(entry).collect::<Vec<_>>());
            }
            Ok((
                value,
                format!(
                    "Preview only: {project}/{task} ({} file(s)) at {} (use --json for exact before/after)",
                    files.len(), plan.snapshot.commit
                ),
            ))
        }
        ("workspace", [action, project, task, files @ .., expect, plan, flag, message])
            if action == "finish-apply" && expect == "--expect-plan" && flag == "--message" =>
        {
            let selection: Vec<_> = files.iter().map(String::as_str).collect();
            let result = service.finish_apply(
                &Id::parse(project)?,
                &Id::parse(task)?,
                &selection,
                plan,
                message,
            )?;
            let (status, detail) = if result.index_synchronized {
                (
                    "committed",
                    "committed reviewed contents; independent verification not run",
                )
            } else {
                (
                    "committed_index_pending",
                    "commit exists but Git index was not synchronized; do not retry",
                )
            };
            let mut value = json!({ "project": project, "task": task, "plan_id": plan,
                    "status": status, "commit": result.commit, "verification": "not_verified" });
            if let [one] = files {
                value["path"] = json!(one);
            } else {
                let mut paths = selection;
                paths.sort_unstable();
                value["paths"] = json!(paths);
            }
            Ok((value, format!("{}: {detail}", result.commit)))
        }
        ("workspace", [action, project, task, text]) if action == "title" => {
            let title = Title::parse(text)?;
            service.set_title(&Id::parse(project)?, &Id::parse(task)?, &title)?;
            Ok((
                json!({"project": project, "task": task, "title": title.as_str()}),
                format!("{project}/{task}\t{}", title.as_str()),
            ))
        }
        ("workspace", [action, projects @ ..]) if action == "list" && projects.len() <= 1 => {
            let project = projects.first().map(|id| Id::parse(id)).transpose()?;
            let rows = service.list(project.as_ref())?;
            let value = rows
                .iter()
                .map(|row| {
                    let mut value = json!({
                        "project": row.project.as_str(), "task": row.task.as_str(), "path": row.path,
                        "branch": row.branch, "head": row.head, "locked": row.locked, "prunable": row.prunable
                    });
                    if let Some(title) = &row.title {
                        value["title"] = json!(title.as_str());
                    }
                    value
                })
                .collect::<Vec<_>>();
            let human = if rows.is_empty() {
                "no managed workspaces".into()
            } else {
                rows.iter()
                    .map(|row| {
                        let branch = row.branch.as_deref().unwrap_or("(detached)");
                        let lock = if row.locked { " [locked]" } else { "" };
                        let prunable = if row.prunable { " [prunable]" } else { "" };
                        let title = row
                            .title
                            .as_ref()
                            .map(|title| format!("\t{}", title.as_str()))
                            .unwrap_or_default();
                        format!(
                            "{}/{}\t{}\t{}{lock}{prunable}{title}",
                            row.project.as_str(),
                            row.task.as_str(),
                            branch,
                            row.path.display()
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            Ok((json!({"workspaces": value}), human))
        }
        ("workspace", [action, project, task, options @ ..]) if action == "close" => {
            let mut mode = CloseMode::Apply;
            let mut history = HistoryPolicy::RequireIntegrated;
            for flag in options {
                match flag.as_str() {
                    "--dry-run" if mode == CloseMode::Apply => mode = CloseMode::Preview,
                    "--keep-unshared" if history == HistoryPolicy::RequireIntegrated => {
                        history = HistoryPolicy::KeepUnsharedBranch
                    }
                    _ => {
                        return Err(
                            "use workspace close PROJECT TASK [--dry-run] [--keep-unshared]".into(),
                        )
                    }
                }
            }
            let (project_id, task_id) = (Id::parse(project)?, Id::parse(task)?);
            let op = if mode == CloseMode::Preview {
                Operation::WorkspaceClosePreview
            } else {
                Operation::WorkspaceClose
            };
            let closed = super::observability::measure(
                &home,
                op,
                || service.close(&project_id, &task_id, mode, history),
                |err| err.blocker().map_or(Outcome::Failed, Outcome::Blocked),
            )?;
            let preview = closed.mode == CloseMode::Preview;
            let (workspace_action, branch_action) = if preview {
                ("would remove workspace", "would keep local branch")
            } else {
                ("removed workspace", "kept local branch")
            };
            let history = if closed.equivalent_snapshot {
                "Files match the fetched baseline, but the original task tip is not reachable from it."
            } else if closed.unshared_history {
                "The task tip is not reachable from the fetched baseline."
            } else {
                "The task tip is reachable from the fetched baseline."
            };
            Ok((
                json!({
                    "project": project, "task": task, "path": closed.path, "branch": closed.branch,
                    "status": if preview { "ready" } else { "closed" },
                    "decision": "allowed", "dry_run": preview, "branch_kept": true,
                    "unshared_history": closed.unshared_history,
                    "equivalent_snapshot": closed.equivalent_snapshot
                }),
                format!(
                    "{workspace_action} at {}; {branch_action} {}. {history} Other refs were not checked.",
                    closed.path.display(),
                    closed.branch
                ),
            ))
        }
        _ => Err("invalid project or workspace arguments; run sleek --help".into()),
    }
}

// Keep exact bytes in JSON; do not let tracked content issue terminal escapes.
fn display_text(value: &str, multiline: bool) -> String {
    let mut display = String::with_capacity(value.len());
    for c in value.chars() {
        if c.is_control() && !(multiline && matches!(c, '\n' | '\t')) {
            display.extend(c.escape_default());
        } else {
            display.push(c);
        }
    }
    display
}

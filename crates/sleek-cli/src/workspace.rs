use serde_json::{json, Value};
use sleek_adapters::workspace::{GitWorktrees, TomlRegistry};
use sleek_core::workspace::{Id, Project, Source, Workspace};

const SKILL: &str = include_str!("../skills/workspace/SKILL.md");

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
            if json_output {
                println!("{value}");
            } else {
                println!("{human}");
            }
            Ok(())
        }
        Err(message) if json_output => {
            println!(
                "{}",
                json!({"error": {"code": "workspace_request_failed", "message": message}})
            );
            Err("workspace request failed (see JSON result)".into())
        }
        Err(message) => Err(message),
    }
}

fn execute(command: &str, args: &[String]) -> Result<(Value, String), String> {
    let home = super::sleek_home()?;
    if home.to_str().is_none() {
        return Err("Sleek Home path must be UTF-8 for workspace JSON".into());
    }
    let worktrees = home.join("sandbox").join("worktrees");
    let service = Workspace::new(
        TomlRegistry::new(home.clone()),
        GitWorktrees::new(home),
        worktrees,
    );
    match (command, args) {
        ("project", [action]) if action == "list" => {
            let projects = service.projects()?;
            let value = projects
                .iter()
                .map(|p| {
                    json!({
                        "id": p.id().as_str(), "description": p.description()
                    })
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
            let source = match (kind.as_str(), rest) {
                ("--local", [flag, branch]) if flag == "--branch" => Source::Local {
                    path: location.into(),
                    branch: branch.clone(),
                },
                ("--remote", []) => Source::Remote {
                    url: location.clone(),
                },
                _ => return Err("use --local PATH --branch BRANCH or --remote URL".into()),
            };
            let project = Project::new(Id::parse(id)?, description.clone(), source)?;
            service.register(&project)?;
            Ok((json!({"id": id}), format!("registered {id}")))
        }
        ("workspace", [action, project, task]) if action == "open" => {
            let opened = service.open(&Id::parse(project)?, &Id::parse(task)?)?;
            Ok((
                json!({"project": project, "task": task, "path": opened.path, "branch": opened.branch}),
                format!("opened {} at {}", opened.branch, opened.path.display()),
            ))
        }
        _ => Err("invalid project or workspace arguments; run sleek --help".into()),
    }
}

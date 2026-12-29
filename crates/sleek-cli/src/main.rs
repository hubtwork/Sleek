mod attach;
mod dashboard;
mod feedback;
mod knowledge;
mod observability;
mod verify;
mod workspace;

use sleek_adapters::Agent;
use sleek_core::{Adapter, DEFAULT_POLICY, POLICY_PATH};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str = "\
Sleek: shared repository workflow for coding agents

Usage:
  sleek setup [--dry-run|--apply] [--agent <codex|claude|gemini>] [--profile <absolute-dir>]
  sleek setup --dry-run --agent <codex|claude|gemini> --workspace <project-id> <task-id>
  sleek sync
  sleek doctor [--workspace <project-id> <task-id> [--json]]
  sleek init <codex|claude|gemini|all>
  sleek render <codex|claude|gemini>
  sleek project add <id> --description <text> --local <absolute-path> --branch <branch> [--json]
  sleek project add <id> --description <text> --remote <url> [--json]
  sleek project list [--json]
  sleek project inspect <project-id> [--refresh] [--json]
  sleek project decision <project-id> <commit> <decision-id> [--json]
  sleek project read <project-id> <commit> <repo-relative-path> [--lines START-END] [--json]
  sleek project search <project-id> <commit> <literal> [--limit N] [--path PATH] [--json]
  sleek project github <project-id> [--json]
  Add optional --github-host <hostname> --github-repo <owner/repo> to project add.
  sleek workspace open <project-id> <task-id> [--expect-base <commit>] [--json]
  sleek workspace list [<project-id>] [--json]
  sleek workspace title <project-id> <task-id> <title> [--json]
  sleek workspace finish-plan <project-id> <task-id> <path> [<path> ...] [--json]
  sleek workspace finish-apply <project-id> <task-id> <path> [<path> ...] --expect-plan <id> --message <text> [--json]
  sleek workspace close <project-id> <task-id> [--dry-run] [--keep-unshared] [--json]
  sleek workspace skill
  sleek knowledge preview <project-id> <commit> --json  (candidate snapshot on stdin)
  sleek knowledge list <project-id> <commit> --json
  sleek knowledge reframe <project-id> <commit> <frame-path> --expect <generation> --json  (reclassify all local candidates)
  sleek knowledge <create|delete> <project-id> <candidate-id> --expect <generation> --json  (one proposal on stdin for create)
  sleek knowledge update <project-id> <candidate-id> --expect <generation> [--expect-frame <commit>] --json  (one proposal on stdin)
  sleek verify handoff <project-id> <task-id> --spec <commit> <path> <line> --json  (compare one host report on stdin, no independent verification or approval)
  sleek verify unchanged <project-id> <task-id> <reference-commit> <task-commit> <path> [--json]
  sleek events [--limit N] [--json]
  sleek stats [--json]
  sleek feedback add --kind <category>
  sleek feedback list [--kind <category>] [--json]
  sleek feedback remove <id>
  sleek feedback preview <id> --template <accepted-decision-v1|stale-e2e-v1> [--json]
  sleek dashboard [--no-browser]
  sleek dashboard --html > sleek-dashboard.html
  sleek observe codex-post-tool-use
  sleek --help
  sleek --version

Bare setup initializes ~/.sleek without attaching profiles; SLEEK_HOME overrides it.
Use setup --dry-run to preview and --apply to explicitly attach native profiles.
Run init from the target project's root. It does not replace existing files.
";

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sleek: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    match args {
        [] => print!("{HELP}"),
        [flag] if flag == "--help" || flag == "-h" => print!("{HELP}"),
        [flag] if flag == "--version" || flag == "-V" => {
            println!("sleek {}", env!("CARGO_PKG_VERSION"))
        }
        [command, args @ ..] if command == "dashboard" => {
            dashboard::run(args)?;
        }
        [command, rest @ ..] if command == "observe" => {
            observability::observe(rest)?;
        }
        [command, rest @ ..] if matches!(command.as_str(), "events" | "stats") => {
            observability::run(command, rest)?;
        }
        [command, rest @ ..] if matches!(command.as_str(), "project" | "workspace") => {
            workspace::run(command, rest)?;
        }
        [command, rest @ ..] if command == "feedback" => feedback::run(rest)?,
        [command, rest @ ..] if command == "knowledge" => knowledge::run(rest)?,
        [command, rest @ ..] if command == "verify" => verify::run(rest)?,
        [command] if command == "setup" => {
            setup_home()?;
            attach::sync_if_attached();
            println!("No new agent profiles were attached. Use sleek setup --dry-run to preview attachment.");
        }
        [command, options @ ..] if command == "setup" => {
            attach::setup(options)?;
        }
        [command] if command == "sync" => {
            attach::sync()?;
        }
        [command] if command == "doctor" => {
            attach::doctor()?;
        }
        [command, flag, ..] if command == "doctor" && flag == "--workspace" => {
            workspace::run(command, &args[1..])?;
        }
        [command, agent] if command == "render" => {
            print!("{}", parse_agent(agent)?.render(POLICY_PATH));
        }
        [command, agent] if command == "init" => {
            let adapters = if agent == "all" {
                Agent::ALL.to_vec()
            } else {
                vec![parse_agent(agent)?]
            };
            let root = env::current_dir().map_err(|err| err.to_string())?;
            init(&root, &adapters)?;
            attach::sync_if_attached();
        }
        _ => return Err("invalid arguments; run sleek --help".into()),
    }
    Ok(())
}

fn parse_agent(name: &str) -> Result<Agent, String> {
    name.parse::<Agent>().map_err(|err| err.to_string())
}

fn sleek_home() -> Result<PathBuf, String> {
    let absolute = |key| {
        env::var_os(key)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    if let Some(path) = absolute("SLEEK_HOME") {
        return if path.is_absolute() {
            Ok(path)
        } else {
            Err("SLEEK_HOME must be an absolute path".into())
        };
    }
    user_home().map(|path| path.join(".sleek"))
}

fn user_home() -> Result<PathBuf, String> {
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    env::var_os(key)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| format!("cannot determine user home; set {key} to an absolute path"))
}

fn ensure_directory(path: &Path) -> Result<(), String> {
    if let Err(err) = fs::create_dir_all(path) {
        return Err(format!("{}: {err}", path.display()));
    }
    let kind = fs::symlink_metadata(path)
        .map_err(|err| format!("{}: {err}", path.display()))?
        .file_type();
    if !kind.is_dir() {
        return Err(format!(
            "{} must be a real directory, not a symlink",
            path.display()
        ));
    }
    Ok(())
}

fn setup_home() -> Result<PathBuf, String> {
    let home = sleek_home()?;
    ensure_directory(&home)?;
    let policy = home.join("workflow.md");
    create_only(&policy, DEFAULT_POLICY, false)?;
    Ok(policy)
}

fn init(root: &Path, adapters: &[Agent]) -> Result<(), String> {
    ensure_directory(&root.join(".sleek"))?;
    let home_policy = setup_home()?;
    let policy = fs::read_to_string(&home_policy)
        .map_err(|err| format!("{}: {err}", home_policy.display()))?;
    create_only(&root.join(POLICY_PATH), &policy, false)?;
    for adapter in adapters {
        create_only(
            &root.join(adapter.entrypoint()),
            &adapter.render(POLICY_PATH),
            true,
        )?;
    }
    Ok(())
}

fn create_only(path: &Path, content: &str, entrypoint: bool) -> Result<(), String> {
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(mut file) => {
            file.write_all(content.as_bytes())
                .map_err(|err| format!("{}: {err}", path.display()))?;
            println!("created {}", path.display());
        }
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            let kind = fs::symlink_metadata(path)
                .map_err(|err| format!("{}: {err}", path.display()))?
                .file_type();
            if !kind.is_file() {
                return Err(format!("{} is not a regular file", path.display()));
            }
            if entrypoint {
                println!(
                    "kept {}; ensure it references {POLICY_PATH} (see sleek render)",
                    path.display()
                );
            } else {
                println!("kept {}", path.display());
            }
        }
        Err(err) => return Err(format!("{}: {err}", path.display())),
    }
    Ok(())
}

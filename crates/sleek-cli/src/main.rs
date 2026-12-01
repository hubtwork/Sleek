use sleek_adapters::{Claude, Codex};
use sleek_core::{Adapter, DEFAULT_POLICY, POLICY_PATH};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

const HELP: &str = "\
Sleek: shared repository workflow for coding agents

Usage:
  sleek init <codex|claude|all>
  sleek render <codex|claude>
  sleek --help
  sleek --version

Run init from the target project's root. It never replaces existing files.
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
        [command, agent] if command == "render" => {
            print!("{}", adapter(agent)?.render(POLICY_PATH));
        }
        [command, agent] if command == "init" => {
            let adapters: Vec<&dyn Adapter> = if agent == "all" {
                vec![&Codex, &Claude]
            } else {
                vec![adapter(agent)?]
            };
            let root = env::current_dir().map_err(|err| err.to_string())?;
            init(&root, &adapters)?;
        }
        _ => return Err("invalid arguments; run sleek --help".into()),
    }
    Ok(())
}

fn adapter(name: &str) -> Result<&'static dyn Adapter, String> {
    match name {
        "codex" => Ok(&Codex),
        "claude" => Ok(&Claude),
        _ => Err(format!("unknown agent '{name}'; run sleek --help")),
    }
}

fn init(root: &Path, adapters: &[&dyn Adapter]) -> Result<(), String> {
    let dir = root.join(".sleek");
    match fs::create_dir(&dir) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            let kind = fs::symlink_metadata(&dir)
                .map_err(|err| format!("{}: {err}", dir.display()))?
                .file_type();
            if !kind.is_dir() {
                return Err(".sleek must be a real directory, not a file or symlink".into());
            }
        }
        Err(err) => return Err(format!("{}: {err}", dir.display())),
    }
    create_only(&root.join(POLICY_PATH), DEFAULT_POLICY, false)?;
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

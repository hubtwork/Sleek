//! On-disk ownership and profile attachment. Core manages only marker-bounded text.
use crate::{setup_home, sleek_home, user_home};
use sleek_adapters::{native_host::NativeHost, Agent};
use sleek_core::managed::{inspect, reconcile, ManagedState};
use sleek_core::workspace::Id;
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const MANIFEST: &str = "attachments.v1";
const HEADER: &str = "sleek-attachments-v1";

#[derive(Clone, Debug, Eq, PartialEq)]
struct Attachment {
    agent: Agent,
    explicit: bool,
    path: PathBuf,
}

struct Change {
    attachment: Attachment,
    old: Option<String>,
    new: Option<String>,
    action: &'static str,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Mode {
    Preview,
    Apply,
}

struct SetupOptions {
    mode: Mode,
    agent: Option<Agent>,
    explicit: Option<PathBuf>,
    task: Option<(Id, Id)>,
}

pub fn setup(args: &[String]) -> Result<(), String> {
    let SetupOptions {
        mode,
        agent,
        explicit,
        task,
    } = parse_setup(args)?;
    if let Some((project, task)) = task {
        return preview_task_consent(
            agent.ok_or("--workspace requires --agent")?,
            &project,
            &task,
        );
    }
    let home = sleek_home()?;
    let anchors = user_home()?;
    let manifest = home.join(MANIFEST);
    let policy = home.join("workflow.md");
    check_home(&home)?;
    let manifest_before = read_text(&manifest)?;
    let mut saved = parse_manifest(manifest_before.as_deref())?;
    println!("Sleek home: {}", home.display());
    println!("Shared policy: {}", policy.display());

    let mut changes = Vec::new();
    let mut blocked = Vec::new();
    for candidate in Agent::ALL
        .into_iter()
        .filter(|item| agent.map_or(true, |id| id == *item))
    {
        if mode == Mode::Preview {
            report_native_host(candidate, &anchors);
        }
        match plan_setup(candidate, &anchors, explicit.as_deref(), &saved, &policy) {
            Ok(Some(change)) => {
                println!(
                    "{}: {} {}",
                    candidate.id(),
                    change.action,
                    change.attachment.path.display()
                );
                if mode == Mode::Preview && change.new.is_some() {
                    print!("{}", candidate.render_global(&policy)?);
                }
                changes.push(change);
            }
            Ok(None) => {
                let msg = format!("{}: no existing native profile directory", candidate.id());
                if agent.is_some() {
                    blocked.push(msg);
                } else {
                    println!("{msg} (uncovered)");
                }
            }
            Err(err) => blocked.push(format!("{}: {err}", candidate.id())),
        }
    }
    if !blocked.is_empty() {
        return Err(format!("no changes made: {}", blocked.join("; ")));
    }
    if mode == Mode::Preview {
        println!("Task commit approval is deferred until a managed workspace is selected.");
        println!("Preview only; no files were written.");
        return Ok(());
    }
    if changes.is_empty() {
        return Err(
            "no existing profiles to attach; start an agent first or specify --agent and --profile"
                .into(),
        );
    }

    for change in &changes {
        // Preserve existing discovery mode for a previously attached file.
        if !saved.iter().any(|item| item.path == change.attachment.path) {
            saved.push(change.attachment.clone());
        }
    }
    let manifest_after = encode_manifest(&saved)?;
    let manifest_changed = manifest_before.as_deref() != Some(&manifest_after);
    if manifest_changed {
        preflight_write(&manifest, manifest_before.as_deref())?;
    } else {
        unchanged(&manifest, manifest_before.as_deref())?;
    }
    // Detect known conflicts and unwritable existing files before writing anything.
    for change in &changes {
        verify_profile(&change.attachment, &anchors)?;
        if change.new.is_some() {
            preflight_write(&change.attachment.path, change.old.as_deref())?;
        }
    }
    setup_home()?;
    for change in changes {
        if let Some(content) = change.new {
            verify_profile(&change.attachment, &anchors)?;
            write_text(&change.attachment.path, change.old.as_deref(), &content)?;
        }
    }
    if manifest_changed {
        write_text(&manifest, manifest_before.as_deref(), &manifest_after)?;
    }
    println!("Attached on disk. Restart the agents to pick up instructions; host loading was not verified.");
    Ok(())
}

pub fn sync_if_attached() {
    let Some(manifest) = sleek_home().ok().map(|home| home.join(MANIFEST)) else {
        return;
    };
    if !matches!(fs::symlink_metadata(&manifest), Err(err) if err.kind() == io::ErrorKind::NotFound)
    {
        if let Err(err) = sync() {
            eprintln!("sleek: skipped attachment refresh: {err}");
        }
    }
}

pub fn sync() -> Result<(), String> {
    let home = sleek_home()?;
    let anchors = user_home()?;
    check_home(&home)?;
    let manifest = home.join(MANIFEST);
    let manifest_before = read_text(&manifest)?;
    let saved = parse_manifest(manifest_before.as_deref())?;
    if saved.is_empty() {
        println!("No attachments recorded. Use sleek setup --dry-run first.");
        return Ok(());
    }
    let policy = home.join("workflow.md");
    if read_text(&policy)?.is_none() {
        return Err("shared policy is missing; run sleek setup first".into());
    }
    let mut updates = Vec::new();
    let mut problems = Vec::new();
    for item in saved {
        match attached_edit(&item, &anchors, &policy) {
            Ok((state, old, new)) => {
                println!("{}: {} {}", item.agent.id(), state, item.path.display());
                if let Some(new) = new {
                    updates.push((item, old, new));
                }
            }
            Err(err) => {
                println!("{}: drift {} ({err})", item.agent.id(), item.path.display());
                problems.push(item.agent.id());
            }
        }
    }
    if !problems.is_empty() {
        return Err(format!(
            "no changes made: resolve attachment drift for {}",
            problems.join(", ")
        ));
    }

    unchanged(&manifest, manifest_before.as_deref())?;
    for (item, old, _) in &updates {
        verify_profile(item, &anchors)?;
        preflight_write(&item.path, Some(old))?;
    }
    for (item, old, new) in updates {
        verify_profile(&item, &anchors)?;
        write_text(&item.path, Some(&old), &new)?;
        println!("refreshed {}", item.path.display());
    }
    Ok(())
}

pub fn doctor() -> Result<(), String> {
    let home = sleek_home()?;
    let anchors = user_home()?;
    check_home(&home)?;
    let saved = parse_manifest(read_text(&home.join(MANIFEST))?.as_deref())?;
    let policy = home.join("workflow.md");
    let policy_exists = read_text(&policy)?.is_some();
    println!("Sleek home: {}", home.display());
    println!(
        "Shared policy: {} ({})",
        policy.display(),
        if policy_exists { "present" } else { "missing" }
    );
    for candidate in Agent::ALL {
        report_native_host(candidate, &anchors);
        let mut any = false;
        for item in saved.iter().filter(|item| item.agent == candidate) {
            any = true;
            if !policy_exists {
                println!(
                    "{}: drift {} (shared policy missing)",
                    candidate.id(),
                    item.path.display()
                );
                continue;
            }
            match attached_edit(item, &anchors, &policy) {
                Ok((state, _, _)) => {
                    println!("{}: {state} {}", candidate.id(), item.path.display())
                }
                Err(err) => println!("{}: drift {} ({err})", candidate.id(), item.path.display()),
            }
        }
        match resolve(candidate, &anchors, None) {
            Ok(Some(path)) if !saved.iter().any(|item| item.path == path) => {
                println!("{}: detached {}", candidate.id(), path.display());
            }
            Ok(None) if !any => println!(
                "{}: uncovered (no existing native profile directory)",
                candidate.id()
            ),
            Err(err) => println!("{}: uncovered ({err})", candidate.id()),
            _ => {}
        }
    }
    println!(
        "On-disk inspection only; whether an agent loaded these instructions was not verified."
    );
    Ok(())
}

fn preview_task_consent(agent: Agent, project: &Id, task: &Id) -> Result<(), String> {
    let paths = crate::workspace::service(&sleek_home()?).inspect_git_paths(project, task)?;
    let found = NativeHost::discover(agent, &user_home()?);
    println!(
        "Workspace: {}/{} at {}",
        project.as_str(),
        task.as_str(),
        paths.checkout.display()
    );
    println!("Commit target: {}", paths.task_ref);
    println!("Task Git index: {}", paths.index.display());
    let detected = report_host_locations(agent, &found);
    println!("Host consent: not checked; commit permission: not verified.");
    let guidance = match (detected, agent) {
        (false, _) => "No runtime detected in checked locations. No approval route selected.",
        (true, Agent::Codex) => "After reviewing the exact finish plan, use the host's one-time approval for the matching finish-apply command if offered. A saved profile only applies when the host actually selects it.",
        (true, Agent::Claude) => "Use the host's one-time approval for the exact reviewed finish-apply command if offered. Do not save a standing Bash approval: Claude can share it across worktrees of this repository. Command approval does not grant Git filesystem access.",
        (true, Agent::Gemini) => "No native finish approval route has been verified by Sleek for this host.",
    };
    println!("{guidance}");
    println!("Review only; no settings, permissions or workspace files were changed.");
    Ok(())
}

fn report_host_locations(agent: Agent, found: &NativeHost) -> bool {
    let id = agent.id();
    if let Some(cli) = &found.cli {
        println!("{id} CLI on PATH: {}", cli.display());
    }
    if let Some(desktop) = &found.desktop {
        println!("{id} desktop app: {}", desktop.display());
    }
    if found.cli.is_none() && found.desktop.is_none() {
        println!("{id} runtime: not detected in checked locations");
        return false;
    }
    true
}

fn report_native_host(agent: Agent, home: &Path) {
    if !report_host_locations(agent, &NativeHost::discover(agent, home)) {
        return;
    }
    let id = agent.id();
    match agent {
        Agent::Codex | Agent::Claude => println!(
            "{id} commit permission: not verified. If blocked, approve only the reviewed Sleek finish action in the host. Instruction attachment does not grant Git writes."
        ),
        Agent::Gemini => println!(
            "{id} commit permission: no native approval flow verified by Sleek."
        ),
    }
}

fn parse_setup(args: &[String]) -> Result<SetupOptions, String> {
    let mut mode = None;
    let mut agent = None;
    let mut profile = None;
    let mut task = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dry-run" if mode.is_none() => mode = Some(Mode::Preview),
            "--apply" if mode.is_none() => mode = Some(Mode::Apply),
            "--agent" if agent.is_none() => {
                agent = Some(
                    args.next()
                        .ok_or("--agent needs a value")?
                        .parse::<Agent>()
                        .map_err(|err| err.to_string())?,
                );
            }
            "--profile" if profile.is_none() => {
                let path = PathBuf::from(args.next().ok_or("--profile needs a directory")?);
                if !path.is_absolute() {
                    return Err("--profile must be an absolute directory".into());
                }
                profile = Some(path);
            }
            "--workspace" if task.is_none() => {
                let project =
                    Id::parse(args.next().ok_or("--workspace needs a project and task")?)?;
                let selected =
                    Id::parse(args.next().ok_or("--workspace needs a project and task")?)?;
                task = Some((project, selected));
            }
            _ => return Err(format!("unexpected or repeated setup argument '{arg}'")),
        }
    }
    if profile.is_some() && agent.is_none() {
        return Err("--profile requires --agent".into());
    }
    let mode = mode.ok_or("choose setup --dry-run or setup --apply")?;
    if task.is_some() && (mode != Mode::Preview || agent.is_none() || profile.is_some()) {
        return Err("--workspace requires --dry-run and --agent, without --profile".into());
    }
    Ok(SetupOptions {
        mode,
        agent,
        explicit: profile,
        task,
    })
}

fn plan_setup(
    agent: Agent,
    user_home: &Path,
    explicit: Option<&Path>,
    saved: &[Attachment],
    policy: &Path,
) -> Result<Option<Change>, String> {
    let found = resolve(agent, user_home, explicit)?;
    if explicit.is_none() {
        if let Some(previous) = saved
            .iter()
            .find(|item| item.agent == agent && !item.explicit)
        {
            if found.as_deref() != Some(previous.path.as_path()) {
                return Err(format!("native profile changed from {}; refusing to attach a different path implicitly", previous.path.display()));
            }
        }
    }
    let Some(path) = found else { return Ok(None) };
    let owned = saved.iter().find(|item| item.path == path);
    if let Some(item) = owned {
        if item.agent != agent {
            return Err("the selected file is already owned by a different agent".into());
        }
        let (action, old, new) = attached_edit(item, user_home, policy)?;
        return Ok(Some(Change {
            attachment: item.clone(),
            old: Some(old),
            new,
            action,
        }));
    }

    let old = read_text(&path)?;
    let desired = agent.render_global(policy)?;
    let edit = reconcile(old.as_deref(), agent.id(), &desired).map_err(|err| err.to_string())?;
    let action = match edit.state {
        ManagedState::MissingFile => "create managed instructions at",
        ManagedState::MissingSection => "append a managed section to",
        _ => {
            return Err(format!(
                "{} already has managed-looking content but is not owned by this Sleek home",
                path.display()
            ))
        }
    };
    Ok(Some(Change {
        attachment: Attachment {
            agent,
            explicit: explicit.is_some(),
            path,
        },
        old,
        new: edit.content,
        action,
    }))
}

fn attached_edit(
    item: &Attachment,
    user_home: &Path,
    policy: &Path,
) -> Result<(&'static str, String, Option<String>), String> {
    verify_profile(item, user_home)?;
    let old = read_text(&item.path)?.ok_or("owned instruction file is missing")?;
    let desired = item.agent.render_global(policy)?;
    let state = inspect(Some(&old), item.agent.id(), &desired).map_err(|err| err.to_string())?;
    match state {
        ManagedState::Current => Ok(("attached", old, None)),
        ManagedState::Outdated => {
            let edit =
                reconcile(Some(&old), item.agent.id(), &desired).map_err(|err| err.to_string())?;
            Ok(("drift (managed update available)", old, edit.content))
        }
        ManagedState::Conflict => {
            Err("managed instructions were changed or are invalid; left untouched".into())
        }
        _ => Err("owned managed section is missing; left untouched".into()),
    }
}

fn verify_profile(item: &Attachment, user_home: &Path) -> Result<(), String> {
    validate_pinned(&item.path)?;
    let directory = if item.explicit {
        item.path.parent()
    } else {
        None
    };
    if resolve(item.agent, user_home, directory)?.as_ref() != Some(&item.path) {
        return Err("the resolved profile path changed".into());
    }
    Ok(())
}

fn resolve(
    agent: Agent,
    user_home: &Path,
    explicit: Option<&Path>,
) -> Result<Option<PathBuf>, String> {
    let file = agent.resolve_profile(user_home, explicit)?;
    let parent = file
        .parent()
        .ok_or("profile file has no parent directory")?;
    let kind = match fs::symlink_metadata(parent) {
        Ok(meta) => meta.file_type(),
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(at(parent, err)),
    };
    if !kind.is_dir() {
        return Err(format!(
            "{} is not a real profile directory",
            parent.display()
        ));
    }
    let file = fs::canonicalize(parent)
        .map_err(|err| at(parent, err))?
        .join(file.file_name().ok_or("profile file has no filename")?);
    if file.to_str().is_none() {
        return Err("profile path is not valid UTF-8".into());
    }
    Ok(Some(file))
}

fn validate_pinned(path: &Path) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or("profile file has no parent directory")?;
    let parent_type = fs::symlink_metadata(parent)
        .map_err(|err| at(parent, err))?
        .file_type();
    if !parent_type.is_dir() || fs::canonicalize(parent).map_err(|err| at(parent, err))? != parent {
        return Err(format!(
            "{} no longer resolves to the recorded directory",
            parent.display()
        ));
    }
    Ok(())
}

fn check_home(home: &Path) -> Result<(), String> {
    match fs::symlink_metadata(home) {
        Ok(meta) if !meta.file_type().is_dir() => Err(format!(
            "{} is not a real Sleek home directory",
            home.display()
        )),
        Ok(_) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(at(home, err)),
    }
}

fn read_text(path: &Path) -> Result<Option<String>, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.file_type().is_file() => {
            Err(format!("{} is not a regular file", path.display()))
        }
        Ok(_) => fs::read_to_string(path)
            .map(Some)
            .map_err(|err| at(path, err)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(at(path, err)),
    }
}

fn unchanged(path: &Path, old: Option<&str>) -> Result<(), String> {
    if read_text(path)?.as_deref() == old {
        Ok(())
    } else {
        Err(format!(
            "{} changed since inspection; retry after reviewing",
            path.display()
        ))
    }
}

fn preflight_write(path: &Path, old: Option<&str>) -> Result<(), String> {
    unchanged(path, old)?;
    if old.is_some()
        && fs::symlink_metadata(path)
            .map_err(|err| at(path, err))?
            .permissions()
            .readonly()
    {
        return Err(format!("{} is read-only", path.display()));
    }
    Ok(())
}

fn write_text(path: &Path, old: Option<&str>, content: &str) -> Result<(), String> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    unchanged(path, old)?;
    if old.is_none() {
        let mut file = new_file(path)?;
        return file
            .write_all(content.as_bytes())
            .map_err(|err| at(path, err));
    }
    let permissions = fs::symlink_metadata(path)
        .map_err(|err| at(path, err))?
        .permissions();
    if permissions.readonly() {
        return Err(format!("{} is read-only", path.display()));
    }
    let temp = path.with_file_name(format!(
        ".sleek-write-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = new_file(&temp)?;
    let result = (|| {
        file.write_all(content.as_bytes())
            .map_err(|err| at(&temp, err))?;
        file.set_permissions(permissions)
            .map_err(|err| at(&temp, err))?;
        drop(file);
        unchanged(path, old)?;
        fs::rename(&temp, path).map_err(|err| at(path, err))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn new_file(path: &Path) -> Result<fs::File, String> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path).map_err(|err| at(path, err))
}

fn encode_manifest(saved: &[Attachment]) -> Result<String, String> {
    let mut rows = Vec::new();
    for item in saved {
        let path = item
            .path
            .to_str()
            .ok_or("profile path is not valid UTF-8")?;
        let mut encoded = String::new();
        for byte in path.bytes() {
            write!(encoded, "{byte:02x}").expect("String write cannot fail");
        }
        rows.push(format!(
            "{}\t{}\t{encoded}",
            item.agent.id(),
            if item.explicit { "explicit" } else { "native" }
        ));
    }
    rows.sort_unstable();
    Ok(format!("{HEADER}\n{}\n", rows.join("\n")))
}

fn parse_manifest(content: Option<&str>) -> Result<Vec<Attachment>, String> {
    let Some(content) = content else {
        return Ok(Vec::new());
    };
    let invalid = || "attachment manifest is invalid; no agent files were changed".to_string();
    let mut lines = content.lines();
    if lines.next() != Some(HEADER) {
        return Err(invalid());
    }
    let mut attachments: Vec<Attachment> = Vec::new();
    for row in lines {
        let fields: Vec<_> = row.split('\t').collect();
        let [agent, mode, encoded] = fields.as_slice() else {
            return Err(invalid());
        };
        let agent = agent.parse::<Agent>().map_err(|_| invalid())?;
        let explicit = match *mode {
            "native" => false,
            "explicit" => true,
            _ => return Err(invalid()),
        };
        if encoded.len() % 2 != 0 || !encoded.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(invalid());
        }
        let bytes = (0..encoded.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&encoded[i..i + 2], 16))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| invalid())?;
        let path = PathBuf::from(String::from_utf8(bytes).map_err(|_| invalid())?);
        if !path.is_absolute()
            || attachments.iter().any(|item| {
                item.path == path || (!explicit && !item.explicit && item.agent == agent)
            })
        {
            return Err(invalid());
        }
        attachments.push(Attachment {
            agent,
            explicit,
            path,
        });
    }
    Ok(attachments)
}

fn at(path: &Path, err: impl std::fmt::Display) -> String {
    format!("{}: {err}", path.display())
}

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let root = std::env::temp_dir().join(format!(
            "sleek-test-{}-{}-{}",
            std::process::id(),
            now.as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sleek"));
        command
            .current_dir(&self.0)
            .env_remove("SLEEK_HOME")
            .env_remove("CODEX_HOME")
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("GEMINI_CLI_HOME")
            .env("HOME", self.0.join("test-home"))
            .env("USERPROFILE", self.0.join("test-home"));
        command
    }

    fn native(&self, path: &str) -> PathBuf {
        let path = self.0.join("test-home").join(path);
        fs::create_dir_all(&path).unwrap();
        path
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn both_agents_share_one_policy_and_existing_instructions_survive() {
    let project = Project::new();
    assert!(project.run(&["init", "all"]).status.success());

    let policy = project.0.join(".sleek/workflow.md");
    let codex = project.0.join("AGENTS.md");
    let claude = project.0.join("CLAUDE.md");
    assert!(fs::read_to_string(&policy)
        .unwrap()
        .contains("concrete failure"));
    assert!(fs::read_to_string(&codex)
        .unwrap()
        .contains(".sleek/workflow.md"));
    assert!(fs::read_to_string(&claude)
        .unwrap()
        .contains("@./.sleek/workflow.md"));
    assert_eq!(
        project.run(&["render", "claude"]).stdout,
        fs::read(&claude).unwrap()
    );

    fs::write(&codex, b"existing repo rules\n").unwrap();
    fs::write(&policy, b"custom workflow\n").unwrap();
    let rerun = project.run(&["init", "all"]);
    assert!(rerun.status.success());
    assert!(String::from_utf8(rerun.stdout)
        .unwrap()
        .contains("ensure it references"));
    assert_eq!(fs::read(codex).unwrap(), b"existing repo rules\n");
    assert_eq!(fs::read(policy).unwrap(), b"custom workflow\n");
}

#[test]
fn render_and_invalid_targets_do_not_write_files() {
    let project = Project::new();
    assert!(project.run(&["render", "codex"]).status.success());
    assert!(!project.run(&["init", "unknown"]).status.success());
    assert_eq!(fs::read_dir(&project.0).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn init_does_not_follow_a_symlinked_policy_directory() {
    let project = Project::new();
    let outside = Project::new();
    std::os::unix::fs::symlink(&outside.0, project.0.join(".sleek")).unwrap();
    assert!(!project.run(&["init", "all"]).status.success());
    assert_eq!(fs::read_dir(&outside.0).unwrap().count(), 0);
    assert!(!project.0.join("AGENTS.md").exists());
}

#[test]
fn setup_seeds_the_default_home_and_init_copies_its_custom_policy() {
    let project = Project::new();
    let home_policy = project.0.join("test-home/.sleek/workflow.md");
    assert!(project.run(&["setup"]).status.success());
    assert!(fs::read_to_string(&home_policy)
        .unwrap()
        .contains("Sleek workflow"));
    assert!(!project.0.join(".sleek").exists());

    fs::write(&home_policy, b"my shared policy\n").unwrap();
    assert!(project.run(&["setup"]).status.success());
    assert!(project.run(&["init", "codex"]).status.success());
    assert_eq!(
        fs::read(project.0.join(".sleek/workflow.md")).unwrap(),
        b"my shared policy\n"
    );
    assert_eq!(fs::read(home_policy).unwrap(), b"my shared policy\n");
}

fn expect_success(result: Output) -> String {
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

fn text_at(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

#[test]
fn dry_run_then_apply_attaches_only_existing_profiles_without_overwriting_text() {
    let project = Project::new();
    let codex = project.native(".codex").join("AGENTS.md");
    let claude = project.native(".claude").join("CLAUDE.md");
    let gemini = project.native(".gemini").join("GEMINI.md");
    let sleek = project.0.join("test-home/.sleek");
    fs::write(&claude, b"# My Claude instructions\nDon't change this.\n").unwrap();
    let before = expect_success(project.run(&["doctor"]));
    assert!(before.contains("codex: detached"));
    assert!(!sleek.exists());

    let plan = expect_success(project.run(&["setup", "--dry-run"]));
    assert!(plan.contains("codex: create managed instructions"));
    assert!(plan.contains("claude: append a managed section"));
    assert!(plan.contains("gemini: create managed instructions"));
    assert!(!sleek.exists() && !codex.exists() && !gemini.exists());
    assert_eq!(
        text_at(&claude),
        "# My Claude instructions\nDon't change this.\n"
    );

    expect_success(project.run(&["setup", "--apply"]));
    assert!(text_at(&claude).starts_with("# My Claude instructions\nDon't change this.\n"));
    for file in [&codex, &claude, &gemini] {
        assert!(text_at(file).contains("sleek:begin"));
        assert!(text_at(file).contains("workflow.md"));
    }
    let after = expect_success(project.run(&["doctor"]));
    assert!(after.contains("codex: attached"));
    assert!(after.contains("claude: attached"));
    assert!(after.contains("gemini: attached"));
    assert!(after.contains("not verified"));
    assert!(!project.0.join("AGENTS.md").exists());
    assert!(sleek.join("attachments.v1").is_file());
}

#[test]
fn sync_refuses_user_edits_to_owned_blocks_and_ignores_unattached_profiles() {
    let project = Project::new();
    let codex = project.native(".codex").join("AGENTS.md");
    let claude = project.native(".claude").join("CLAUDE.md");
    fs::write(&claude, "# My own Claude rules\n").unwrap();
    expect_success(project.run(&["setup", "--apply", "--agent", "codex"]));
    let edited = text_at(&codex).replace("workflow.md", "edited.md");
    fs::write(&codex, &edited).unwrap();

    let status = expect_success(project.run(&["doctor"]));
    assert!(status.contains("codex: drift"));
    assert!(status.contains("claude: detached"));
    assert!(status.contains("gemini: uncovered"));
    assert!(!project.run(&["sync"]).status.success());
    assert_eq!(text_at(&codex), edited);
    assert_eq!(text_at(&claude), "# My own Claude rules\n");
}

#[test]
fn an_unowned_managed_block_prevents_all_writes_in_apply() {
    let project = Project::new();
    let codex = project.native(".codex").join("AGENTS.md");
    let claude = project.native(".claude").join("CLAUDE.md");
    let home = project.0.join("test-home/.sleek");
    expect_success(project.run(&["setup", "--apply", "--agent", "claude"]));
    fs::remove_file(home.join("attachments.v1")).unwrap();
    let original = text_at(&claude);

    let result = project.run(&["setup", "--apply"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("not owned"));
    assert!(!codex.exists());
    assert!(!home.join("attachments.v1").exists());
    assert_eq!(text_at(&claude), original);
}

#[test]
fn native_profile_change_is_never_adopted_implicitly() {
    let project = Project::new();
    project.native(".codex");
    let other = project.native("new-profile");
    expect_success(project.run(&["setup", "--apply", "--agent", "codex"]));
    for args in [&["sync"][..], &["setup", "--apply", "--agent", "codex"][..]] {
        let result = project
            .command()
            .env("CODEX_HOME", &other)
            .args(args)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(!other.join("AGENTS.md").exists());
    }
    let status = expect_success(
        project
            .command()
            .env("CODEX_HOME", &other)
            .arg("doctor")
            .output()
            .unwrap(),
    );
    assert!(status.contains("codex: drift"));
    assert!(status.contains("codex: detached"));
}

#[test]
fn explicit_profile_is_pinned_across_working_directories_and_lazy_refreshes() {
    let project = Project::new();
    let other = project.native("user selected profile");
    let file = other.join("AGENTS.md");
    fs::write(&file, "Local rules before Sleek.\n").unwrap();
    expect_success(project.run(&[
        "setup",
        "--apply",
        "--agent",
        "codex",
        "--profile",
        other.to_str().unwrap(),
    ]));
    let first = text_at(&file);

    let moved_home = project.native("new-sleek-home");
    fs::copy(
        project.0.join("test-home/.sleek/attachments.v1"),
        moved_home.join("attachments.v1"),
    )
    .unwrap();
    let from_any_dir = || {
        let mut cmd = project.command();
        cmd.current_dir(&other).env("SLEEK_HOME", &moved_home);
        cmd
    };
    expect_success(from_any_dir().arg("--version").output().unwrap());
    assert_eq!(text_at(&file), first);
    expect_success(from_any_dir().arg("setup").output().unwrap());
    let updated = text_at(&file);
    assert!(updated.starts_with("Local rules before Sleek.\n"));
    assert!(updated.contains("new-sleek-home"));
    assert_ne!(updated, first);
    assert!(
        expect_success(from_any_dir().arg("doctor").output().unwrap()).contains("codex: attached")
    );
}

use std::fs;
use std::path::PathBuf;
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
        Command::new(env!("CARGO_BIN_EXE_sleek"))
            .current_dir(&self.0)
            .env_remove("SLEEK_HOME")
            .env("HOME", self.0.join("test-home"))
            .env("USERPROFILE", self.0.join("test-home"))
            .args(args)
            .output()
            .unwrap()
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
        .contains("@.sleek/workflow.md"));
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

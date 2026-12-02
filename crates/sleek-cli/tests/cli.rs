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

fn fixture_git(cwd: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(cwd)
        .args([
            "-c",
            "user.name=Sleek Test",
            "-c",
            "user.email=fixture@example.invalid",
        ])
        .args(args)
        .output()
        .expect("local fixture requires Git");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().into()
}

fn fixture_repo(parent: &Path) -> PathBuf {
    let source = parent.join("source");
    fs::create_dir(&source).unwrap();
    fixture_git(&source, &["init", "--initial-branch=trunk", "--template="]);
    fixture_commit(&source, "first");
    source
}

fn fixture_commit(path: &Path, contents: &str) -> String {
    fs::write(path.join("tracked.txt"), contents).unwrap();
    fixture_git(path, &["add", "tracked.txt"]);
    fixture_git(path, &["commit", "-m", contents]);
    fixture_git(path, &["rev-parse", "HEAD"])
}

fn json_success(output: Output) -> serde_json::Value {
    let text = expect_success(output);
    serde_json::from_str(&text).unwrap_or_else(|err| panic!("{err}: {text}"))
}

fn git_url(path: &Path) -> String {
    let path = path.to_str().unwrap().replace('\\', "/");
    if path.starts_with('/') {
        format!("file://{path}")
    } else {
        format!("file:///{path}")
    }
}

#[test]
fn workspace_skill_opens_latest_local_branch_without_touching_original() {
    let fixture = Project::new();
    for (profile, entrypoint) in [
        (".codex", "AGENTS.md"),
        (".claude", "CLAUDE.md"),
        (".gemini", "GEMINI.md"),
    ] {
        fixture.native(profile);
        expect_success(fixture.run(&["setup", "--apply", "--agent", &profile[1..]]));
        let instructions = text_at(&fixture.0.join("test-home").join(profile).join(entrypoint));
        assert!(instructions.contains("sleek workspace skill"));
    }
    let skill = expect_success(fixture.run(&["workspace", "skill"]));
    assert!(skill.contains("sleek project list --json"));
    assert!(skill.contains("sleek workspace open <project-id> <task-id> --json"));

    let source = fixture_repo(&fixture.0);
    let first = fixture_git(&source, &["rev-parse", "HEAD"]);
    let add = [
        "project",
        "add",
        "demo",
        "--description",
        "Fixture",
        "--local",
        source.to_str().unwrap(),
        "--branch",
        "trunk",
        "--json",
    ];
    assert_eq!(json_success(fixture.run(&add))["id"], "demo");
    assert!(!fixture.run(&add).status.success());
    let list = json_success(fixture.run(&["project", "list", "--json"]));
    assert_eq!(list["projects"][0]["description"], "Fixture");

    let old = json_success(fixture.run(&["workspace", "open", "demo", "old", "--json"]));
    let old_path = Path::new(old["path"].as_str().unwrap());
    assert_eq!(
        old_path,
        fixture
            .0
            .join("test-home/.sleek/sandbox/worktrees/demo/old")
    );
    assert_eq!(fixture_git(old_path, &["rev-parse", "HEAD"]), first);
    assert_eq!(old["branch"], "sleek/old");
    assert!(!fixture
        .run(&["workspace", "open", "demo", "old", "--json"])
        .status
        .success());
    assert!(!fixture
        .run(&["workspace", "open", "demo", "../outside", "--json"])
        .status
        .success());

    let second = fixture_commit(&source, "next");
    fixture_git(&source, &["checkout", "-b", "other"]);
    fixture_commit(&source, "different-branch");
    fs::write(source.join("tracked.txt"), "dirty source").unwrap();
    let new = json_success(fixture.run(&["workspace", "open", "demo", "new", "--json"]));
    let new_path = Path::new(new["path"].as_str().unwrap());
    assert_eq!(fixture_git(new_path, &["rev-parse", "HEAD"]), second);
    assert_eq!(fixture_git(old_path, &["rev-parse", "HEAD"]), first);
    assert_eq!(text_at(&source.join("tracked.txt")), "dirty source");
    assert_eq!(fixture_git(&source, &["branch", "--show-current"]), "other");
    let home = fixture.0.join("test-home/.sleek/sandbox");
    assert!(home.join("projects.toml").is_file());
    assert!(!home.join("state").exists());
}

#[test]
fn workspace_remote_follows_remote_default_and_refuses_stale_fallback() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    let bare = fixture.0.join("remote.git");
    fixture_git(
        &fixture.0,
        &[
            "clone",
            "--bare",
            source.to_str().unwrap(),
            bare.to_str().unwrap(),
        ],
    );
    let url = git_url(&bare);
    json_success(fixture.run(&[
        "project",
        "add",
        "remote",
        "--description",
        "Remote fixture",
        "--remote",
        &url,
        "--json",
    ]));
    let initial = json_success(fixture.run(&["workspace", "open", "remote", "first", "--json"]));
    assert_eq!(
        text_at(&Path::new(initial["path"].as_str().unwrap()).join("tracked.txt")),
        "first"
    );

    fixture_git(&source, &["checkout", "-b", "next"]);
    let second = fixture_commit(&source, "new default");
    fixture_git(&source, &["push", bare.to_str().unwrap(), "next"]);
    fixture_git(&bare, &["symbolic-ref", "HEAD", "refs/heads/next"]);
    let new = json_success(fixture.run(&["workspace", "open", "remote", "second", "--json"]));
    assert_eq!(
        fixture_git(
            Path::new(new["path"].as_str().unwrap()),
            &["rev-parse", "HEAD"]
        ),
        second
    );

    fs::rename(&bare, fixture.0.join("offline.git")).unwrap();
    let failed = fixture.run(&["workspace", "open", "remote", "third", "--json"]);
    assert!(!failed.status.success());
    let error: serde_json::Value = serde_json::from_slice(&failed.stdout).unwrap();
    assert_eq!(error["error"]["code"], "workspace_request_failed");
    assert!(!fixture
        .0
        .join("test-home/.sleek/sandbox/worktrees/remote/third")
        .exists());
}

fn register_fixture(fixture: &Project, source: &Path) {
    json_success(fixture.run(&[
        "project",
        "add",
        "demo",
        "--description",
        "Fixture",
        "--local",
        source.to_str().unwrap(),
        "--branch",
        "trunk",
        "--json",
    ]));
}

fn workspace_fixture(fixture: &Project, task: &str) -> (PathBuf, PathBuf) {
    let opened = json_success(fixture.run(&["workspace", "open", "demo", task, "--json"]));
    (
        PathBuf::from(opened["path"].as_str().unwrap()),
        PathBuf::from(opened["scratch"].as_str().unwrap()),
    )
}

fn workspace_close_blocked(fixture: &Project, task: &str, error_text: &str) {
    let output = fixture.run(&["workspace", "close", "demo", task, "--json"]);
    assert!(!output.status.success());
    let error: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let message = error["error"]["message"].as_str().unwrap();
    assert!(message.contains(error_text), "{message}");
}

#[test]
fn workspace_close_previews_then_removes_git_link_and_owned_scratch() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    register_fixture(&fixture, &source);
    let (path, scratch) = workspace_fixture(&fixture, "draft-task");
    let control = PathBuf::from(fixture_git(&path, &["rev-parse", "--absolute-git-dir"]));
    fs::write(scratch.join("design-notes.md"), "disposable").unwrap();
    fixture_git(&path, &["add", "."]);
    assert!(fixture_git(&path, &["diff", "--cached", "--name-only"]).is_empty());
    fs::write(source.join("tracked.txt"), "dirty source").unwrap();

    let rows = json_success(fixture.run(&["workspace", "list", "--json"]));
    assert_eq!(rows["workspaces"][0]["task"], "draft-task");
    assert_eq!(rows["workspaces"][0]["branch"], "sleek/draft-task");
    assert_eq!(rows["workspaces"][0]["locked"], false);
    let preview = json_success(fixture.run(&[
        "workspace",
        "close",
        "demo",
        "draft-task",
        "--dry-run",
        "--json",
    ]));
    assert_eq!(preview["status"], "ready");
    assert_eq!(preview["discard_scratch"], true);
    assert!(scratch.join("design-notes.md").is_file());
    assert!(control.is_dir());

    let closed = json_success(fixture.run(&["workspace", "close", "demo", "draft-task", "--json"]));
    assert_eq!(closed["status"], "closed");
    assert_eq!(closed["branch_kept"], true);
    assert!(!path.exists());
    assert!(!control.exists());
    let repo = fixture.0.join("test-home/.sleek/sandbox/projects/demo");
    assert_eq!(
        fixture_git(&repo, &["branch", "--list", "sleek/draft-task"]),
        "sleek/draft-task"
    );
    let empty = json_success(fixture.run(&["workspace", "list", "demo", "--json"]));
    assert_eq!(empty["workspaces"], serde_json::json!([]));
    assert_eq!(text_at(&source.join("tracked.txt")), "dirty source");
}

#[test]
fn workspace_close_protects_ignored_untracked_and_tracked_files() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    fs::write(source.join(".gitignore"), "ignored-local-note.txt\n").unwrap();
    fixture_git(&source, &["add", ".gitignore"]);
    fixture_git(&source, &["commit", "-m", "ignore local note"]);
    register_fixture(&fixture, &source);
    let (path, scratch) = workspace_fixture(&fixture, "protected");
    fs::write(
        scratch.join("generated.txt"),
        "disposable only on successful close",
    )
    .unwrap();
    let control = PathBuf::from(fixture_git(&path, &["rev-parse", "--absolute-git-dir"]));
    let user_note = path.join("ignored-local-note.txt");
    fs::write(&user_note, "user note").unwrap();
    assert!(fixture_git(&path, &["status", "--porcelain"]).is_empty());
    workspace_close_blocked(&fixture, "protected", "ignored or untracked");
    assert_eq!(text_at(&user_note), "user note");
    assert!(control.is_dir() && path.join(".git").is_file() && scratch.is_dir());
    fs::remove_file(user_note).unwrap();
    fs::write(path.join("new.txt"), "untracked source").unwrap();
    workspace_close_blocked(&fixture, "protected", "ignored or untracked");
    fs::remove_file(path.join("new.txt")).unwrap();
    fs::write(path.join("tracked.txt"), "work in progress").unwrap();
    workspace_close_blocked(&fixture, "protected", "modified tracked files");
    assert_eq!(text_at(&path.join("tracked.txt")), "work in progress");
    assert!(control.is_dir() && path.join(".git").is_file() && scratch.is_dir());
}

#[test]
fn workspace_close_protects_locked_worktrees_and_unshared_commits() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    register_fixture(&fixture, &source);
    let (path, _) = workspace_fixture(&fixture, "lock-me");
    let repo = fixture.0.join("test-home/.sleek/sandbox/projects/demo");
    fixture_git(&repo, &["worktree", "lock", path.to_str().unwrap()]);
    let rows = json_success(fixture.run(&["workspace", "list", "demo", "--json"]));
    assert_eq!(rows["workspaces"][0]["locked"], true);
    workspace_close_blocked(&fixture, "lock-me", "locked");
    fixture_git(&repo, &["worktree", "unlock", path.to_str().unwrap()]);
    let committed = fixture_commit(&path, "committed only in this task");
    workspace_close_blocked(&fixture, "lock-me", "not reachable");
    assert_eq!(fixture_git(&path, &["rev-parse", "HEAD"]), committed);
    assert!(path.join(".git").is_file());

    // Integrate without deleting the task branch; the next open refreshes the
    // baseline from the registered local repository. No provider is involved.
    fixture_git(&source, &["fetch", repo.to_str().unwrap(), "sleek/lock-me"]);
    fixture_git(&source, &["merge", "--ff-only", "FETCH_HEAD"]);
    workspace_fixture(&fixture, "refresh-baseline");
    json_success(fixture.run(&["workspace", "close", "demo", "lock-me", "--json"]));
    assert!(!path.exists());
    assert_eq!(
        fixture_git(&repo, &["rev-parse", "refs/heads/sleek/lock-me"]),
        committed
    );
}

#[test]
fn workspace_uses_no_scratch_if_the_repository_owns_that_path() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    fs::create_dir_all(source.join(".sleek/scratch")).unwrap();
    fs::write(
        source.join(".sleek/scratch/tracked.txt"),
        "source deliverable",
    )
    .unwrap();
    fixture_git(&source, &["add", ".sleek/scratch"]);
    fixture_git(&source, &["commit", "-m", "project-owned scratch route"]);
    register_fixture(&fixture, &source);
    let opened = json_success(fixture.run(&["workspace", "open", "demo", "collision", "--json"]));
    assert!(opened["scratch"].is_null());
    let path = Path::new(opened["path"].as_str().unwrap());
    assert!(!path.join(".sleek/scratch/.gitignore").exists());
    assert_eq!(
        text_at(&path.join(".sleek/scratch/tracked.txt")),
        "source deliverable"
    );
    fs::write(path.join(".sleek/scratch/extra.txt"), "protected untracked").unwrap();
    workspace_close_blocked(&fixture, "collision", "outside owned scratch");
    assert!(path.join(".git").is_file());
}

#[test]
fn workspace_close_refuses_a_task_path_linked_to_another_repository() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    register_fixture(&fixture, &source);
    let (path, _) = workspace_fixture(&fixture, "wrong-link");
    let git_link = path.join(".git");
    fs::write(
        &git_link,
        format!("gitdir: {}\n", source.join(".git").display()),
    )
    .unwrap();
    workspace_close_blocked(&fixture, "wrong-link", "outside its managed repository");
    assert!(git_link.is_file());
    assert_eq!(text_at(&source.join("tracked.txt")), "first");
}

#[test]
fn workspace_close_unshared_acknowledgement_cannot_bypass_file_protection() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    register_fixture(&fixture, &source);
    let (path, _) = workspace_fixture(&fixture, "only-local");
    let tip = fixture_commit(&path, "unshared");
    let preview = json_success(fixture.run(&[
        "workspace",
        "close",
        "demo",
        "only-local",
        "--keep-unshared",
        "--dry-run",
        "--json",
    ]));
    assert_eq!(preview["unshared_history"], true);
    let outside = path.join("user-file.txt");
    fs::write(&outside, "do not discard").unwrap();
    let blocked = fixture.run(&[
        "workspace",
        "close",
        "demo",
        "only-local",
        "--keep-unshared",
    ]);
    assert!(!blocked.status.success());
    assert_eq!(text_at(&outside), "do not discard");
    assert!(path.join(".git").is_file());
    fs::remove_file(outside).unwrap();
    let closed = json_success(fixture.run(&[
        "workspace",
        "close",
        "demo",
        "only-local",
        "--keep-unshared",
        "--json",
    ]));
    assert_eq!(closed["unshared_history"], true);
    assert!(!path.exists());
    let repo = fixture.0.join("test-home/.sleek/sandbox/projects/demo");
    assert_eq!(
        fixture_git(&repo, &["rev-parse", "refs/heads/sleek/only-local"]),
        tip
    );
}

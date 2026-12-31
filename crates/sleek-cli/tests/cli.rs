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
            .env_remove("SLEEK_OBSERVABILITY")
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
fn native_inventory_does_not_execute_binaries_or_grant_permissions() {
    let project = Project::new();
    let bin = project.native("bin");
    #[cfg(windows)]
    let cli = bin.join("claude.cmd");
    #[cfg(not(windows))]
    let cli = bin.join("claude");
    fs::write(&cli, "not a binary or a script").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
    }
    #[cfg(target_os = "macos")]
    {
        let bundled = project.native("Applications/ChatGPT.app/Contents/Resources/codex-cli/bin");
        fs::write(bundled.join("codex"), "contents not executed").unwrap();
    }
    let run = |args: &[&str]| {
        expect_success(
            project
                .command()
                .env("PATH", &bin)
                .args(args)
                .output()
                .unwrap(),
        )
    };
    for output in [run(&["setup", "--dry-run"]), run(&["doctor"])] {
        assert!(output.contains("claude CLI on PATH:"));
        assert!(output.contains("claude commit permission: not verified"));
        assert!(output.contains("gemini runtime: not detected in checked locations"));
        assert!(!output.contains("codex CLI on PATH:"));
        #[cfg(target_os = "macos")]
        assert!(output
            .lines()
            .any(|line| line.starts_with("codex desktop app: ")
                && line.ends_with("test-home/Applications/ChatGPT.app")));
    }
    assert!(!project.0.join("test-home/.sleek").exists());
    assert!(!project.0.join("test-home/.claude").exists());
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
    assert!(
        output.status.success(),
        "stderr: {}\nstdout: {}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let text = String::from_utf8(output.stdout).unwrap();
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
        assert!(instructions.contains("list, preview, or close Sleek workspaces"));
        assert!(instructions.contains("ordinary read-only repository questions"));
        assert!(instructions.contains("use a pinned inspection"));
    }
    let skill = expect_success(fixture.run(&["workspace", "skill"]));
    assert!(skill.contains("sleek project list --json"));
    assert!(skill.contains("sleek workspace open <project-id> <task-id> --json"));
    assert!(skill.contains("sleek project inspect <project-id> --json"));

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

fn workspace_fixture(fixture: &Project, task: &str) -> PathBuf {
    let opened = json_success(fixture.run(&["workspace", "open", "demo", task, "--json"]));
    assert!(opened.get("scratch").is_none());
    PathBuf::from(opened["path"].as_str().unwrap())
}

fn workspace_close_blocked(fixture: &Project, task: &str, error_text: &str) {
    let output = fixture.run(&["workspace", "close", "demo", task, "--json"]);
    assert!(!output.status.success());
    let error: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let message = error["error"]["message"].as_str().unwrap();
    assert!(message.contains(error_text), "{message}");
}

#[test]
fn workspace_close_previews_then_removes_git_link_and_checkout() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    register_fixture(&fixture, &source);
    let path = workspace_fixture(&fixture, "draft-task");
    let control = PathBuf::from(fixture_git(&path, &["rev-parse", "--absolute-git-dir"]));
    assert!(!path.join(".sleek").exists());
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
    assert_eq!(text_at(&path.join("tracked.txt")), "first");
    assert!(path.join(".git").is_file());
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
fn workspace_titles_follow_the_checkout_without_changing_identity() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    register_fixture(&fixture, &source);
    let task = workspace_fixture(&fixture, "named");
    workspace_fixture(&fixture, "legacy");
    let rows = || json_success(fixture.run(&["workspace", "list", "demo", "--json"]));
    let set = |title: &str| fixture.run(&["workspace", "title", "demo", "named", title, "--json"]);
    let before = rows();
    assert!(before["workspaces"][0].get("title").is_none());
    assert!(before["workspaces"][1].get("title").is_none());
    assert_eq!(json_success(set("초안 보호"))["title"], "초안 보호");
    assert_eq!(
        json_success(set("검토한 파일만 커밋"))["title"],
        "검토한 파일만 커밋"
    );
    assert!(!set("bad\nline").status.success());
    assert!(!set(&"a".repeat(257)).status.success());
    let mut titled = rows();
    assert_eq!(titled["workspaces"][1]["title"], "검토한 파일만 커밋");
    titled["workspaces"][1]
        .as_object_mut()
        .unwrap()
        .remove("title");
    assert_eq!(titled, before);
    assert!(
        expect_success(fixture.run(&["workspace", "list", "demo"])).contains("검토한 파일만 커밋")
    );
    assert_eq!(fixture_git(&task, &["status", "--porcelain"]), "");
    fs::write(task.join("draft.txt"), "preserve").unwrap();
    let blocked = fixture.run(&["workspace", "close", "demo", "named", "--json"]);
    assert!(!blocked.status.success());
    assert_eq!(rows()["workspaces"][1]["title"], "검토한 파일만 커밋");
    assert_eq!(text_at(&task.join("draft.txt")), "preserve");
    fs::remove_file(task.join("draft.txt")).unwrap();
    let control = PathBuf::from(fixture_git(&task, &["rev-parse", "--absolute-git-dir"]));
    let cache = control.join("sleek-title");
    fs::write(&cache, [0xff]).unwrap();
    assert_eq!(rows(), before);
    json_success(set("정리 전 제목"));
    let closed = json_success(fixture.run(&["workspace", "close", "demo", "named", "--json"]));
    assert_eq!(closed["branch_kept"], true);
    assert!(!control.exists());
    assert_eq!(
        rows()["workspaces"],
        serde_json::json!([before["workspaces"][0]])
    );
}

#[test]
fn setup_previews_consent_only_for_a_named_workspace_without_applying_it() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    register_fixture(&fixture, &source);
    let path = workspace_fixture(&fixture, "selected");
    let bin = fixture.native("host-bin");
    #[cfg(windows)]
    let codex = bin.join("codex.cmd");
    #[cfg(not(windows))]
    let codex = bin.join("codex");
    #[cfg(windows)]
    let claude = bin.join("claude.cmd");
    #[cfg(not(windows))]
    let claude = bin.join("claude");
    for executable in [codex, claude] {
        fs::write(&executable, "this executable must not be run").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        }
    }
    let mut paths = vec![bin];
    paths.extend(
        std::env::var_os("PATH")
            .iter()
            .flat_map(std::env::split_paths),
    );
    let path_env = std::env::join_paths(paths).unwrap();
    let home = fixture.0.join("test-home");
    let no_task = expect_success(fixture.run(&["setup", "--dry-run"]));
    assert!(no_task.contains("deferred until a managed workspace is selected"));

    let command = |args: &[&str]| {
        fixture
            .command()
            .env("PATH", &path_env)
            .args(args)
            .output()
            .unwrap()
    };
    let preview = expect_success(command(&[
        "setup",
        "--dry-run",
        "--agent",
        "codex",
        "--workspace",
        "demo",
        "selected",
    ]));
    assert!(preview.contains("codex CLI on PATH:"));
    assert!(preview.contains("Commit target: refs/heads/sleek/selected"));
    assert!(preview.contains("Host consent: not checked; commit permission: not verified"));
    assert!(preview.contains("one-time approval"));
    assert!(!preview.contains("Shared Git storage"));

    let claude_preview = expect_success(command(&[
        "setup",
        "--dry-run",
        "--agent",
        "claude",
        "--workspace",
        "demo",
        "selected",
    ]));
    assert!(claude_preview.contains("claude CLI on PATH:"));
    assert!(claude_preview.contains("one-time approval"));
    assert!(claude_preview.contains("share it across worktrees of this repository"));
    assert!(claude_preview.contains("does not grant Git filesystem access"));
    assert_eq!(text_at(&path.join("tracked.txt")), "first");
    assert!(!home.join(".codex").exists());
    assert!(!home.join(".claude").exists());
    assert!(!home.join(".sleek/attachments.v1").exists());

    let apply = command(&[
        "setup",
        "--apply",
        "--agent",
        "codex",
        "--workspace",
        "demo",
        "selected",
    ]);
    assert!(!apply.status.success());
    assert!(!home.join(".sleek/workflow.md").exists());
    let unknown = command(&[
        "setup",
        "--dry-run",
        "--agent",
        "codex",
        "--workspace",
        "demo",
        "missing",
    ]);
    assert!(!unknown.status.success());
    assert!(!String::from_utf8_lossy(&unknown.stdout).contains("Commit target:"));
}

#[test]
fn workspace_doctor_reports_the_named_task_without_granting_or_writing() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    register_fixture(&fixture, &source);
    let a = workspace_fixture(&fixture, "inspect-a");
    let b = workspace_fixture(&fixture, "inspect-b");
    let external_index = fixture.0.join("ambient-index");
    fs::write(a.join("tracked.txt"), "not staged").unwrap();

    let inspect = |task: &str| {
        json_success(
            fixture
                .command()
                .env("GIT_INDEX_FILE", &external_index)
                .args(["doctor", "--workspace", "demo", task, "--json"])
                .output()
                .unwrap(),
        )
    };
    let path = |row: &serde_json::Value, field: &str| PathBuf::from(row[field].as_str().unwrap());
    let expected_index =
        PathBuf::from(fixture_git(&a, &["rev-parse", "--absolute-git-dir"])).join("index");
    let before = fs::read(&expected_index).unwrap();
    let first = inspect("inspect-a");
    let second = inspect("inspect-b");
    assert_eq!(first["commit_permission"], "not_verified");
    assert_eq!(first["task_ref"], "refs/heads/sleek/inspect-a");
    assert_eq!(path(&first, "checkout"), a.canonicalize().unwrap());
    assert_eq!(path(&second, "checkout"), b.canonicalize().unwrap());
    assert_eq!(
        path(&first, "index"),
        expected_index.canonicalize().unwrap()
    );
    assert_ne!(first["task_git_dir"], second["task_git_dir"]);
    assert_eq!(first["shared_git_dir"], second["shared_git_dir"]);
    assert_eq!(fs::read(expected_index).unwrap(), before);
    assert_eq!(text_at(&a.join("tracked.txt")), "not staged");
    assert!(!external_index.exists());

    fixture_git(&b, &["checkout", "--detach"]);
    let refused = fixture.run(&["doctor", "--workspace", "demo", "inspect-b", "--json"]);
    assert!(!refused.status.success());
    assert!(!String::from_utf8_lossy(&refused.stdout).contains("shared_git_dir"));
}

#[test]
fn workspace_close_accepts_an_exact_squash_snapshot_but_keeps_the_task_history() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    register_fixture(&fixture, &source);
    let path = workspace_fixture(&fixture, "squashed");
    fixture_commit(&path, "intermediate");
    let tip = fixture_commit(&path, "final");
    let squash = fixture_commit(&source, "final");
    assert_ne!(tip, squash);
    workspace_close_blocked(&fixture, "squashed", "not reachable");
    let managed = fixture.0.join("test-home/.sleek/sandbox/projects/demo");
    let cached = fixture_git(&managed, &["rev-parse", "refs/heads/sleek-base"]);
    let snapshot = json_success(fixture.run(&["project", "inspect", "demo", "--json"]));
    assert_eq!(snapshot["commit"], squash);
    assert_eq!(
        fixture_git(&managed, &["rev-parse", "refs/heads/sleek-base"]),
        cached
    );
    let listed = json_success(fixture.run(&["workspace", "list", "demo", "--json"]));
    let moved = source.with_extension("unavailable");
    fs::rename(&source, &moved).unwrap();
    assert!(!fixture
        .run(&["project", "inspect", "demo", "--refresh", "--json"])
        .status
        .success());
    assert_eq!(
        fixture_git(&managed, &["rev-parse", "refs/heads/sleek-base"]),
        cached
    );
    fs::rename(&moved, &source).unwrap();
    let refreshed =
        json_success(fixture.run(&["project", "inspect", "demo", "--refresh", "--json"]));
    assert_eq!(refreshed["commit"], squash);
    assert_eq!(refreshed["workspace_baseline_updated"], true);
    assert_eq!(
        json_success(fixture.run(&["workspace", "list", "demo", "--json"])),
        listed
    );
    let preview = json_success(fixture.run(&[
        "workspace",
        "close",
        "demo",
        "squashed",
        "--dry-run",
        "--json",
    ]));
    assert_eq!(preview["equivalent_snapshot"], true);
    assert_eq!(preview["unshared_history"], true);
    assert!(path.join(".git").is_file());

    let plain =
        expect_success(fixture.run(&["workspace", "close", "demo", "squashed", "--dry-run"]));
    assert!(plain.contains("would remove workspace"));
    assert!(plain.contains("would keep local branch sleek/squashed"));
    assert!(plain.contains("original task tip is not reachable from it"));
    assert!(plain.contains("Other refs were not checked."));

    fs::write(path.join("local.txt"), "keep").unwrap();
    workspace_close_blocked(&fixture, "squashed", "ignored or untracked");
    fs::remove_file(path.join("local.txt")).unwrap();

    let closed = json_success(fixture.run(&["workspace", "close", "demo", "squashed", "--json"]));
    assert_eq!(closed["equivalent_snapshot"], true);
    assert_eq!(closed["branch_kept"], true);
    assert!(!path.exists());
    assert_eq!(
        fixture_git(&managed, &["rev-parse", "refs/heads/sleek/squashed"]),
        tip
    );
}

#[test]
fn workspace_close_protects_ignored_untracked_and_tracked_files() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    fs::write(source.join(".gitignore"), "ignored-local-note.txt\n").unwrap();
    fixture_git(&source, &["add", ".gitignore"]);
    fixture_git(&source, &["commit", "-m", "ignore local note"]);
    register_fixture(&fixture, &source);
    let path = workspace_fixture(&fixture, "protected");
    let control = PathBuf::from(fixture_git(&path, &["rev-parse", "--absolute-git-dir"]));
    let user_note = path.join("ignored-local-note.txt");
    fs::write(&user_note, "user note").unwrap();
    assert!(fixture_git(&path, &["status", "--porcelain"]).is_empty());
    workspace_close_blocked(&fixture, "protected", "ignored or untracked");
    assert_eq!(text_at(&user_note), "user note");
    assert!(control.is_dir() && path.join(".git").is_file());
    fs::remove_file(user_note).unwrap();
    fs::write(path.join("new.txt"), "untracked source").unwrap();
    workspace_close_blocked(&fixture, "protected", "ignored or untracked");
    fs::remove_file(path.join("new.txt")).unwrap();
    fs::write(path.join("tracked.txt"), "work in progress").unwrap();
    workspace_close_blocked(&fixture, "protected", "modified tracked files");
    assert_eq!(text_at(&path.join("tracked.txt")), "work in progress");
    assert!(control.is_dir() && path.join(".git").is_file());
}

#[test]
fn workspace_close_protects_locked_worktrees_and_unshared_commits() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    register_fixture(&fixture, &source);
    let path = workspace_fixture(&fixture, "lock-me");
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
fn workspace_preserves_untracked_files_under_project_defined_paths() {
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
    assert!(opened.get("scratch").is_none());
    let path = Path::new(opened["path"].as_str().unwrap());
    assert!(!path.join(".sleek/scratch/.gitignore").exists());
    assert_eq!(
        text_at(&path.join(".sleek/scratch/tracked.txt")),
        "source deliverable"
    );
    fs::write(path.join(".sleek/scratch/extra.txt"), "protected untracked").unwrap();
    workspace_close_blocked(&fixture, "collision", "ignored or untracked");
    assert!(path.join(".git").is_file());
}

#[test]
fn workspace_close_reports_missing_project_worktree_root_without_pruning() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    register_fixture(&fixture, &source);
    let path = workspace_fixture(&fixture, "unavailable");
    let tip = fixture_git(&path, &["rev-parse", "HEAD"]);
    let control = PathBuf::from(fixture_git(&path, &["rev-parse", "--absolute-git-dir"]));
    let saved = fixture.0.join("unavailable-worktrees");
    fs::rename(path.parent().unwrap(), &saved).unwrap();

    let output = fixture.run(&[
        "workspace",
        "close",
        "demo",
        "unavailable",
        "--keep-unshared",
        "--json",
    ]);
    assert!(!output.status.success());
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["error"]["decision"], "blocked");
    assert_eq!(result["error"]["reason"], "missing_worktree");
    assert!(control.is_dir());
    assert!(saved.join("unavailable/.git").is_file());
    assert!(!path.parent().unwrap().exists());
    let repo = fixture.0.join("test-home/.sleek/sandbox/projects/demo");
    assert_eq!(
        fixture_git(&repo, &["rev-parse", "refs/heads/sleek/unavailable"]),
        tip
    );
}

#[test]
fn workspace_close_refuses_a_task_path_linked_to_another_repository() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    register_fixture(&fixture, &source);
    let path = workspace_fixture(&fixture, "wrong-link");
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
    let path = workspace_fixture(&fixture, "only-local");
    let control = PathBuf::from(fixture_git(&path, &["rev-parse", "--absolute-git-dir"]));
    let tip = fixture_commit(&path, "unshared");
    let close_with_trace = |case: &str, flags: &[&str]| {
        let trace = fixture.0.join(format!("{case}.jsonl"));
        let output = fixture
            .command()
            .env("SLEEK_OBSERVABILITY", "off")
            .env("GIT_TRACE2_EVENT", &trace)
            .args(["workspace", "close", "demo", "only-local"])
            .args(flags)
            .arg("--json")
            .output()
            .unwrap();
        let starts = text_at(&trace)
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .filter(|row| row["event"] == "start")
            .collect::<Vec<_>>();
        assert!(
            !starts.is_empty(),
            "trace must record real Git subprocesses"
        );
        let removals = starts
            .iter()
            .filter(|row| {
                row["argv"].as_array().is_some_and(|args| {
                    args.windows(2)
                        .any(|a| a[0] == "worktree" && a[1] == "remove")
                })
            })
            .count();
        (output, removals)
    };
    let body =
        |output: &Output| serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap();
    let (needs_ack, removals) = close_with_trace("unshared", &[]);
    assert!(!needs_ack.status.success());
    let refusal = body(&needs_ack);
    assert_eq!(refusal["error"]["code"], "workspace_request_failed");
    assert_eq!(refusal["error"]["decision"], "approval_required");
    assert_eq!(refusal["error"]["reason"], "unshared_commits");
    assert_eq!(removals, 0);
    assert!(control.is_dir() && path.join(".git").is_file());
    assert_eq!(fixture_git(&path, &["rev-parse", "HEAD"]), tip);

    let (preview, removals) = close_with_trace("preview", &["--keep-unshared", "--dry-run"]);
    let preview = json_success(preview);
    assert_eq!(preview["decision"], "allowed");
    assert_eq!(preview["status"], "ready");
    assert_eq!(preview["unshared_history"], true);
    assert_eq!(removals, 0);
    assert!(control.is_dir() && path.join(".git").is_file());

    let user_file = path.join("user-file.txt");
    fs::write(&user_file, "do not discard").unwrap();
    let (blocked, removals) = close_with_trace("dirty", &["--keep-unshared"]);
    assert!(!blocked.status.success());
    let refusal = body(&blocked);
    assert_eq!(refusal["error"]["decision"], "blocked");
    assert_eq!(refusal["error"]["reason"], "local_files");
    assert_eq!(removals, 0);
    assert_eq!(text_at(&user_file), "do not discard");
    assert!(control.is_dir() && path.join(".git").is_file());

    fs::remove_file(user_file).unwrap();
    let (closed, removals) = close_with_trace("apply", &["--keep-unshared"]);
    let closed = json_success(closed);
    assert_eq!(closed["decision"], "allowed");
    assert_eq!(closed["status"], "closed");
    assert_eq!(closed["unshared_history"], true);
    assert_eq!(removals, 1);
    assert!(!path.exists());
    assert!(!control.exists());
    let repo = fixture.0.join("test-home/.sleek/sandbox/projects/demo");
    assert_eq!(
        fixture_git(&repo, &["rev-parse", "refs/heads/sleek/only-local"]),
        tip
    );
}

#[test]
fn handoff_keeps_host_reports_separate_from_approval_and_rechecks_the_task_tip() {
    use std::io::Write;
    use std::process::Stdio;

    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    fs::write(source.join("spec.txt"), "Intro\noutput matches the spec\n").unwrap();
    fixture_git(&source, &["add", "spec.txt"]);
    fixture_git(&source, &["commit", "-m", "Agree on the criterion"]);
    let base = fixture_git(&source, &["rev-parse", "HEAD"]);
    register_fixture(&fixture, &source);
    let inspected = json_success(fixture.run(&["project", "inspect", "demo", "--json"]));
    assert_eq!(inspected["commit"], base);
    let path = workspace_fixture(&fixture, "handoff");
    let commit = fixture_commit(&path, "reviewed");
    let mut report = serde_json::json!({
        "project":"demo","task":"handoff","commit":commit,
        "criterion":"output matches the spec","check":"project smoke",
        "outcome":"passed","evidence":"run-1"
    });
    let send = |input: &serde_json::Value, extra: &[&str]| {
        let mut child = fixture
            .command()
            .args(["verify", "handoff", "demo", "handoff"])
            .args(extra)
            .arg("--json")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.to_string().as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    };
    let submit = |r: &serde_json::Value| send(r, &["--spec", &base, "spec.txt", "2"]);
    let missing = send(&report, &[]);
    assert!(!missing.status.success());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&missing.stdout).unwrap()["status"],
        "not_verified"
    );
    let unavailable = send(&report, &["--spec", &base, "missing.txt", "1"]);
    assert!(!unavailable.status.success());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&unavailable.stdout).unwrap()["spec_status"],
        "source_unavailable"
    );
    let result = json_success(submit(&report));
    assert_eq!(result["spec_status"], "matched");
    assert_eq!(result["spec"]["commit"], base);
    assert_eq!(result["authority"], "none");
    assert_eq!(result["status"], "reported_pass");
    assert_eq!(result["independent_verification"], "not_performed");
    assert_eq!(result["host_report"], report);
    let blocked = |input: &serde_json::Value| {
        let out = submit(input);
        assert!(!out.status.success());
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
    };
    report["outcome"] = "failed".into();
    assert_eq!(blocked(&report)["status"], "reported_failure");
    report["outcome"] = "passed".into();
    report["evidence"] = serde_json::Value::Null;
    assert_eq!(blocked(&report)["status"], "not_verified");
    report["evidence"] = "run-1".into();
    let next = fixture_commit(&path, "revised");
    let stale = blocked(&report);
    assert_eq!(stale["status"], "stale");
    assert_eq!(stale["task_head"], next);
    assert_eq!(stale["host_report"]["commit"], commit);
    fs::write(path.join("spec.txt"), "Intro\nweaker criterion\n").unwrap();
    fixture_git(&path, &["add", "spec.txt"]);
    fixture_git(&path, &["commit", "-m", "Change spec"]);
    report["commit"] = fixture_git(&path, &["rev-parse", "HEAD"]).into();
    let changed = blocked(&report);
    assert_eq!(changed["status"], "not_verified");
    assert_eq!(changed["spec_status"], "task_line_changed");
    report["criterion"] = "weaker criterion".into();
    assert_eq!(blocked(&report)["spec_status"], "criterion_mismatch");
    report["task"] = "another".into();
    let wrong = submit(&report);
    assert!(!wrong.status.success() && wrong.stdout.is_empty());
}

#[test]
fn verify_unchanged_reports_only_the_queried_managed_commit() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    register_fixture(&fixture, &source);
    let inspected = json_success(fixture.run(&["project", "inspect", "demo", "--json"]));
    let reference = inspected["commit"].as_str().unwrap();
    let path = workspace_fixture(&fixture, "proof");
    fs::write(path.join("notes.md"), "first candidate").unwrap();
    fixture_git(&path, &["add", "notes.md"]);
    fixture_git(&path, &["commit", "-m", "Change another file"]);
    let listed_head = || {
        let rows = json_success(fixture.run(&["workspace", "list", "demo", "--json"]));
        assert_eq!(rows["workspaces"][0]["task"], "proof");
        rows["workspaces"][0]["head"].as_str().unwrap().to_owned()
    };
    let candidate = listed_head();
    assert_eq!(candidate, fixture_git(&path, &["rev-parse", "HEAD"]));
    assert_ne!(candidate, reference);
    let verify = |task: &str, commit: &str, name: &str| {
        fixture.run(&[
            "verify",
            "unchanged",
            "demo",
            task,
            reference,
            commit,
            name,
            "--json",
        ])
    };
    let passed = json_success(verify("proof", &candidate, "tracked.txt"));
    assert_eq!(
        passed,
        serde_json::json!({
            "check": "unchanged-text-v1",
            "scope": "task_commit",
            "project": "demo",
            "task": "proof",
            "commit": candidate,
            "reference_commit": reference,
            "path": "tracked.txt",
            "outcome": "passed",
            "detail": null
        })
    );

    let text = fixture.run(&[
        "verify",
        "unchanged",
        "demo",
        "proof",
        reference,
        &candidate,
        "tracked.txt",
    ]);
    assert!(text.status.success());
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(text.contains(&format!("demo/proof at {candidate}")));
    assert!(text.contains(&format!(
        "path \"tracked.txt\", reference {reference} (committed text only)"
    )));

    fixture_git(
        &path,
        &["update-index", "--assume-unchanged", "tracked.txt"],
    );
    fs::write(path.join("tracked.txt"), "dirty but hidden").unwrap();
    assert!(fixture_git(&path, &["status", "--porcelain"]).is_empty());
    assert_eq!(
        json_success(verify("proof", &candidate, "tracked.txt")),
        passed
    );
    assert_eq!(text_at(&path.join("tracked.txt")), "dirty but hidden");

    fixture_git(
        &path,
        &["update-index", "--no-assume-unchanged", "tracked.txt"],
    );
    let changed = fixture_commit(&path, "different committed text");
    assert_eq!(listed_head(), changed);
    for (task, commit, file, expected) in [
        ("proof", changed.as_str(), "tracked.txt", "failed"),
        ("proof", candidate.as_str(), "tracked.txt", "not_verified"),
        (
            "not-a-task",
            changed.as_str(),
            "tracked.txt",
            "not_verified",
        ),
        ("proof", changed.as_str(), "missing.txt", "not_verified"),
    ] {
        let output = verify(task, commit, file);
        assert!(!output.status.success(), "{expected} must be nonzero");
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["outcome"], expected);
        assert_eq!(result["commit"], commit);
    }
    let restored = fixture_commit(&path, "first");
    assert_eq!(
        json_success(verify("proof", &restored, "tracked.txt"))["commit"],
        restored
    );
    assert_eq!(fixture_git(&source, &["rev-parse", "HEAD"]), reference);
    assert!(fixture_git(&source, &["status", "--porcelain"]).is_empty());
}

#[test]
fn workspace_expected_base_rejects_drift_without_changing_the_cleanup_baseline() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    register_fixture(&fixture, &source);
    let pin = json_success(fixture.run(&["project", "inspect", "demo", "--json"]));
    let first = pin["commit"].as_str().unwrap();
    let first_open = json_success(fixture.run(&[
        "workspace",
        "open",
        "demo",
        "first",
        "--expect-base",
        first,
        "--json",
    ]));
    let first_path = Path::new(first_open["path"].as_str().unwrap());
    assert_eq!(fixture_git(first_path, &["rev-parse", "HEAD"]), first);

    let second = fixture_commit(&source, "new baseline");
    let rejected = fixture.run(&[
        "workspace",
        "open",
        "demo",
        "next",
        "--expect-base",
        first,
        "--json",
    ]);
    assert!(!rejected.status.success());
    let rejection: serde_json::Value = serde_json::from_slice(&rejected.stdout).unwrap();
    let reason = rejection["error"]["message"].as_str().unwrap();
    assert!(reason.contains("workspace base changed"));
    assert!(reason.contains(first) && reason.contains(&second));
    let managed = fixture.0.join("test-home/.sleek/sandbox/projects/demo");
    assert_eq!(
        fixture_git(&managed, &["rev-parse", "refs/heads/sleek-base"]),
        first
    );
    assert!(fixture_git(&managed, &["branch", "--list", "sleek/next"]).is_empty());
    assert!(!first_path.parent().unwrap().join("next").exists());
    let listed = json_success(fixture.run(&["workspace", "list", "demo", "--json"]));
    assert_eq!(listed["workspaces"].as_array().unwrap().len(), 1);

    let renewed = json_success(fixture.run(&["project", "inspect", "demo", "--json"]));
    assert_eq!(renewed["commit"], second);
    let retry = json_success(fixture.run(&[
        "workspace",
        "open",
        "demo",
        "next",
        "--expect-base",
        &second,
        "--json",
    ]));
    assert_eq!(
        fixture_git(
            Path::new(retry["path"].as_str().unwrap()),
            &["rev-parse", "HEAD"]
        ),
        second
    );
    assert_eq!(fixture_git(&source, &["rev-parse", "HEAD"]), second);
    assert!(fixture_git(&source, &["status", "--porcelain"]).is_empty());
}

#[test]
fn project_decision_uses_only_the_explicit_reference_at_the_pinned_commit() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    fs::create_dir_all(source.join(".sleek/decisions")).unwrap();
    fs::create_dir_all(source.join("docs")).unwrap();
    let anchor = ".sleek/decisions/output.ref";
    fs::write(source.join(anchor), "docs/accepted.md\r\n").unwrap();
    fs::write(source.join("docs/accepted.md"), "Output: ready\n").unwrap();
    fixture_git(&source, &["add", "."]);
    fixture_git(&source, &["commit", "-m", "accept output contract"]);
    let baseline = fixture_git(&source, &["rev-parse", "HEAD"]);

    fs::write(source.join("docs/proposed.md"), "Output: accepted\n").unwrap();
    fs::write(
        source.join(".sleek/decisions/ambiguous.ref"),
        "docs/accepted.md\ndocs/proposed.md\n",
    )
    .unwrap();
    fs::write(
        source.join(".sleek/decisions/escape.ref"),
        "../outside.md\n",
    )
    .unwrap();
    fs::write(
        source.join(".sleek/decisions/broken.ref"),
        "docs/absent.md\n",
    )
    .unwrap();
    fixture_git(&source, &["add", "."]);
    fixture_git(
        &source,
        &["commit", "-m", "add proposal and bad decision references"],
    );
    let latest = fixture_git(&source, &["rev-parse", "HEAD"]);
    fs::write(source.join(anchor), "docs/proposed.md\n").unwrap();

    register_fixture(&fixture, &source);
    let pin = json_success(fixture.run(&["project", "inspect", "demo", "--json"]));
    assert_eq!(pin["commit"], latest);
    for commit in [&baseline, &latest] {
        let choice =
            json_success(fixture.run(&["project", "decision", "demo", commit, "output", "--json"]));
        assert_eq!(
            choice,
            serde_json::json!({
                "project": "demo",
                "commit": commit,
                "decision": "output",
                "anchor": anchor,
                "path": "docs/accepted.md",
                "text": "Output: ready\n"
            })
        );
    }
    for (key, reason) in [
        ("missing", "cannot resolve accepted decision"),
        ("ambiguous", "exactly one repository-relative path"),
        ("escape", "invalid target"),
        ("broken", "cannot read the accepted document"),
    ] {
        let denied = fixture.run(&["project", "decision", "demo", &latest, key, "--json"]);
        assert!(!denied.status.success(), "{key} unexpectedly resolved");
        let denial: serde_json::Value = serde_json::from_slice(&denied.stdout).unwrap();
        let message = denial["error"]["message"].as_str().unwrap();
        assert!(message.contains(reason), "{key}: {message}");
        assert_eq!(denial["error"]["next"], "confirm_decision");
        assert!(denial.get("text").is_none());
    }
    let unknown = "f".repeat(latest.len());
    let unavailable = fixture.run(&["project", "decision", "demo", &unknown, "output", "--json"]);
    assert!(!unavailable.status.success());
    let denial: serde_json::Value = serde_json::from_slice(&unavailable.stdout).unwrap();
    assert_eq!(denial["error"]["next"], "inspect_project");
    assert!(denial.get("text").is_none());
    assert_eq!(text_at(&source.join(anchor)), "docs/proposed.md\n");
    assert!(!fixture
        .0
        .join("test-home/.sleek/sandbox/worktrees")
        .exists());
}

#[test]
fn project_inspection_pins_git_snapshots_without_checkouts() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    fs::write(
        source.join("tracked.txt"),
        "snapshot A\nneedle[1]\nneedlee\n",
    )
    .unwrap();
    fs::write(source.join("other file.txt"), "second needle[1]\n").unwrap();
    fs::write(source.join("binary.dat"), b"needle[1]\0").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("needle[1]", source.join("link.txt")).unwrap();
    fixture_git(&source, &["add", "."]);
    fixture_git(&source, &["commit", "-m", "snapshot A"]);
    let first = fixture_git(&source, &["rev-parse", "HEAD"]);
    register_fixture(&fixture, &source);

    assert!(!fixture
        .run(&["project", "read", "demo", &first, "tracked.txt", "--json"])
        .status
        .success());
    let pin = json_success(fixture.run(&["project", "inspect", "demo", "--json"]));
    assert_eq!(pin["project"], "demo");
    assert_eq!(pin["commit"], first);
    assert!(!fixture
        .run(&["project", "read", "demo", &first, "binary.dat", "--json"])
        .status
        .success());
    #[cfg(unix)]
    assert!(!fixture
        .run(&["project", "read", "demo", &first, "link.txt", "--json"])
        .status
        .success());

    let second = fixture_commit(&source, "snapshot B");
    fixture_git(&source, &["checkout", "-b", "unrelated-checkout"]);
    fs::write(source.join("tracked.txt"), "uncommitted local edit").unwrap();
    fs::write(fixture.0.join("tracked.txt"), "unrelated working directory").unwrap();

    let new_pin = json_success(fixture.run(&["project", "inspect", "demo", "--json"]));
    assert_eq!(new_pin["commit"], second);
    for (commit, expected) in [
        (first.as_str(), "snapshot A\nneedle[1]\nneedlee\n"),
        (second.as_str(), "snapshot B"),
    ] {
        let read = json_success(fixture.run(&[
            "project",
            "read",
            "demo",
            commit,
            "tracked.txt",
            "--json",
        ]));
        assert_eq!(read["project"], "demo");
        assert_eq!(read["commit"], commit);
        assert_eq!(read["path"], "tracked.txt");
        assert_eq!(read["text"], expected);
    }
    let search =
        json_success(fixture.run(&["project", "search", "demo", &first, "needle[1]", "--json"]));
    let matches = search["matches"].as_array().unwrap();
    assert_eq!(matches.len(), 2);
    assert!(matches.iter().any(|row| {
        row["path"] == "tracked.txt" && row["line"] == 2 && row["text"] == "needle[1]"
    }));
    assert!(matches.iter().any(|row| {
        row["path"] == "other file.txt" && row["line"] == 1 && row["text"] == "second needle[1]"
    }));
    assert_eq!(search["commit"], first);
    assert_eq!(search["truncated"], false);
    let limited = json_success(fixture.run(&[
        "project",
        "search",
        "demo",
        &first,
        "needle[1]",
        "--limit",
        "1",
        "--json",
    ]));
    assert_eq!(limited["matches"].as_array().unwrap().len(), 1);
    assert_eq!(limited["truncated"], true);

    assert_eq!(
        text_at(&source.join("tracked.txt")),
        "uncommitted local edit"
    );
    assert_eq!(
        fixture_git(&source, &["branch", "--show-current"]),
        "unrelated-checkout"
    );
    let worktrees = json_success(fixture.run(&["workspace", "list", "demo", "--json"]));
    assert_eq!(worktrees["workspaces"], serde_json::json!([]));
    let home = fixture.0.join("test-home/.sleek/sandbox");
    assert!(!home.join("worktrees/demo").exists());
    assert!(!home.join("state").exists());

    // A history rewrite drops commits that are no longer reachable from the
    // current inspection head. Even if Git still has their objects, never
    // substitute a stale commit or silently read from the rewritten baseline.
    fixture_git(&source, &["checkout", "--force", "--orphan", "rewrite"]);
    let third = fixture_commit(&source, "unrelated snapshot C");
    fixture_git(&source, &["update-ref", "refs/heads/trunk", &third]);
    let rewritten = json_success(fixture.run(&["project", "inspect", "demo", "--json"]));
    assert_eq!(rewritten["commit"], third);
    for commit in [first.as_str(), second.as_str()] {
        let unavailable =
            fixture.run(&["project", "read", "demo", commit, "tracked.txt", "--json"]);
        assert!(!unavailable.status.success());
        let body: serde_json::Value = serde_json::from_slice(&unavailable.stdout).unwrap();
        assert!(body.get("text").is_none());
    }
}

#[test]
fn project_inspection_rejects_escapes_and_stale_refreshes() {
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
    json_success(fixture.run(&[
        "project",
        "add",
        "remote",
        "--description",
        "Offline fixture",
        "--remote",
        &git_url(&bare),
        "--json",
    ]));
    let pin = json_success(fixture.run(&["project", "inspect", "remote", "--json"]));
    let pinned = pin["commit"].as_str().unwrap();
    let unavailable = "f".repeat(pinned.len());
    for args in [
        vec!["project", "inspect", "unknown"],
        vec!["project", "read", "unknown", pinned, "tracked.txt"],
        vec!["project", "read", "remote", "HEAD", "tracked.txt"],
        vec!["project", "read", "remote", &pinned[..8], "tracked.txt"],
        vec!["project", "read", "remote", &unavailable, "tracked.txt"],
        vec!["project", "read", "remote", pinned, "../tracked.txt"],
        vec!["project", "read", "remote", pinned, "/tracked.txt"],
        vec!["project", "read", "remote", pinned, r"C:\tracked.txt"],
        vec!["project", "search", "remote", pinned, ""],
    ] {
        let output = fixture.run(&args);
        assert!(
            !output.status.success(),
            "{args:?} unexpectedly succeeded: {}",
            String::from_utf8_lossy(&output.stdout),
        );
    }
    fs::rename(&bare, fixture.0.join("offline.git")).unwrap();
    let refresh = fixture.run(&["project", "inspect", "remote", "--json"]);
    assert!(!refresh.status.success());
    let error: serde_json::Value = serde_json::from_slice(&refresh.stdout).unwrap();
    assert!(error.get("error").is_some());
    assert!(error.get("commit").is_none());
    let cached =
        json_success(fixture.run(&["project", "read", "remote", pinned, "tracked.txt", "--json"]));
    assert_eq!(cached["text"], "first");
}

#[test]
fn project_github_identity_requires_both_fields() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    for (flag, value) in [
        ("--github-host", "github.example.org"),
        ("--github-repo", "Org/Repo"),
    ] {
        let result = fixture.run(&[
            "project",
            "add",
            "invalid",
            "--description",
            "Incomplete GitHub identity",
            "--local",
            source.to_str().unwrap(),
            "--branch",
            "trunk",
            flag,
            value,
            "--json",
        ]);
        assert!(!result.status.success());
    }
    let projects = json_success(fixture.run(&["project", "list", "--json"]));
    assert_eq!(projects["projects"], serde_json::json!([]));
}

#[cfg(unix)]
#[test]
fn project_github_targets_declared_host_only_when_requested() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    let bin = fixture.0.join("bin");
    fs::create_dir(&bin).unwrap();
    let gh = bin.join("gh");
    fs::write(
        &gh,
        br#"#!/bin/sh
if [ "${GH_TOKEN+x}${GITHUB_TOKEN+x}${GH_ENTERPRISE_TOKEN+x}${GITHUB_ENTERPRISE_TOKEN+x}${GH_HOST+x}${GH_REPO+x}" != "" ]; then
  exit 101
fi
printf '%s\n' "$@" > "$SLEEK_TEST_GH_ARGS"
printf '%s\n' '{"id":42,"full_name":"Org/Repo","default_branch":"main","private":true,"html_url":"https://github.example.org/Org/Repo"}'
"#,
    )
    .unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    let args_file = fixture.0.join("gh-args");
    let search_path = std::env::join_paths(
        std::iter::once(bin).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let run = |args: &[&str]| {
        fixture
            .command()
            .env("PATH", &search_path)
            .env("SLEEK_TEST_GH_ARGS", &args_file)
            .env("GH_HOST", "unrelated.example.org")
            .env("GH_REPO", "Unrelated/Repo")
            .env("GH_TOKEN", "synthetic-token-a")
            .env("GITHUB_TOKEN", "synthetic-token-b")
            .env("GH_ENTERPRISE_TOKEN", "synthetic-token-c")
            .env("GITHUB_ENTERPRISE_TOKEN", "synthetic-token-d")
            .args(args)
            .output()
            .unwrap()
    };
    register_fixture(&fixture, &source);
    json_success(run(&[
        "project",
        "add",
        "configured",
        "--description",
        "Explicit API identity",
        "--local",
        source.to_str().unwrap(),
        "--branch",
        "trunk",
        "--github-host",
        "github.example.org",
        "--github-repo",
        "Org/Repo",
        "--json",
    ]));
    let inspect = json_success(run(&["project", "inspect", "configured", "--json"]));
    json_success(run(&[
        "project",
        "read",
        "configured",
        inspect["commit"].as_str().unwrap(),
        "tracked.txt",
        "--json",
    ]));
    assert!(!run(&["project", "github", "demo", "--json"])
        .status
        .success());
    assert!(!args_file.exists());
    json_success(run(&["project", "github", "configured", "--json"]));
    let arguments = text_at(&args_file);
    let args = arguments.lines().collect::<Vec<_>>();
    assert_eq!(args.first(), Some(&"api"));
    assert!(args
        .windows(2)
        .any(|args| args == ["--hostname", "github.example.org"]));
    assert!(args.windows(2).any(|args| args == ["--method", "GET"]));
    assert!(args.contains(&"repos/Org/Repo"));
}

#[test]
fn project_inspection_rejects_a_worktree_only_commit() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    register_fixture(&fixture, &source);
    let baseline = json_success(fixture.run(&["project", "inspect", "demo", "--json"]));
    let task = workspace_fixture(&fixture, "unshared");
    let task_commit = fixture_commit(&task, "unpublished task change");
    for action in ["read", "search"] {
        let result = fixture.run(&[
            "project",
            action,
            "demo",
            &task_commit,
            "tracked.txt",
            "--json",
        ]);
        assert!(!result.status.success(), "accepted unshared task commit");
    }
    let read = json_success(fixture.run(&[
        "project",
        "read",
        "demo",
        baseline["commit"].as_str().unwrap(),
        "tracked.txt",
        "--json",
    ]));
    assert_eq!(read["text"], "first");

    // Read refresh must not alter workspace close's separately fetched baseline.
    let cache = fixture.0.join("test-home/.sleek/sandbox/projects/demo");
    fixture_git(
        &source,
        &["fetch", cache.to_str().unwrap(), "sleek/unshared"],
    );
    fixture_git(&source, &["merge", "--ff-only", "FETCH_HEAD"]);
    let next = json_success(fixture.run(&["project", "inspect", "demo", "--json"]));
    assert_eq!(next["commit"], task_commit);
    workspace_close_blocked(&fixture, "unshared", "not reachable");
}

#[test]
fn local_observation_records_only_bounded_operation_outcomes() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    let query = "synthetic-sensitive-search-literal";
    let private_name = "synthetic-sensitive-blocking-file.txt";
    let private_task = "synthetic-sensitive-task";
    let private_description = "synthetic-sensitive-project-description";
    fixture_commit(&source, query);
    json_success(fixture.run(&[
        "project",
        "add",
        "synthetic-sensitive-project",
        "--description",
        private_description,
        "--local",
        source.to_str().unwrap(),
        "--branch",
        "trunk",
        "--json",
    ]));
    let project = "synthetic-sensitive-project";
    let empty = json_success(fixture.run(&["events", "--json"]));
    assert_eq!(empty["events"], serde_json::json!([]));
    assert_eq!(empty["recording_enabled"], true);
    let state = fixture.0.join("test-home/.sleek/state/events");
    assert!(!state.exists());

    assert!(!fixture
        .run(&["project", "inspect", "synthetic-missing-project", "--json"])
        .status
        .success());
    let inspected = json_success(fixture.run(&["project", "inspect", project, "--json"]));
    let commit = inspected["commit"].as_str().unwrap();
    let read =
        json_success(fixture.run(&["project", "read", project, commit, "tracked.txt", "--json"]));
    assert_eq!(read["text"], query);
    let searched =
        json_success(fixture.run(&["project", "search", project, commit, query, "--json"]));
    assert_eq!(searched["matches"].as_array().unwrap().len(), 1);
    json_success(fixture.run(&["project", "list", "--json"]));
    json_success(fixture.run(&["workspace", "list", project, "--json"]));

    let opened = json_success(fixture.run(&["workspace", "open", project, private_task, "--json"]));
    let task = PathBuf::from(opened["path"].as_str().unwrap());
    let private_file = task.join(private_name);
    fs::write(&private_file, "synthetic-sensitive-file-content").unwrap();
    for mode in [Some("--dry-run"), None] {
        let mut args = vec!["workspace", "close", project, private_task];
        args.extend(mode);
        args.push("--json");
        let blocked = fixture.run(&args);
        assert!(!blocked.status.success());
        let body: serde_json::Value = serde_json::from_slice(&blocked.stdout).unwrap();
        assert!(body["error"]["message"]
            .as_str()
            .unwrap()
            .contains(private_name));
        assert!(private_file.is_file());
    }
    fs::remove_file(private_file).unwrap();
    json_success(fixture.run(&[
        "workspace",
        "close",
        project,
        private_task,
        "--dry-run",
        "--json",
    ]));
    json_success(fixture.run(&["workspace", "close", project, private_task, "--json"]));
    assert!(!task.exists());

    let snapshot = json_success(fixture.run(&["events", "--json"]));
    assert_eq!(snapshot["malformed_rows"], 0);
    let events = snapshot["events"].as_array().unwrap();
    assert_eq!(events.len(), 7);
    for event in events {
        let fields = event.as_object().unwrap();
        assert_eq!(event["schema_version"], 1);
        assert!(event["timestamp_unix_ms"].as_u64().unwrap() > 0);
        assert_eq!(event["sleek_version"], env!("CARGO_PKG_VERSION"));
        assert!(event["duration_ms"].is_u64());
        assert_eq!(
            fields.len(),
            if event["outcome"] == "blocked" {
                assert_eq!(event["reason"], "local_files");
                7
            } else {
                assert!(event.get("reason").is_none());
                6
            }
        );
    }

    let limited = json_success(fixture.run(&["events", "--limit", "2", "--json"]));
    let limited = limited["events"].as_array().unwrap();
    assert_eq!(limited, &events[..2]);
    assert!(!fixture.run(&["events", "--limit", "0"]).status.success());
    let stats = json_success(fixture.run(&["stats", "--json"]));
    assert_eq!(stats["total"], 7);
    let operations = stats["operations"].as_array().unwrap();
    for (operation, succeeded, failed, blocked) in [
        ("project_inspect", 1, 1, 0),
        ("workspace_open", 1, 0, 0),
        ("workspace_close_preview", 1, 0, 1),
        ("workspace_close", 1, 0, 1),
    ] {
        let row = operations
            .iter()
            .find(|row| row["operation"] == operation)
            .unwrap();
        assert_eq!(row["succeeded"], succeeded);
        assert_eq!(row["failed"], failed);
        assert_eq!(row["blocked"], blocked);
        assert!(row["duration_p50_ms"].is_u64());
        assert!(row["duration_p95_ms"].as_u64() >= row["duration_p50_ms"].as_u64());
    }

    let recorded: Vec<serde_json::Value> = fs::read_dir(&state)
        .unwrap()
        .filter_map(|entry| {
            let path = entry.unwrap().path();
            (path.extension().and_then(|value| value.to_str()) == Some("jsonl"))
                .then(|| text_at(&path))
        })
        .flat_map(|segment| {
            segment
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(recorded.len(), events.len());
    let raw_values = recorded
        .iter()
        .flat_map(|row| row.as_object().unwrap().values())
        .filter_map(serde_json::Value::as_str)
        .collect::<Vec<_>>();
    for secret in [
        project,
        private_description,
        private_task,
        private_name,
        query,
        commit,
        "synthetic-missing-project",
        "synthetic-sensitive-file-content",
        "tracked.txt",
        fixture.0.to_str().unwrap(),
    ] {
        assert!(
            raw_values.iter().all(|value| !value.contains(secret)),
            "journal leaked {secret:?}"
        );
    }
}

#[test]
fn local_observation_is_optional_and_never_changes_git_results() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    register_fixture(&fixture, &source);
    let env_off = |args: &[&str]| {
        fixture
            .command()
            .env("SLEEK_OBSERVABILITY", "off")
            .args(args)
            .output()
            .unwrap()
    };
    let run = ["project", "inspect", "demo", "--json"];
    let unrecorded = json_success(env_off(&run));
    let disabled = json_success(env_off(&["events", "--json"]));
    assert_eq!(disabled["recording_enabled"], false);
    assert_eq!(disabled["events"], serde_json::json!([]));
    let state = fixture.0.join("test-home/.sleek/state");
    assert!(!state.exists());

    assert_eq!(json_success(fixture.run(&run)), unrecorded);
    assert_eq!(json_success(env_off(&run)), unrecorded);
    let disabled = json_success(env_off(&["stats", "--json"]));
    assert_eq!(disabled["recording_enabled"], false);
    assert_eq!(disabled["total"], 1);

    // A regular file where the journal expects a directory is unusable on all
    // supported systems, regardless of the process uid or privilege level.
    fs::rename(&state, fixture.0.join("saved-observation-state")).unwrap();
    fs::write(&state, "fixture obstruction").unwrap();
    assert_eq!(json_success(fixture.run(&run)), unrecorded);
    let opened = json_success(fixture.run(&["workspace", "open", "demo", "clean", "--json"]));
    let path = PathBuf::from(opened["path"].as_str().unwrap());
    assert!(path.join("tracked.txt").is_file());
    json_success(fixture.run(&["workspace", "close", "demo", "clean", "--json"]));
    assert!(!path.exists());
    assert_eq!(text_at(&state), "fixture obstruction");
}

fn invoke_codex_observer(
    fixture: &Project,
    opt_in: Option<&str>,
    general: Option<&str>,
    input: &[u8],
) {
    use std::io::Write;
    use std::process::Stdio;

    let mut command = fixture.command();
    command.env_remove("SLEEK_CODEX_OBSERVATION");
    if let Some(opt_in) = opt_in {
        command.env("SLEEK_CODEX_OBSERVATION", opt_in);
    }
    if let Some(general) = general {
        command.env("SLEEK_OBSERVABILITY", general);
    }
    let mut child = command
        .args(["observe", "codex-post-tool-use"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A no-op may close stdin before the producer finishes.
    let _ = child.stdin.take().unwrap().write_all(input);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(
        output.stdout.is_empty() && output.stderr.is_empty(),
        "{output:?}"
    );
}

#[test]
fn codex_callback_is_opt_in_and_not_a_cli_success_or_latency_sample() {
    let fixture = Project::new();
    let fake_hook = br#"{
        "hook_event_name": "PostToolUse", "tool_name": "Bash",
        "session_id": "synthetic-session-private",
        "turn_id": "synthetic-turn-private",
        "tool_use_id": "synthetic-tool-private",
        "model": "synthetic-model-private",
        "cwd": "/synthetic/cwd/private",
        "transcript_path": "/synthetic/transcript/private",
        "tool_input": {"command": "synthetic-command-private"},
        "tool_response": "synthetic-result-private",
        "exit_code": 27, "duration_ms": 7654321
    }"#;
    invoke_codex_observer(&fixture, None, None, fake_hook);
    invoke_codex_observer(&fixture, Some("true"), None, fake_hook);
    invoke_codex_observer(&fixture, Some("on"), Some("off"), fake_hook);
    let home = fixture.0.join("test-home/.sleek");
    assert!(!home.join("state").exists());

    // A normal CLI invocation produces the same v0.3-style event shape.
    assert!(!fixture
        .run(&["project", "inspect", "not-registered"])
        .status
        .success());
    invoke_codex_observer(&fixture, Some("on"), None, fake_hook);
    let observed = json_success(fixture.run(&["events", "--json"]));
    assert_eq!(observed["malformed_rows"], 0);
    let rows = observed["events"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let host = rows
        .iter()
        .find(|row| row["source"] == "codex_hook")
        .unwrap();
    assert_eq!(host.as_object().unwrap().len(), 6);
    assert_eq!(host["schema_version"], 1);
    assert!(host["timestamp_unix_ms"].as_u64().unwrap() > 0);
    assert_eq!(host["sleek_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(host["event"], "tool.completed");
    assert_eq!(host["tool_family"], "shell");
    assert!(host.get("outcome").is_none() && host.get("duration_ms").is_none());
    let cli = rows
        .iter()
        .find(|row| row["operation"] == "project_inspect")
        .unwrap();
    assert_eq!(cli["outcome"], "failed");
    assert!(cli["duration_ms"].is_u64());
    let stats = json_success(fixture.run(&["stats", "--json"]));
    assert_eq!(stats["total"], 1);
    assert_eq!(stats["host_observations"]["codex_bash_completions"], 1);
    let raw = fs::read_dir(home.join("state/events"))
        .unwrap()
        .filter_map(|entry| {
            let path = entry.unwrap().path();
            (path.extension().and_then(|value| value.to_str()) == Some("jsonl"))
                .then(|| text_at(&path))
        })
        .collect::<Vec<_>>()
        .join("");
    for private in [
        "-private",
        "/synthetic",
        "tool_input",
        "tool_response",
        "session_id",
        "exit_code",
        "7654321",
    ] {
        assert!(!raw.contains(private), "journal leaked {private}");
    }
}

#[test]
fn codex_callback_rejects_other_tools_malformed_oversized_and_failed_storage() {
    let fixture = Project::new();
    for payload in [
        &b"{\"hook_event_name\":\"PreToolUse\",\"tool_name\":\"Bash\"}"[..],
        &b"{\"hook_event_name\":\"PostToolUse\",\"tool_name\":\"apply_patch\"}"[..],
        &b"{\"hook_event_name\":\"PostToolUse\",\"tool_name\":\"Bash\",\"tool_name\":\"Bash\"}"[..],
        &b"{\"hook_event_name\":\"PostToolUse\",\"tool_name\":\"Bash\",\"tool_input\":"[..],
        &b"{\"tool_name\":\"Bash\"}"[..],
    ] {
        invoke_codex_observer(&fixture, Some("on"), None, payload);
    }
    let good = br#"{"hook_event_name":"PostToolUse","tool_name":"Bash"}"#;
    let mut oversized = good.to_vec();
    oversized.resize(512 * 1024 + 1, b' ');
    invoke_codex_observer(&fixture, Some("on"), None, &oversized);
    let home = fixture.0.join("test-home/.sleek");
    assert!(!home.join("state").exists());
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join("state"), "unwritable journal shape").unwrap();
    invoke_codex_observer(&fixture, Some("on"), None, good);
    assert_eq!(text_at(&home.join("state")), "unwritable journal shape");
}

#[test]
fn dashboard_is_offline_and_distinguishes_cli_outcomes_from_codex_callbacks() {
    let fixture = Project::new();
    let empty = expect_success(fixture.run(&["dashboard", "--html"]));
    assert!(empty.contains("No records in the current retention window."));
    let home = fixture.0.join("test-home/.sleek");
    assert!(!home.exists());

    assert!(!fixture
        .run(&["project", "inspect", "fixture-secret-name"])
        .status
        .success());
    let stats_before = json_success(fixture.run(&["stats", "--json"]));
    invoke_codex_observer(&fixture, Some("on"), None,
        br#"{"hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":{"command":"<script>fixture-secret-command</script>"},"tool_response":"fixture-secret-output"}"#);
    let stats_after = json_success(fixture.run(&["stats", "--json"]));
    assert_eq!(stats_after["total"], stats_before["total"]);
    assert_eq!(stats_after["operations"], stats_before["operations"]);
    assert_eq!(
        stats_after["host_observations"]["codex_bash_completions"],
        1
    );

    let journal = fs::read_dir(home.join("state/events"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .unwrap();
    let mut rows = fs::OpenOptions::new().append(true).open(&journal).unwrap();
    use std::io::Write as _;
    rows.write_all(b"fixture-secret-malformed\n").unwrap();
    drop(rows);

    let html = expect_success(
        fixture
            .command()
            .env("SLEEK_OBSERVABILITY", "off")
            .args(["dashboard", "--html"])
            .output()
            .unwrap(),
    );
    assert!(html.contains("<strong id=\"cli-total\">1</strong>"));
    assert!(html.contains("<strong id=\"codex-completions\">1</strong>"));
    assert!(html.contains("Historical records are shown."));
    assert!(html.contains("Skipped 1 unreadable or unsupported"));
    assert!(html.contains(
        "Codex Bash callback</th><td><span class=\"badge observed\">Received</span></td><td>—</td>"
    ));
    assert!(html.contains("default-src 'none'"));
    for excluded in [
        "<script",
        "http://",
        "https://",
        "fixture-secret",
        "http-equiv=\"refresh\"",
        "/paused",
    ] {
        assert!(!html.contains(excluded), "dashboard included {excluded}");
    }
}

#[test]
fn dashboard_recent_blocks_show_only_the_fixed_reason_labels() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    register_fixture(&fixture, &source);
    let task = workspace_fixture(&fixture, "fixture-private-task-name");
    fixture_commit(&task, "unshared content");
    let draft = task.join("fixture-private-draft-name.txt");
    fs::write(&draft, "fixture-private-draft-content").unwrap();
    workspace_close_blocked(
        &fixture,
        "fixture-private-task-name",
        "ignored or untracked",
    );

    fs::remove_file(draft).unwrap();
    workspace_close_blocked(&fixture, "fixture-private-task-name", "not reachable");

    let html = expect_success(fixture.run(&["dashboard", "--html"]));
    let (_, recent) = html.split_once("id=\"recent\"").unwrap();
    for label in ["Untracked or ignored files", "Unshared task commits"] {
        assert!(recent.contains(label), "missing recorded blocker: {label}");
    }
    assert!(!html.contains("fixture-private"));
}

#[test]
fn dashboard_does_not_render_zero_totals_on_storage_error() {
    let fixture = Project::new();
    let home = fixture.native(".sleek");
    fs::write(home.join("state"), "not a state directory").unwrap();
    let result = fixture.run(&["dashboard", "--html"]);
    assert!(!result.status.success() && result.stdout.is_empty());
    assert!(String::from_utf8_lossy(&result.stderr).contains("could not read local observations"));
}

#[test]
fn dashboard_live_http_refreshes_and_rejects_non_local_requests() {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::process::{Child, Stdio};
    use std::time::Duration;

    struct Viewer(Child);
    impl Drop for Viewer {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    let fixture = Project::new();
    let mut viewer = Viewer(
        fixture
            .command()
            .args(["dashboard", "--no-browser"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut startup = String::new();
    BufReader::new(viewer.0.stdout.take().unwrap())
        .read_line(&mut startup)
        .unwrap();
    let url = startup.split_whitespace().nth(2).unwrap();
    let addr: SocketAddr = url
        .strip_prefix("http://")
        .unwrap()
        .trim_end_matches('/')
        .parse()
        .unwrap();
    assert!(addr.ip().is_loopback() && addr.port() != 0);

    let request = |request: &str| {
        let mut socket = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        socket
            .set_write_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        socket.write_all(request.as_bytes()).unwrap();
        let mut response = String::new();
        socket.read_to_string(&mut response).unwrap();
        response
    };
    let get = format!("GET / HTTP/1.1\r\nHost: {addr}\r\n\r\n");
    let paused = format!("GET /paused HTTP/1.1\r\nHost: {addr}\r\n\r\n");
    let first = request(&get);
    assert!(first.starts_with("HTTP/1.1 200 OK"));
    assert!(first.contains("Cache-Control: no-store"));
    assert!(first.contains("X-Frame-Options: DENY"));
    assert!(!first.contains("Access-Control-Allow-Origin"));
    assert!(first.contains("http-equiv=\"refresh\" content=\"5\""));
    assert!(first.contains(r#"href="/paused">Pause auto-refresh"#));
    assert!(first.contains("id=\"cli-total\">0</strong>"));
    assert!(first.contains("id=\"codex-completions\">0</strong>"));
    assert_eq!(first.matches("data-utc-date=").count(), 7);
    assert!(first.contains("(partial)"));

    assert!(!fixture
        .run(&["project", "inspect", "unregistered"])
        .status
        .success());
    invoke_codex_observer(
        &fixture,
        Some("on"),
        None,
        br#"{"hook_event_name":"PostToolUse","tool_name":"Bash"}"#,
    );
    let second = request(&get);
    assert!(second.contains("id=\"cli-total\">1</strong>"));
    assert!(second.contains("id=\"codex-completions\">1</strong>"));
    let manual = request(&paused);
    assert!(manual.starts_with("HTTP/1.1 200 OK"));
    assert!(!manual.contains(r#"http-equiv="refresh""#));
    assert!(manual.contains(r#"href="/paused">Refresh now"#));
    assert!(manual.contains(r#"href="/">Resume auto-refresh"#));
    assert!(manual.contains(r#"id="cli-total">1</strong>"#));

    for (sent, expected) in [
        (
            "GET / HTTP/1.1\r\nHost: other.invalid\r\n\r\n".into(),
            "400",
        ),
        ("GET / HTTP/1.1\r\n\r\n".into(), "400"),
        (
            format!("GET / HTTP/1.1\r\nHost: {addr}\r\nHost: {addr}\r\n\r\n"),
            "400",
        ),
        (
            format!("GET / HTTP/1.1\r\nHost: {addr}\r\nOrigin: https://other.invalid\r\n\r\n"),
            "400",
        ),
        (
            format!("GET / HTTP/1.1\r\nHost: {addr}\r\nSec-Fetch-Site: cross-site\r\n\r\n"),
            "400",
        ),
        (
            format!("GET / HTTP/1.1\r\nHost: {addr}\r\nContent-Length: 5\r\n\r\nhello"),
            "400",
        ),
        (format!("POST / HTTP/1.1\r\nHost: {addr}\r\n\r\n"), "405"),
        (
            format!("GET /parent HTTP/1.1\r\nHost: {addr}\r\n\r\n"),
            "404",
        ),
    ] {
        let rejected = request(&sent);
        assert!(
            rejected.starts_with(&format!("HTTP/1.1 {expected}")),
            "{rejected}"
        );
        assert!(!rejected.contains("cli-total"));
    }
    let stats = json_success(fixture.run(&["stats", "--json"]));
    assert_eq!(stats["total"], 1);
    assert_eq!(stats["host_observations"]["codex_bash_completions"], 1);
    fs::rename(
        fixture.0.join("test-home/.sleek/state"),
        fixture.0.join("saved-state"),
    )
    .unwrap();
    fs::write(fixture.0.join("test-home/.sleek/state"), "obstruction").unwrap();
    let unavailable = request(&get);
    assert!(unavailable.starts_with("HTTP/1.1 503 Service Unavailable"));
    assert!(unavailable.contains("Content-Type: text/html; charset=utf-8"));
    assert!(unavailable.contains("Cache-Control: no-store"));
    assert!(unavailable.contains("http-equiv=\"refresh\" content=\"5\""));
    assert!(unavailable.contains("Local journal unavailable"));
    assert!(!unavailable.contains("cli-total"));
    assert!(unavailable.contains(r#"href="/paused">Pause auto-refresh"#));
    let paused_error = request(&paused);
    assert!(paused_error.starts_with("HTTP/1.1 503 Service Unavailable"));
    assert!(!paused_error.contains(r#"http-equiv="refresh""#));
    assert!(paused_error.contains(r#"href="/paused">Refresh now"#));
    assert!(!paused_error.contains("cli-total"));

    fs::remove_file(fixture.0.join("test-home/.sleek/state")).unwrap();
    fs::rename(
        fixture.0.join("saved-state"),
        fixture.0.join("test-home/.sleek/state"),
    )
    .unwrap();
    let recovered = request(&paused);
    assert!(!recovered.contains(r#"http-equiv="refresh""#));
    assert!(recovered.starts_with("HTTP/1.1 200 OK"));
    assert!(recovered.contains("id=\"cli-total\">1</strong>"));
    assert!(recovered.contains("id=\"codex-completions\">1</strong>"));
}

#[test]
fn finish_plan_previews_one_managed_text_change_without_staging() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    register_fixture(&fixture, &source);
    let path = workspace_fixture(&fixture, "finish");
    let head = fixture_git(&path, &["rev-parse", "HEAD"]);
    let tree = fixture_git(&path, &["rev-parse", "HEAD^{tree}"]);
    let index = path.join(fixture_git(&path, &["rev-parse", "--git-path", "index"]));
    let original_index = fs::read(&index).unwrap();
    let file = path.join("tracked.txt");
    let before = text_at(&file);
    fs::write(&file, "reviewed replacement\n").unwrap();
    let preview = || {
        fixture.run(&[
            "workspace",
            "finish-plan",
            "demo",
            "finish",
            "tracked.txt",
            "--json",
        ])
    };
    let plan = json_success(preview());
    assert_eq!(plan["status"], "preview");
    assert_eq!(plan["branch"], "sleek/finish");
    assert_eq!(plan["commit"], head);
    assert_eq!(plan["tree"], tree);
    assert_eq!(plan["before"], before);
    assert_eq!(plan["after"], "reviewed replacement\n");
    assert_ne!(plan["before_sha256"], plan["after_sha256"]);
    assert_eq!(plan["after_sha256"].as_str().unwrap().len(), 64);

    fs::write(&file, "changed after the first preview").unwrap();
    let changed = json_success(preview());
    assert_eq!(plan["commit"], changed["commit"]);
    assert_ne!(plan["after_sha256"], changed["after_sha256"]);

    assert_eq!(fixture_git(&path, &["rev-parse", "HEAD"]), head);
    assert_eq!(fs::read(&index).unwrap(), original_index);
    fixture_git(&path, &["add", "tracked.txt"]);
    let staged_index = fs::read(&index).unwrap();
    assert!(!preview().status.success());
    assert_eq!(fs::read(&index).unwrap(), staged_index);
    assert!(fixture_git(&source, &["status", "--porcelain"]).is_empty());
}

#[test]
fn finish_apply_commits_only_the_reviewed_file_in_its_existing_task() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    fs::write(source.join("neighbor.txt"), "original neighbor").unwrap();
    fixture_git(&source, &["add", "neighbor.txt"]);
    fixture_git(&source, &["commit", "-m", "Add another tracked file"]);
    register_fixture(&fixture, &source);
    let path = workspace_fixture(&fixture, "apply");
    let peer = workspace_fixture(&fixture, "other");
    let base = fixture_git(&path, &["rev-parse", "HEAD"]);
    fixture_git(
        &path,
        &["update-index", "--assume-unchanged", "neighbor.txt"],
    );
    fs::write(path.join("neighbor.txt"), "hidden neighboring edit").unwrap();
    let neighbor_flag = fixture_git(&path, &["ls-files", "-v", "--", "neighbor.txt"]);
    let actual_index = path.join(fixture_git(&path, &["rev-parse", "--git-path", "index"]));
    let index_contents = fs::read(&actual_index).unwrap();
    let file = path.join("tracked.txt");
    let peer_file = peer.join("tracked.txt");
    let old = text_at(&file);
    fs::write(&file, "reviewed only\n").unwrap();
    let plan = json_success(fixture.run(&[
        "workspace",
        "finish-plan",
        "demo",
        "apply",
        "tracked.txt",
        "--json",
    ]));
    let id = plan["plan_id"].as_str().unwrap();
    let apply = |token: &str| {
        fixture
            .command()
            .env("GIT_AUTHOR_NAME", "Fixture")
            .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
            .env("GIT_COMMITTER_NAME", "Fixture")
            .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
            .args([
                "workspace",
                "finish-apply",
                "demo",
                "apply",
                "tracked.txt",
                "--expect-plan",
                token,
                "--message",
                "Review one file",
                "--json",
            ])
            .output()
            .unwrap()
    };
    assert!(!apply("not-the-plan").status.success());
    fs::write(&file, "different write after review").unwrap();
    assert!(!apply(id).status.success());
    fs::write(&file, "reviewed only\n").unwrap();
    let lock = actual_index.with_file_name("index.lock");
    fs::write(&lock, "other Git process").unwrap();
    assert!(!apply(id).status.success());
    assert_eq!(text_at(&lock), "other Git process");
    fs::remove_file(lock).unwrap();
    assert_eq!(fs::read(&actual_index).unwrap(), index_contents);
    assert_eq!(fixture_git(&path, &["rev-parse", "HEAD"]), base);

    let result = json_success(apply(id));
    assert_eq!(result["status"], "committed");
    assert_eq!(result["verification"], "not_verified");
    assert_eq!(result["commit"], fixture_git(&path, &["rev-parse", "HEAD"]));
    assert_eq!(fixture_git(&path, &["rev-parse", "HEAD^"]), base);
    assert_eq!(
        fixture_git(&path, &["show", "HEAD:tracked.txt"]),
        "reviewed only"
    );
    assert_eq!(
        fixture_git(
            &path,
            &["diff-tree", "--no-commit-id", "--name-only", "-r", "HEAD"]
        ),
        "tracked.txt"
    );
    assert_eq!(
        text_at(&path.join("neighbor.txt")),
        "hidden neighboring edit"
    );
    assert_eq!(
        fixture_git(&path, &["ls-files", "-v", "--", "neighbor.txt"]),
        neighbor_flag
    );
    assert!(fixture_git(&path, &["status", "--porcelain"]).is_empty());
    assert_eq!(text_at(&peer_file), old);
    assert!(fixture_git(&source, &["status", "--porcelain"]).is_empty());
}

#[test]
fn finish_applies_one_exact_reviewed_set_or_keeps_it_uncommitted() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    fs::write(source.join("second file.txt"), "second baseline\n").unwrap();
    fs::write(source.join("neighbor.txt"), "neighbor baseline\n").unwrap();
    fs::write(source.join(".gitignore"), "scratch/\n").unwrap();
    fixture_git(
        &source,
        &["add", "second file.txt", "neighbor.txt", ".gitignore"],
    );
    fixture_git(&source, &["commit", "-m", "Track another file"]);
    register_fixture(&fixture, &source);
    let path = workspace_fixture(&fixture, "review-set");
    let peer = workspace_fixture(&fixture, "peer");
    let base = fixture_git(&path, &["rev-parse", "HEAD"]);
    let tracked = path.join("tracked.txt");
    let second = path.join("second file.txt");
    let index = path.join(fixture_git(&path, &["rev-parse", "--git-path", "index"]));
    let baseline_index = fs::read(&index).unwrap();
    fs::write(&tracked, "reviewed first\n").unwrap();
    fs::write(&second, "reviewed second\n").unwrap();
    let preview = |files: &[&str]| {
        let mut args = vec!["workspace", "finish-plan", "demo", "review-set"];
        args.extend_from_slice(files);
        args.push("--json");
        fixture.run(&args)
    };
    let apply = |files: &[&str], id: &str| {
        fixture
            .command()
            .env("GIT_AUTHOR_NAME", "Fixture")
            .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
            .env("GIT_COMMITTER_NAME", "Fixture")
            .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
            .args(["workspace", "finish-apply", "demo", "review-set"])
            .args(files)
            .args([
                "--expect-plan",
                id,
                "--message",
                "Review two files",
                "--json",
            ])
            .output()
            .unwrap()
    };
    let files = ["tracked.txt", "second file.txt"];
    let reversed = [files[1], files[0]];
    let plan = json_success(preview(&files));
    assert_eq!(plan["changes"][0]["path"], files[1]);
    assert_eq!(plan["changes"][0]["after"], "reviewed second\n");
    assert_eq!(plan["changes"][1]["path"], files[0]);
    assert_eq!(plan["changes"][1]["after"], "reviewed first\n");
    assert_eq!(plan, json_success(preview(&reversed)));
    assert!(!preview(&[files[0], files[0]]).status.success());
    let id = plan["plan_id"].as_str().unwrap();
    assert!(!apply(&files, "unknown approval").status.success());
    assert!(!apply(&files[..1], id).status.success());
    fs::write(&second, "changed after review\n").unwrap();
    assert!(!apply(&files, id).status.success());
    assert_eq!(text_at(&second), "changed after review\n");
    fs::write(&second, "reviewed second\n").unwrap();
    let extra = path.join("unrelated.txt");
    fs::write(&extra, "leave this alone").unwrap();
    let ignored = path.join("scratch/note.md");
    fs::create_dir_all(ignored.parent().unwrap()).unwrap();
    fs::write(&ignored, "ignored design note").unwrap();
    assert_eq!(plan, json_success(preview(&files)));
    assert!(!preview(&[files[0], files[1], "unrelated.txt"])
        .status
        .success());
    let neighbor = path.join("neighbor.txt");
    fs::write(&neighbor, "unexpected tracked edit").unwrap();
    assert!(!apply(&files, id).status.success());
    fs::write(&neighbor, "neighbor baseline\n").unwrap();
    assert_eq!(fs::read(&index).unwrap(), baseline_index);
    assert_eq!(fixture_git(&path, &["rev-parse", "HEAD"]), base);

    fixture_git(&path, &["add", "unrelated.txt"]);
    let staged_index = fs::read(&index).unwrap();
    assert!(!apply(&files, id).status.success());
    assert_eq!(fs::read(&index).unwrap(), staged_index);
    assert_eq!(fixture_git(&path, &["rev-parse", "HEAD"]), base);
    fixture_git(&path, &["reset", "HEAD", "--", "unrelated.txt"]);
    fs::write(&extra, "draft edited after review").unwrap();

    let result = json_success(apply(&reversed, id));
    assert_eq!(result["status"], "committed");
    assert_eq!(result["paths"], serde_json::json!(reversed));
    assert_eq!(result["verification"], "not_verified");
    let tip = result["commit"].as_str().unwrap();
    assert_eq!(fixture_git(&path, &["rev-parse", "HEAD"]), tip);
    assert_eq!(fixture_git(&path, &["rev-parse", "HEAD^"]), base);
    assert_eq!(
        fixture_git(&path, &["show", &format!("{tip}:tracked.txt")]),
        "reviewed first"
    );
    assert_eq!(
        fixture_git(&path, &["show", &format!("{tip}:second file.txt")]),
        "reviewed second"
    );
    assert_eq!(
        fixture_git(
            &path,
            &["diff-tree", "--no-commit-id", "--name-only", "-r", tip]
        ),
        "second file.txt\ntracked.txt"
    );
    assert_eq!(
        fixture_git(&path, &["status", "--porcelain"]),
        "?? unrelated.txt"
    );
    assert_eq!(text_at(&extra), "draft edited after review");
    assert_eq!(text_at(&ignored), "ignored design note");
    let close = fixture.run(&["workspace", "close", "demo", "review-set", "--json"]);
    assert!(!close.status.success());
    let close: serde_json::Value = serde_json::from_slice(&close.stdout).unwrap();
    assert_eq!(close["error"]["reason"], "local_files");
    assert_eq!(text_at(&extra), "draft edited after review");
    assert_eq!(text_at(&ignored), "ignored design note");
    assert_eq!(fixture_git(&peer, &["rev-parse", "HEAD"]), base);
    assert_eq!(fixture_git(&source, &["rev-parse", "HEAD"]), base);
}

#[test]
fn finish_refuses_bytes_that_git_would_normalize_before_approval() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    fs::write(source.join(".gitattributes"), "tracked.txt text eol=crlf\n").unwrap();
    fixture_git(&source, &["add", ".gitattributes"]);
    fixture_git(&source, &["commit", "-m", "Normalize line endings"]);
    register_fixture(&fixture, &source);
    let path = workspace_fixture(&fixture, "normalized");
    let base = fixture_git(&path, &["rev-parse", "HEAD"]);
    let index = path.join(fixture_git(&path, &["rev-parse", "--git-path", "index"]));
    let saved_index = fs::read(&index).unwrap();
    let edited = path.join("tracked.txt");
    fs::write(&edited, "approved content\r\n").unwrap();
    let result = fixture.run(&[
        "workspace",
        "finish-plan",
        "demo",
        "normalized",
        "tracked.txt",
        "--json",
    ]);
    assert!(!result.status.success());
    let result: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert!(result.get("plan_id").is_none());
    assert!(result["error"]["message"]
        .as_str()
        .unwrap()
        .contains("normalize"));
    let attributes = path.join(fixture_git(
        &path,
        &["rev-parse", "--git-path", "info/attributes"],
    ));
    fs::create_dir_all(attributes.parent().unwrap()).unwrap();
    fs::write(&attributes, "tracked.txt -text\n").unwrap();
    let plan = json_success(fixture.run(&[
        "workspace",
        "finish-plan",
        "demo",
        "normalized",
        "tracked.txt",
        "--json",
    ]));
    fs::remove_file(attributes).unwrap();
    let result = fixture.run(&[
        "workspace",
        "finish-apply",
        "demo",
        "normalized",
        "tracked.txt",
        "--expect-plan",
        plan["plan_id"].as_str().unwrap(),
        "--message",
        "Do not commit normalized bytes",
        "--json",
    ]);
    assert!(!result.status.success());
    let result: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert!(result["error"]["message"]
        .as_str()
        .unwrap()
        .contains("normalize"));
    assert_eq!(fixture_git(&path, &["rev-parse", "HEAD"]), base);
    assert_eq!(fs::read(&index).unwrap(), saved_index);
    assert_eq!(fs::read(edited).unwrap(), b"approved content\r\n");
}

#[test]
fn ranged_read_preserves_snapshot_bytes_and_reports_extent() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    fixture_git(&source, &["config", "core.autocrlf", "false"]);
    fs::write(source.join(".gitattributes"), "* -text\n").unwrap();
    fs::write(source.join("tracked.txt"), "first\r\nλ\r\nlast").unwrap();
    fs::write(source.join("empty"), "").unwrap();
    fs::write(source.join("lf"), "one\n").unwrap();
    fs::write(source.join("large"), vec![b'a'; 1024 * 1024 + 1]).unwrap();
    fixture_git(&source, &["add", "."]);
    fixture_git(&source, &["commit", "-m", "range fixture"]);
    let pin = fixture_git(&source, &["rev-parse", "HEAD"]);
    register_fixture(&fixture, &source);
    assert_eq!(
        json_success(fixture.run(&["project", "inspect", "demo", "--json"]))["commit"],
        pin
    );
    fs::write(source.join("tracked.txt"), "dirty").unwrap();
    let read = |commit: &str, path: &str, range: &str| {
        fixture.run(&[
            "project", "read", "demo", commit, path, "--lines", range, "--json",
        ])
    };
    for (path, range, actual, before, eof, text) in [
        (
            "tracked.txt",
            "2-2",
            serde_json::json!({"start":2,"end":2}),
            true,
            false,
            "λ\r\n",
        ),
        (
            "tracked.txt",
            "2-99",
            serde_json::json!({"start":2,"end":3}),
            true,
            true,
            "λ\r\nlast",
        ),
        ("lf", "2-2", serde_json::Value::Null, true, true, ""),
        ("empty", "1-1", serde_json::Value::Null, false, true, ""),
    ] {
        let result = json_success(read(&pin, path, range));
        assert_eq!(result["project"], "demo");
        assert_eq!(result["commit"], pin);
        assert_eq!(result["path"], path);
        assert_eq!(result["actual"], actual);
        assert_eq!(result["has_before"], before);
        assert_eq!(result["eof"], eof);
        assert_eq!(result["text"], text);
        let (start, end) = range.split_once('-').unwrap();
        assert_eq!(
            result["requested"],
            serde_json::json!({"start":start.parse::<usize>().unwrap(),"end":end.parse::<usize>().unwrap()})
        );
    }
    let absent_pin = "0".repeat(40);
    for (commit, path, range, code) in [
        (pin.as_str(), "tracked.txt", "2-1", "invalid_line_range"),
        (&pin, "tracked.txt", "0-1", "invalid_line_range"),
        (&pin, "tracked.txt", "1-", "invalid_line_range"),
        (&pin, "large", "1-1", "document_unavailable"),
        (&pin, "../tracked.txt", "1-1", "workspace_request_failed"),
        (&absent_pin, "tracked.txt", "1-1", "snapshot_unavailable"),
    ] {
        let output = read(commit, path, range);
        assert!(!output.status.success());
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["error"]["code"], code);
    }
}

#[test]
fn scoped_search_filters_the_pinned_tree_before_the_limit() {
    let fixture = Project::new();
    let source = fixture_repo(&fixture.0);
    for path in [
        "active-archive/first",
        "active/子[1]",
        "active/子1",
        "active/nested/last",
    ] {
        let file = source.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "marker\n").unwrap();
    }
    fixture_git(&source, &["add", "."]);
    fixture_git(&source, &["commit", "-m", "search scope fixture"]);
    let pin = fixture_git(&source, &["rev-parse", "HEAD"]);
    register_fixture(&fixture, &source);
    assert_eq!(
        json_success(fixture.run(&["project", "inspect", "demo", "--json"]))["commit"],
        pin
    );
    fs::write(source.join("active/子[1]"), "dirty\n").unwrap();
    fs::write(source.join("active/untracked"), "marker\n").unwrap();
    let search = |commit: &str, term: &str, scope: &str, limit: &str| {
        fixture.run(&[
            "project", "search", "demo", commit, term, "--path", scope, "--limit", limit, "--json",
        ])
    };
    let directory = json_success(search(&pin, "marker", "active", "3"));
    assert_eq!(directory["commit"], pin);
    assert_eq!(directory["scope"], "active");
    let rows = directory["matches"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows
        .iter()
        .all(|row| row["path"].as_str().unwrap().starts_with("active/")));
    assert_eq!(directory["truncated"], false);
    let limited = json_success(search(&pin, "marker", "active", "2"));
    assert_eq!(limited["matches"].as_array().unwrap(), &rows[..2]);
    assert_eq!(limited["truncated"], true);
    let exact = json_success(search(&pin, "marker", "active/子[1]", "1"));
    assert_eq!(
        exact["matches"],
        serde_json::json!([{"path":"active/子[1]","line":1,"text":"marker"}])
    );
    assert_eq!(exact["truncated"], false);
    let zero = json_success(search(&pin, "dirty", "active/子[1]", "1"));
    assert_eq!(zero["matches"], serde_json::json!([]));
    assert_eq!(zero["truncated"], false);
    for (commit, scope, message) in [
        (pin.as_str(), "active/untracked", "does not exist"),
        (&pin, "active/*", "does not exist"),
        (&pin, "../active", "path"),
        (&"0".repeat(40), "active", "not reachable"),
    ] {
        let out = search(commit, "marker", scope, "1");
        assert!(!out.status.success());
        let error: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert!(
            error["error"]["message"]
                .as_str()
                .unwrap()
                .contains(message),
            "{error}"
        );
    }
}

#[test]
fn knowledge_preview_rebuilds_unreviewed_membership_at_the_selected_pin() {
    use std::io::Write;
    use std::process::Stdio;
    let fixture = Project::new();
    let repo = fixture_repo(&fixture.0);
    let class = serde_json::json!({"kind":"note","relation":"affects","scope":"local"});
    fs::write(
        repo.join("rules.json"),
        serde_json::json!([class]).to_string(),
    )
    .unwrap();
    let anchor = ".sleek/decisions/layout.ref";
    fs::create_dir_all(repo.join(".sleek/decisions")).unwrap();
    fs::write(repo.join(anchor), "tracked.txt").unwrap();
    fixture_git(&repo, &["add", "rules.json", anchor]);
    let pin = fixture_commit(&repo, "original");
    fs::write(repo.join("rules.json"), "[]").unwrap();
    fixture_git(&repo, &["commit", "-am", "Remove class"]);
    let removed_class = fixture_git(&repo, &["rev-parse", "HEAD"]);
    fixture_git(&repo, &["checkout", &pin, "--", "rules.json"]);
    let changed = fixture_commit(&repo, "edited");
    fs::copy(repo.join("tracked.txt"), repo.join("copy.txt")).unwrap();
    fs::write(repo.join(anchor), "copy.txt").unwrap();
    fixture_git(&repo, &["add", "copy.txt", anchor]);
    fixture_git(&repo, &["commit", "-m", "Select identical copy"]);
    let redirected = fixture_git(&repo, &["rev-parse", "HEAD"]);
    fixture_git(&repo, &["mv", "rules.json", "moved.json"]);
    fixture_git(&repo, &["commit", "-m", "Move frame"]);
    let moved = fixture_git(&repo, &["rev-parse", "HEAD"]);
    register_fixture(&fixture, &repo);
    json_success(fixture.run(&["project", "inspect", "demo", "--json"]));
    let submit = |args: &[&str], input: &serde_json::Value| {
        let mut child = fixture
            .command()
            .arg("knowledge")
            .args(args)
            .arg("--json")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.to_string().as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    };
    let send = |at: &str, input: &serde_json::Value| submit(&["preview", "demo", at], input);
    let mut input = serde_json::json!({"project":"demo","frame_commit":pin,"frame_path":"rules.json",
        "candidates":[{"id":"a","revision":"1","concept":"layout","target":"panel","class":class,
        "claim":"check alignment","state":"unreviewed","source":{"type":"git","commit":pin,"path":"tracked.txt"}}]});
    let initial = json_success(send(&pin, &input));
    assert_eq!(initial["authority"], "none");
    assert!(initial.get("compatibility_warning").is_none());
    assert_eq!(initial["preview"]["by_concept"]["layout"][0], "a");
    let stale = json_success(send(&changed, &input));
    assert_eq!(stale["preview"]["by_concept"], serde_json::json!({}));
    assert_eq!(stale["preview"]["review"][0]["evidence"], "changed");
    let list = |at: &str| {
        json_success(fixture.run(&["knowledge", "list", "demo", at, "--json"]))["ledger"].clone()
    };
    let unavailable = || fixture.run(&["knowledge", "list", "demo", &"f".repeat(40), "--json"]);
    assert!(!unavailable().status.success());
    let mut bad_id = input.clone();
    bad_id["candidates"][0]["id"] = "Bad!".into();
    assert!(!send(&pin, &bad_id).status.success());
    assert_eq!(list(&pin)["generation"], 0);
    let save = |op: &str, generation: &str, value: &serde_json::Value| {
        submit(&[op, "demo", "a", "--expect", generation], value)
    };
    json_success(save("create", "0", &input));
    let saved = list(&pin);
    assert_eq!(saved["by_concept"]["layout"][0], "a");
    assert_eq!(list(&changed)["by_concept"], serde_json::json!({}));
    let mut invalid = input.clone();
    invalid["candidates"][0]["revision"] = "2".into();
    let ledger = fixture
        .0
        .join("test-home/.sleek/sandbox/knowledge-demo.json");
    let original = fs::read(&ledger).unwrap();
    let stamp = &saved["review"][0]["last_change"];
    assert_eq!(stamp["action"], "create");
    assert_eq!(stamp["generation"], 1);
    assert_eq!(list(&changed)["review"][0]["last_change"], *stamp);
    let mut corrupt: serde_json::Value = serde_json::from_slice(&original).unwrap();
    corrupt[1]["last_change"]["a"]["generation"] = 999.into();
    fs::write(&ledger, corrupt.to_string()).unwrap();
    assert!(!save("update", "1", &invalid).status.success());
    assert_eq!(fs::read_to_string(&ledger).unwrap(), corrupt.to_string());
    fs::write(&ledger, &original).unwrap();
    let guarded = |frame: &str, value: &serde_json::Value| {
        submit(
            &[
                "update",
                "demo",
                "a",
                "--expect",
                "1",
                "--expect-frame",
                frame,
            ],
            value,
        )
    };
    let rejected = guarded(&changed, &invalid);
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("--expect-frame"));
    assert_eq!(fs::read(&ledger).unwrap(), original);
    let mut external = invalid.clone();
    external["candidates"][0]["source"] =
        serde_json::json!({"type":"external","reference":"review-note","version":"2"});
    let rejected = guarded(&pin, &external);
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("separate proposal"));
    assert_eq!(fs::read(&ledger).unwrap(), original);
    assert_eq!(list(&pin), saved);
    let changes = [
        (&pin, "locla"),
        (&removed_class, "locla"),
        (&removed_class, "local"),
    ];
    for (frame, scope) in changes {
        let mut proposal = invalid.clone();
        proposal["frame_commit"] = frame.clone().into();
        proposal["candidates"][0]["class"]["scope"] = scope.into();
        let rejected = save("update", "1", &proposal);
        assert!(!rejected.status.success());
        let error = String::from_utf8_lossy(&rejected.stderr);
        assert!(error.contains("classification outside frame"));
        assert_eq!(fs::read(&ledger).unwrap(), original);
        assert_eq!(list(&pin), saved);
    }
    for (commit, path, reason) in [
        (&pin[..], "typo.txt", "Git source unavailable"),
        (&pin[..7], "tracked.txt", "full commit hash"),
        (&pin[..], "../tracked.txt", "repository-relative path"),
    ] {
        invalid["candidates"][0]["source"] =
            serde_json::json!({"type":"git","commit":commit,"path":path});
        let rejected = save("update", "1", &invalid);
        assert!(!rejected.status.success());
        assert!(String::from_utf8_lossy(&rejected.stderr).contains(reason));
        assert_eq!(fs::read(&ledger).unwrap(), original);
        assert_eq!(list(&pin), saved);
    }
    input["candidates"][0]["revision"] = "2".into();
    input["frame_commit"] = changed.clone().into();
    let rejected = save("update", "1", &input);
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("source changed"));
    assert_eq!(list(&pin), saved);
    input["candidates"][0]["source"]["commit"] = changed.clone().into();
    assert!(!save("update", "0", &input).status.success());
    json_success(guarded(&changed, &input));
    assert_eq!(list(&changed)["by_concept"]["layout"][0], "a");
    let delete = |generation: &str| {
        fixture.run(&[
            "knowledge",
            "delete",
            "demo",
            "a",
            "--expect",
            generation,
            "--json",
        ])
    };
    assert!(!delete("1").status.success());
    assert!(!unavailable().status.success());
    let held = list(&moved);
    assert_eq!(held["review"][0]["classification"], "frame_unavailable");
    let reframe = |path: &str| {
        fixture.run(&[
            "knowledge",
            "reframe",
            "demo",
            &moved,
            path,
            "--expect",
            "2",
            "--json",
        ])
    };
    assert!(!reframe("missing.json").status.success());
    assert_eq!(list(&moved), held);
    json_success(reframe("moved.json"));
    let restored = list(&moved);
    assert_eq!(
        restored["review"][0]["candidate"],
        held["review"][0]["candidate"]
    );
    assert_eq!(restored["by_concept"]["layout"][0], "a");
    assert_eq!(restored["review"][0]["last_change"]["action"], "reframe");
    let original = fs::read(&ledger).unwrap();
    let mut pair: serde_json::Value = serde_json::from_slice(&original).unwrap();
    let state = &mut pair[1];
    state["entries"]["b"] = state["entries"]["a"].clone();
    state["entries"]["b"]["candidates"][0]["id"] = "b".into();
    state["last_change"]["b"] = state["last_change"]["a"].clone();
    fs::write(&ledger, pair.to_string()).unwrap();
    assert_eq!(list(&moved)["review"].as_array().unwrap().len(), 2);
    let mut different_pin = pair.clone();
    different_pin[1]["entries"]["b"]["frame_commit"] = changed.clone().into();
    fs::write(&ledger, different_pin.to_string()).unwrap();
    let mixed = list(&moved);
    assert_eq!(mixed["by_concept"]["layout"], serde_json::json!(["a"]));
    assert_eq!(
        mixed["review"][1]["classification"],
        "original_frame_unavailable"
    );
    let time = &mut pair[1]["last_change"]["b"]["observed_unix_ms"];
    *time = (time.as_u64().unwrap() + 999).into();
    fs::write(&ledger, pair.to_string()).unwrap();
    assert!(!delete("3").status.success());
    assert_eq!(fs::read_to_string(&ledger).unwrap(), pair.to_string());
    fs::write(&ledger, original).unwrap();
    json_success(delete("3"));
    assert_eq!(list(&changed)["review"], serde_json::json!([]));
    input["candidates"][0]["source"] =
        serde_json::json!({"type":"decision","commit":changed,"decision":"layout"});
    let preview = json_success(send(&changed, &input));
    let saved = json_success(save("create", "4", &input));
    assert_eq!(
        preview["compatibility_warning"]["code"],
        "decision_source_requires_compatible_cli"
    );
    assert_eq!(
        saved["compatibility_warning"],
        preview["compatibility_warning"]
    );
    assert_eq!(list(&changed)["by_concept"]["layout"][0], "a");
    for at in [&pin, &redirected] {
        let stale = list(at);
        assert_eq!(stale["review"][0]["evidence"], "changed");
        assert_eq!(stale["by_concept"], serde_json::json!({}));
    }
    let mut detached = input.clone();
    detached["candidates"][0]["revision"] = "3".into();
    detached["candidates"][0]["source"] =
        serde_json::json!({"type":"git","commit":changed,"path":"tracked.txt"});
    let before = fs::read(&ledger).unwrap();
    let rejected = save("update", "5", &detached);
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("keep the named decision"));
    assert_eq!(fs::read(&ledger).unwrap(), before);
    input["candidates"][0]["state"] = "withdrawn".into();
    let removed = json_success(send(&pin, &input));
    assert!(removed.get("compatibility_warning").is_none());
    assert_eq!(removed["preview"]["review"], serde_json::json!([]));
    assert_eq!(removed["preview"]["by_concept"], serde_json::json!({}));
    input["candidates"][0]["state"] = "approved".into();
    assert!(!send(&pin, &input).status.success());
}

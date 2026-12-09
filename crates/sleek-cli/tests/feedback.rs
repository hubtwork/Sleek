use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let root = std::env::temp_dir().join(format!(
            "sleek-feedback-{}-{}-{}",
            std::process::id(),
            now.as_nanos(),
            NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn home(&self) -> PathBuf {
        self.0.join("home")
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sleek"));
        command
            .current_dir(&self.0)
            .env("SLEEK_HOME", self.home())
            .env_remove("SLEEK_OBSERVABILITY")
            .env_remove("SLEEK_CODEX_OBSERVATION");
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn json(output: Output) -> Value {
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn explicit_feedback_is_local_separate_filterable_and_removable() {
    let fixture = Fixture::new();
    assert_eq!(
        json(fixture.run(&["feedback", "list", "--json"]))["entries"],
        serde_json::json!([])
    );
    assert!(!fixture.home().exists());

    for args in [
        &["add", "--kind", "PRIVATE-SENTINEL"][..],
        &[
            "add",
            "--kind",
            "verification_gap",
            "--note",
            "PRIVATE-SENTINEL",
        ][..],
        &[
            "add",
            "--kind",
            "verification_gap",
            "--turn",
            "PRIVATE-SENTINEL",
        ][..],
    ] {
        let invalid = fixture
            .command()
            .arg("feedback")
            .args(args)
            .output()
            .unwrap();
        assert!(!invalid.status.success());
        assert!(!String::from_utf8_lossy(&invalid.stderr).contains("PRIVATE-SENTINEL"));
        assert!(!fixture.home().exists());
    }

    assert!(fixture
        .run(&["feedback", "add", "--kind", "verification_gap"])
        .status
        .success());
    assert!(fixture
        .run(&["feedback", "add", "--kind", "tool_friction"])
        .status
        .success());
    let root = fixture.home().join("state/feedback");
    assert!(!fixture.home().join("state/events").exists());
    assert!(!fixture.home().join("profile").exists());

    let all = json(fixture.run(&["feedback", "list", "--json"]));
    assert_eq!(all["schema_version"], 1);
    assert_eq!(all["entries"].as_array().unwrap().len(), 2);
    assert!(all["entries"]
        .as_array()
        .unwrap()
        .iter()
        .any(|entry| entry["kind"] == "tool_friction"));
    assert_eq!(all["skipped"], 0);
    let filtered = json(fixture.run(&["feedback", "list", "--kind", "verification_gap", "--json"]));
    assert_eq!(filtered["entries"].as_array().unwrap().len(), 1);
    let id = filtered["entries"][0]["id"].as_str().unwrap();
    let entry = root.join(format!("{id}.json"));
    let persisted: Value = serde_json::from_slice(&fs::read(&entry).unwrap()).unwrap();
    assert_eq!(persisted["category"], "verification_gap");
    assert_eq!(persisted["timestamp_unix_ms"].as_u64().unwrap() % 60_000, 0);
    assert_eq!(persisted.as_object().unwrap().len(), 3);
    let off = fixture
        .command()
        .env("SLEEK_OBSERVABILITY", "off")
        .args(["feedback", "add", "--kind", "context_missing"])
        .output()
        .unwrap();
    assert!(!off.status.success());
    assert!(String::from_utf8_lossy(&off.stderr).contains("feedback was not saved"));
    let off_list = fixture
        .command()
        .env("SLEEK_OBSERVABILITY", "off")
        .args(["feedback", "list", "--json"])
        .output()
        .unwrap();
    assert_eq!(json(off_list), all);
    let removed = fixture
        .command()
        .env("SLEEK_OBSERVABILITY", "off")
        .args(["feedback", "remove", id])
        .output()
        .unwrap();
    assert!(removed.status.success());
    assert!(!entry.exists());
    assert!(!fixture.run(&["feedback", "remove", id]).status.success());
    assert!(!fixture
        .run(&["feedback", "remove", "../journal.lock"])
        .status
        .success());
    assert_eq!(
        json(fixture.run(&["feedback", "list", "--json"]))["entries"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let stats = json(fixture.run(&["stats", "--json"]));
    assert_eq!(stats["total"], 0);
    let html = fixture.run(&["dashboard", "--html"]);
    assert!(html.status.success());
    assert!(!String::from_utf8_lossy(&html.stdout).contains("tool_friction"));
}

#[test]
fn correction_preview_uses_only_the_selected_entry_and_never_applies_a_rule() {
    let fixture = Fixture::new();
    let preview = |id: &str, template: &str| {
        fixture
            .command()
            .env("SLEEK_OBSERVABILITY", "off")
            .args(["feedback", "preview", id, "--template", template, "--json"])
            .output()
            .unwrap()
    };
    let missing = "00000000000000000000000000000000";
    assert!(!preview(missing, "stale-e2e-v1").status.success());
    assert!(!fixture.home().exists());

    let add = |category: &str| {
        let output = fixture.run(&["feedback", "add", "--kind", category]);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout)
            .unwrap()
            .split_ascii_whitespace()
            .nth(1)
            .unwrap()
            .to_owned()
    };
    let selected = add("verification_gap");
    let also_matches = add("verification_gap");
    let wrong_kind = add("tool_friction");
    let decision_feedback = add("context_missing");
    let root = fixture.home().join("state/feedback");
    let selected_file = root.join(format!("{selected}.json"));
    let before = fs::read(&selected_file).unwrap();
    fs::remove_file(root.join("inbox.lock")).unwrap();

    assert!(!preview("../profile", "stale-e2e-v1").status.success());
    assert!(!preview(&selected, "unknown").status.success());
    assert!(!preview(&wrong_kind, "stale-e2e-v1").status.success());
    let candidate = json(preview(&selected, "stale-e2e-v1"));
    assert_eq!(candidate["feedback_id"], selected);
    let reference = candidate["review_ref"].as_str().unwrap();
    assert!(reference.starts_with("review-v1:"));
    assert_eq!(
        json(preview(&selected, "stale-e2e-v1"))["review_ref"],
        reference
    );
    assert_ne!(
        json(preview(&also_matches, "stale-e2e-v1"))["review_ref"],
        reference
    );
    let human = fixture.run(&[
        "feedback",
        "preview",
        &selected,
        "--template",
        "stale-e2e-v1",
    ]);
    assert!(human.status.success());
    let human = String::from_utf8(human.stdout).unwrap();
    assert!(human.contains(&selected));
    assert!(human.contains(&format!("Review reference (not approval): {reference}")));
    assert_eq!(candidate["scope"], "personal");
    assert_eq!(candidate["verification"], "not_verified");
    assert_eq!(candidate["active"], false);
    assert!(candidate["rule"].as_str().unwrap().contains("exact commit"));
    assert_eq!(candidate["replay_cases"].as_array().unwrap().len(), 3);
    let decision = json(preview(&decision_feedback, "accepted-decision-v1"));
    assert_eq!(decision["feedback_id"], decision_feedback);
    assert_eq!(decision["kind"], "context_missing");
    assert_eq!(decision["verification"], "not_verified");
    assert_eq!(decision["active"], false);
    let rule = decision["rule"].as_str().unwrap();
    assert!(rule.contains("inspect once and retry"));
    assert!(rule.contains("retry the same commit and stop if it is still unavailable"));
    assert!(!preview(&selected, "accepted-decision-v1").status.success());
    assert!(!preview(&decision_feedback, "stale-e2e-v1").status.success());
    assert_eq!(fs::read(selected_file).unwrap(), before);
    assert!(!root.join("inbox.lock").exists());
    assert!(!fixture.home().join("profile").exists());

    assert!(fixture
        .run(&["feedback", "remove", &selected])
        .status
        .success());
    assert!(!preview(&selected, "stale-e2e-v1").status.success());
}

#[test]
fn concurrent_manual_writes_keep_distinct_entries() {
    let fixture = Fixture::new();
    let launch = || {
        fixture
            .command()
            .args(["feedback", "add", "--kind", "other"])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    };
    let writers: Vec<_> = (0..4).map(|_| launch()).collect();
    let results: Vec<_> = writers
        .into_iter()
        .map(|writer| writer.wait_with_output().unwrap())
        .collect();
    assert!(
        results.iter().all(|result| result.status.success()),
        "{results:?}"
    );
    let list = json(fixture.run(&["feedback", "list", "--json"]));
    let entries = list["entries"].as_array().unwrap();
    let ids: std::collections::BTreeSet<_> = entries
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    assert_eq!(list["skipped"], 0);
    assert_eq!(entries.len(), 4);
    assert_eq!(ids.len(), 4);
}

#[test]
fn blocked_inbox_is_reported_and_corrupt_data_is_never_rendered() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.home()).unwrap();
    fs::write(fixture.home().join("state"), "private test sentinel").unwrap();
    let result = fixture.run(&["feedback", "add", "--kind", "other"]);
    assert!(!result.status.success());
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("feedback was not saved") && !stderr.contains("private test sentinel"));

    fs::remove_file(fixture.home().join("state")).unwrap();
    assert!(fixture
        .run(&["feedback", "add", "--kind", "other"])
        .status
        .success());
    let root = fixture.home().join("state/feedback");
    fs::write(root.join("00000000000000000000000000000001.json"), "{\"schema_version\":1,\"timestamp_unix_ms\":8,\"category\":\"other\",\"note\":\"PRIVATE-SENTINEL\"}").unwrap();
    fs::write(
        root.join("00000000000000000000000000000002.json"),
        vec![b'x'; 257],
    )
    .unwrap();
    fs::write(root.join(".incoming"), "unfinished staging").unwrap();
    let list = fixture.run(&["feedback", "list", "--json"]);
    assert!(!String::from_utf8_lossy(&list.stdout).contains("PRIVATE-SENTINEL"));
    let list = json(list);
    assert_eq!(list["skipped"], 2);
    assert_eq!(list["entries"].as_array().unwrap().len(), 1);
    assert!(fixture
        .run(&["feedback", "add", "--kind", "other"])
        .status
        .success());
    assert!(!root.join(".incoming").exists());
}

#[test]
fn full_inbox_refuses_new_feedback_without_evicting_reviewable_entries() {
    let fixture = Fixture::new();
    let root = fixture.home().join("state/feedback");
    fs::create_dir_all(&root).unwrap();
    let row = r#"{"schema_version":1,"timestamp_unix_ms":10,"category":"other"}"#;
    for id in 0..sleek_core::feedback::MAX_ENTRIES {
        fs::write(root.join(format!("{id:032x}.json")), row).unwrap();
    }
    let failed = fixture.run(&["feedback", "add", "--kind", "verification_gap"]);
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("feedback inbox is full"));
    let list = json(fixture.run(&["feedback", "list", "--json"]));
    assert_eq!(
        list["entries"].as_array().unwrap().len(),
        sleek_core::feedback::MAX_ENTRIES
    );
    let first_id = format!("{:032x}", 0);
    assert_eq!(
        fs::read_to_string(root.join(format!("{first_id}.json"))).unwrap(),
        row
    );
    assert!(fixture
        .run(&["feedback", "remove", &first_id])
        .status
        .success());
    assert!(fixture
        .run(&["feedback", "add", "--kind", "verification_gap"])
        .status
        .success());
}

#[cfg(unix)]
#[test]
fn inbox_rejects_symlinked_storage_and_does_not_remove_target() {
    let fixture = Fixture::new();
    let state = fixture.home().join("state");
    let outside = fixture.0.join("outside");
    fs::create_dir_all(&state).unwrap();
    fs::create_dir(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, state.join("feedback")).unwrap();
    assert!(!fixture
        .run(&["feedback", "add", "--kind", "other"])
        .status
        .success());
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);

    fs::remove_file(state.join("feedback")).unwrap();
    fs::create_dir(state.join("feedback")).unwrap();
    let id = format!("{:032x}", 0);
    fs::write(outside.join("protected"), "untouched").unwrap();
    std::os::unix::fs::symlink(
        outside.join("protected"),
        state.join("feedback").join(format!("{id}.json")),
    )
    .unwrap();
    assert!(!fixture.run(&["feedback", "remove", &id]).status.success());
    assert_eq!(
        fs::read_to_string(outside.join("protected")).unwrap(),
        "untouched"
    );
}

#[test]
fn old_feedback_is_not_pruned_with_events_and_can_be_erased_while_off() {
    let fixture = Fixture::new();
    let root = fixture.home().join("state/feedback");
    fs::create_dir_all(&root).unwrap();
    let id = "f0000000000000000000000000000001";
    let row = root.join(format!("{id}.json"));
    fs::write(
        &row,
        r#"{"schema_version":1,"timestamp_unix_ms":1,"category":"workflow_mismatch"}"#,
    )
    .unwrap();

    let list = json(
        fixture
            .command()
            .env("SLEEK_EVENTS_RETENTION_DAYS", "1")
            .env("SLEEK_OBSERVABILITY", "off")
            .args(["feedback", "list", "--json"])
            .output()
            .unwrap(),
    );
    assert_eq!(list["entries"][0]["id"], id);
    assert_eq!(list["entries"][0]["timestamp_unix_ms"], 1);
    assert!(fixture
        .command()
        .env("SLEEK_OBSERVABILITY", "off")
        .args(["feedback", "remove", id])
        .output()
        .unwrap()
        .status
        .success());
    assert!(!row.exists());
    assert_eq!(
        json(fixture.run(&["feedback", "list", "--json"]))["entries"],
        serde_json::json!([])
    );
}

//! Agent-specific projections. New adapters should not change workflow policy.

pub mod native_host;

use sleek_core::Adapter;
use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::str::FromStr;

pub struct Codex;
pub struct Claude;
pub struct Gemini;

macro_rules! native_adapter {
    ($adapter:ident, $agent:ident) => {
        impl Adapter for $adapter {
            fn entrypoint(&self) -> &'static str {
                Agent::$agent.entrypoint()
            }

            fn render(&self, policy_path: &str) -> String {
                Agent::$agent.render(policy_path)
            }
        }
    };
}
native_adapter!(Codex, Codex);
native_adapter!(Claude, Claude);
native_adapter!(Gemini, Gemini);

/// Supported native CLI profiles.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Agent {
    Codex,
    Claude,
    Gemini,
}

impl Agent {
    pub const ALL: [Self; 3] = [Self::Codex, Self::Claude, Self::Gemini];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Gemini => "gemini",
        }
    }

    pub const fn executable(self) -> &'static str {
        self.id()
    }

    const fn profile_env(self) -> &'static str {
        match self {
            Self::Codex => "CODEX_HOME",
            Self::Claude => "CLAUDE_CONFIG_DIR",
            Self::Gemini => "GEMINI_CLI_HOME",
        }
    }

    const fn default_profile_name(self) -> &'static str {
        match self {
            Self::Codex => ".codex",
            Self::Claude => ".claude",
            Self::Gemini => ".gemini",
        }
    }

    /// Return the exact native global instruction file, without changing the profile.
    ///
    /// An explicit profile is the native configuration directory itself. Gemini's
    /// environment override instead points to the parent of its .gemini directory.
    pub fn resolve_profile(
        self,
        user_home: &Path,
        explicit_profile: Option<&Path>,
    ) -> Result<PathBuf, String> {
        self.resolve_profile_from(user_home, explicit_profile, |name| env::var_os(name))
    }

    fn resolve_profile_from(
        self,
        user_home: &Path,
        explicit_profile: Option<&Path>,
        environment: impl Fn(&str) -> Option<OsString>,
    ) -> Result<PathBuf, String> {
        let profile = if let Some(path) = explicit_profile {
            absolute_path(path, "--profile")?.to_path_buf()
        } else if let Some(path) = environment(self.profile_env()).filter(|p| !p.is_empty()) {
            let path = absolute_path(Path::new(&path), self.profile_env())?;
            if self == Self::Gemini {
                path.join(self.default_profile_name())
            } else {
                path.to_path_buf()
            }
        } else {
            absolute_path(user_home, "user home")?.join(self.default_profile_name())
        };

        match self {
            Self::Codex => {
                let override_file = profile.join("AGENTS.override.md");
                if read_optional(&override_file)?.is_some_and(|bytes| {
                    // Codex skips empty and whitespace-only instruction overrides.
                    !String::from_utf8_lossy(&bytes).trim().is_empty()
                }) {
                    return Ok(override_file);
                }
            }
            Self::Gemini => {
                // Unknown or alternate context names are not safe to guess. Do not
                // rewrite user or enterprise settings to make GEMINI.md active.
                for (env_var, default_path) in gemini_system_settings() {
                    if let Some(path) = environment(env_var).filter(|p| !p.is_empty()) {
                        verify_gemini_settings(absolute_path(Path::new(&path), env_var)?)?;
                    } else if let Some(path) = default_path {
                        verify_gemini_settings(&path)?;
                    }
                }
                verify_gemini_settings(&profile.join("settings.json"))?;
            }
            Self::Claude => {}
        }
        Ok(profile.join(self.entrypoint()))
    }

    /// Render just the global bootstrap, not a separate policy copy.
    pub fn render_global(self, policy_path: &Path) -> Result<String, String> {
        let path = absolute_path(policy_path, "Sleek policy path")?
            .to_str()
            .ok_or("Sleek policy path must be UTF-8 for an instruction file")?;
        if path.chars().any(|c| c.is_control() || c == '`') {
            return Err("Sleek policy path contains unsupported Markdown characters".into());
        }

        let pointer = format!(
            "Before planning or editing, read the Sleek workflow at `{path}` and follow it. Use more specific repository instructions when they conflict. For a registered project code question or coding change, or a request to list, preview, or close Sleek workspaces, run `sleek workspace skill` before taking action. Read-only questions about registered project code use a pinned inspection; do not open a worktree. For ordinary read-only repository questions outside Sleek, follow the repository instructions."
        );
        // Documented @paths are native in Claude/Gemini. Do not use an import
        // when tokenization is uncertain; the explicit read instruction remains.
        if self != Self::Codex
            && !cfg!(windows)
            && path
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '/' | '.' | '_' | '-'))
        {
            Ok(format!("@{path}\n\n{pointer}\n"))
        } else {
            Ok(format!("{pointer}\n"))
        }
    }
}

impl FromStr for Agent {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|agent| agent.id() == name)
            .ok_or_else(|| format!("unsupported agent '{name}'; choose codex, claude, or gemini"))
    }
}

impl Adapter for Agent {
    fn entrypoint(&self) -> &'static str {
        match self {
            Self::Codex => "AGENTS.md",
            Self::Claude => "CLAUDE.md",
            Self::Gemini => "GEMINI.md",
        }
    }

    fn render(&self, policy_path: &str) -> String {
        match self {
            Self::Codex => format!(
                "# Sleek workflow\n\nBefore editing, read and follow [{policy_path}]({policy_path}).\n"
            ),
            Self::Claude | Self::Gemini => format!(
                "# Sleek workflow\n\n@./{policy_path}\n\nIf the native import was not loaded, read `{policy_path}` from the repository root before planning or editing, if permitted. If access requires approval, report the missing policy and wait for approval.\n"
            ),
        }
    }
}

fn absolute_path<'a>(path: &'a Path, source: &str) -> Result<&'a Path, String> {
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(format!("{source} must be an absolute path"))
    }
}

/// Read only small, ordinary files. In particular, don't open a FIFO or follow
/// a symlink while probing a marker or reading profile settings.
fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, String> {
    const MAX_BYTES: u64 = 1024 * 1024;
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("{}: {err}", path.display())),
    };
    if !meta.file_type().is_file() || meta.len() > MAX_BYTES {
        return Err(format!("cannot safely inspect {}", path.display()));
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|err| format!("{}: {err}", path.display()))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(format!("cannot safely inspect {}", path.display()));
    }
    Ok(Some(bytes))
}

fn gemini_system_settings() -> [(&'static str, Option<PathBuf>); 2] {
    let base = if cfg!(target_os = "macos") {
        Some(PathBuf::from("/Library/Application Support/GeminiCli"))
    } else if cfg!(windows) {
        env::var_os("ProgramData").map(|path| PathBuf::from(path).join("gemini-cli"))
    } else {
        Some(PathBuf::from("/etc/gemini-cli"))
    };
    [
        (
            "GEMINI_CLI_SYSTEM_DEFAULTS_PATH",
            base.as_ref().map(|path| path.join("system-defaults.json")),
        ),
        (
            "GEMINI_CLI_SYSTEM_SETTINGS_PATH",
            base.map(|path| path.join("settings.json")),
        ),
    ]
}

fn verify_gemini_settings(path: &Path) -> Result<(), String> {
    let Some(bytes) = read_optional(path)? else {
        return Ok(());
    };
    let value = serde_json::from_slice::<serde_json::Value>(
        bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes),
    )
    .map_err(|_| {
        format!(
            "cannot determine Gemini's context file from {}: expected strict JSON",
            path.display()
        )
    })?;
    if !value.is_object() || value.get("context").is_some_and(|v| !v.is_object()) {
        return Err(format!("ambiguous Gemini settings in {}", path.display()));
    }
    let settings = [
        value.pointer("/context/fileName"),
        value.get("contextFileName"),
    ];
    for name in settings.into_iter().flatten() {
        let default_name = name.as_str() == Some("GEMINI.md");
        let default_list = name
            .as_array()
            .is_some_and(|names| names.len() == 1 && names[0].as_str() == Some("GEMINI.md"));
        if !(default_name || default_list) {
            return Err(format!(
                "Gemini context.fileName in {} is custom or ambiguous; no files changed",
                path.display()
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let root = env::temp_dir().join(format!(
                "sleek-adapter-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            Self(root)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn native_targets_and_overrides_are_resolved_without_creating_files() {
        let home = TestDir::new();
        let custom = home.0.join("custom");
        for (agent, file, directory) in [
            (Agent::Codex, "AGENTS.md", ".codex"),
            (Agent::Claude, "CLAUDE.md", ".claude"),
            (Agent::Gemini, "GEMINI.md", ".gemini"),
        ] {
            let default = agent.resolve_profile_from(&home.0, None, |_| None).unwrap();
            assert_eq!(default, home.0.join(directory).join(file));
            let env_key = agent.profile_env();
            let override_path = agent
                .resolve_profile_from(&home.0, None, |name| {
                    (name == env_key).then(|| custom.clone().into_os_string())
                })
                .unwrap();
            let expected = if agent == Agent::Gemini {
                custom.join(".gemini").join(file)
            } else {
                custom.join(file)
            };
            assert_eq!(override_path, expected);
            let explicit = agent
                .resolve_profile_from(&home.0, Some(&custom), |_| Some(OsString::from("ignored")));
            // Unrelated system settings variables are separate from an explicit
            // per-agent profile and still apply to the real Gmail CLI session.
            if agent != Agent::Gemini {
                assert_eq!(explicit.unwrap(), custom.join(file));
            }
            assert_eq!(
                agent
                    .resolve_profile_from(&home.0, Some(&custom), |_| None)
                    .unwrap(),
                custom.join(file)
            );
        }
        assert_eq!(fs::read_dir(&home.0).unwrap().count(), 0);
    }

    #[test]
    fn codex_nonempty_override_wins_but_blank_override_does_not() {
        let home = TestDir::new();
        let profile = home.0.join(".codex");
        fs::create_dir(&profile).unwrap();
        let alternative = profile.join("AGENTS.override.md");
        fs::write(&alternative, " \n").unwrap();
        let resolve = || {
            Agent::Codex
                .resolve_profile_from(&home.0, None, |_| None)
                .unwrap()
        };
        assert_eq!(resolve(), profile.join("AGENTS.md"));
        fs::write(&alternative, "temporary instructions").unwrap();
        assert_eq!(resolve(), alternative);
    }

    #[test]
    fn gemini_custom_or_ambiguous_context_is_not_rewritten_or_guessed() {
        let home = TestDir::new();
        let profile = home.0.join(".gemini");
        fs::create_dir(&profile).unwrap();
        let settings = profile.join("settings.json");
        for allowed in [
            r#"{"context":{"fileName":"GEMINI.md"}}"#,
            r#"{"context":{"fileName":["GEMINI.md"]}}"#,
            r#"{"not_context":{"fileName":"elsewhere"}}"#,
        ] {
            fs::write(&settings, allowed).unwrap();
            assert_eq!(
                Agent::Gemini
                    .resolve_profile_from(&home.0, None, |_| None)
                    .unwrap(),
                profile.join("GEMINI.md")
            );
        }
        for unsafe_settings in [
            r#"{"context":{"fileName":["GEMINI.md","AGENTS.md"]}}"#,
            r#"{"context":{"fileName":"private-secret-md"}}"#,
            r#"{"context":false}"#,
            r#"{"context":{"fileName":[]"#,
        ] {
            fs::write(&settings, unsafe_settings).unwrap();
            let error = Agent::Gemini
                .resolve_profile_from(&home.0, None, |_| None)
                .unwrap_err();
            assert!(error.contains("Gemini"), "{error}");
            assert!(!error.contains("private-secret-md"));
            assert_eq!(fs::read_to_string(&settings).unwrap(), unsafe_settings);
            assert!(!profile.join("GEMINI.md").exists());
        }
    }

    #[test]
    fn gemini_project_and_global_projections_have_no_hardcoded_home() {
        assert_eq!(Agent::Gemini.entrypoint(), "GEMINI.md");
        assert_eq!(
            Agent::Gemini.render(".sleek/workflow.md"),
            "# Sleek workflow\n\n@./.sleek/workflow.md\n\nIf the native import was not loaded, read `.sleek/workflow.md` from the repository root before planning or editing, if permitted. If access requires approval, report the missing policy and wait for approval.\n"
        );
        let home = TestDir::new();
        let policy = home.0.join("with spaces").join("workflow.md");
        let rendered = Agent::Gemini.render_global(&policy).unwrap();
        assert!(rendered.contains(policy.to_str().unwrap()));
        assert!(!rendered.starts_with('@'));
        assert!(Agent::Gemini
            .render_global(Path::new("relative.md"))
            .is_err());
    }
}

mod github;
pub mod workspace;
pub use github::GhRepository;

pub mod observability;

pub mod feedback;

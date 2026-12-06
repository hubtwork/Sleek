use crate::Agent;
use std::env;
use std::path::{Path, PathBuf};

pub struct NativeHost {
    pub cli: Option<PathBuf>,
    pub desktop: Option<PathBuf>,
}

impl NativeHost {
    pub fn discover(agent: Agent, home: &Path) -> Self {
        let cli = env::var_os("PATH").and_then(|path| {
            env::split_paths(&path)
                .filter(|dir| dir.is_absolute())
                .find_map(|dir| executable_in(&dir, agent.executable()))
        });

        let desktop = if cfg!(target_os = "macos") {
            [home.join("Applications"), PathBuf::from("/Applications")]
                .into_iter()
                .find_map(|dir| match agent {
                    Agent::Codex => bundle_containing(
                        &dir,
                        "ChatGPT.app",
                        "Contents/Resources/codex-cli/bin/codex",
                    ),
                    Agent::Claude => bundle_containing(&dir, "Claude.app", "Contents/Info.plist"),
                    Agent::Gemini => None,
                })
        } else {
            None
        };

        Self { cli, desktop }
    }
}

fn bundle_containing(dir: &Path, bundle: &str, marker: &str) -> Option<PathBuf> {
    let path = dir.join(bundle);
    path.join(marker).is_file().then_some(path)
}

fn executable_in(dir: &Path, name: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    let names = [format!("{name}.exe"), format!("{name}.cmd")];
    #[cfg(not(windows))]
    let names = [name.to_string()];

    names
        .into_iter()
        .map(|name| dir.join(name))
        .find(|path| executable_file(path))
}

#[cfg(unix)]
fn executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn executable_file(path: &Path) -> bool {
    path.is_file()
}

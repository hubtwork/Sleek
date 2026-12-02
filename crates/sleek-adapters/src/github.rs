//! Narrow repository metadata access through the user's installed GitHub CLI.
use serde::Deserialize;
use sleek_core::workspace::{GitHubRead, GitHubRepository, GitHubTarget};
use std::process::{Command, Stdio};

pub struct GhRepository;

#[derive(Deserialize)]
struct Metadata {
    full_name: String,
    default_branch: String,
    private: bool,
}

impl GitHubRead for GhRepository {
    fn repository(&self, target: &GitHubTarget) -> Result<GitHubRepository, String> {
        let hostname = target.hostname();
        let endpoint = format!("repos/{}", target.repository());
        let output = Command::new("gh")
            .args(["api", "--hostname", hostname, "--method", "GET", &endpoint])
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env_remove("GH_DEBUG")
            .env_remove("GH_REPO")
            .env_remove("GH_HOST")
            // Host-independent env tokens override gh's stored host account.
            // Do not let one be sent to a different registered Enterprise host.
            .env_remove("GH_TOKEN")
            .env_remove("GITHUB_TOKEN")
            .env_remove("GH_ENTERPRISE_TOKEN")
            .env_remove("GITHUB_ENTERPRISE_TOKEN")
            .stdin(Stdio::null())
            .output()
            .map_err(|_| "could not start gh; install GitHub CLI to use project github")?;
        if !output.status.success() {
            return Err(format!(
                "could not read {} on {hostname} with gh; verify repository access and gh authentication for this host",
                target.repository()
            ));
        }
        let metadata: Metadata = serde_json::from_slice(&output.stdout)
            .map_err(|_| "gh did not return repository metadata")?;
        if !metadata.full_name.eq_ignore_ascii_case(target.repository()) {
            return Err("GitHub returned a different repository identity than configured".into());
        }
        Ok(GitHubRepository {
            full_name: metadata.full_name,
            default_branch: metadata.default_branch,
            private: metadata.private,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_url_is_not_a_github_identity() {
        assert!(GitHubTarget::parse("https://github.com", "owner/repo").is_err());
        assert!(GitHubTarget::parse("ssh-alias", "owner/repo").is_err());
        assert!(GitHubTarget::parse("git.example.com", "owner/../repo").is_err());
        assert_eq!(
            GitHubTarget::parse("Git.Example.com", "Owner/repo.git")
                .unwrap()
                .hostname(),
            "git.example.com"
        );
    }
}

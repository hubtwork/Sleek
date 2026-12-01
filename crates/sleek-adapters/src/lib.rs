//! Agent-specific projections. New adapters should not change workflow policy.

use sleek_core::Adapter;

pub struct Codex;
pub struct Claude;

impl Adapter for Codex {
    fn entrypoint(&self) -> &'static str {
        "AGENTS.md"
    }

    fn render(&self, policy_path: &str) -> String {
        format!(
            "# Sleek workflow\n\nBefore editing, read and follow [{policy_path}]({policy_path}).\n"
        )
    }
}

impl Adapter for Claude {
    fn entrypoint(&self) -> &'static str {
        "CLAUDE.md"
    }

    fn render(&self, policy_path: &str) -> String {
        format!("# Sleek workflow\n\n@{policy_path}\n")
    }
}

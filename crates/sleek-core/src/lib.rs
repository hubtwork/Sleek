//! Agent-independent workflow and integration contract.

pub const POLICY_PATH: &str = ".sleek/workflow.md";
pub const DEFAULT_POLICY: &str = include_str!("workflow.md");

/// An adapter projects the shared workflow into an agent's native instructions.
pub trait Adapter {
    fn entrypoint(&self) -> &'static str;
    fn render(&self, policy_path: &str) -> String;
}

pub mod managed;

pub mod knowledge;
pub mod workspace;

pub mod observability;

pub mod feedback;

# Architecture

The shared workflow is the source of truth for a target project. Agent-specific
files only bridge discovery and loading. Adapter additions should not alter
policy or require a model-specific dependency in the core.

| Crate | Owns | Does not own |
| --- | --- | --- |
| sleek-core | Shared default policy and adapter contract | Agent providers, paths on the host, CLI |
| sleek-adapters | Native filenames and rendered entry points | Policy decisions, reading or writing files |
| sleek (CLI) | Argument parsing, adapter selection, create-only writes | Agent permissions or tool-call enforcement |

## First milestone

- A single executable; no runtime dependencies or network access for initialization.
- First-party adapters for Codex and Claude Code. Another agent can follow the
  shared policy manually; native discovery is not implied without an adapter.
- Existing instructions and project customizations are not replaced.
- No hooks, agent processes, worktree manager, or automated merges yet.
- Next: validate instruction loading in real Codex and Claude Code sessions
  against the same low-risk and design-sensitive tasks. Then wire release
  binaries for macOS, Linux and Windows so installation need not require Rust.

A useful test of the harness is whether it applies the same rules to both agents
without making ordinary changes slower. Keep policy guidance separate from
machine-checkable rules such as architecture tests or branch protections.

# Sleek

One repository workflow, native entry points for different coding agents.

Sleek is an early Rust CLI. It installs a shared workflow into a project and
writes lightweight agent adapters. It doesn't run an agent or require a
provider SDK, API key, or server.

## Install from this checkout

With Rust and Cargo available:

```sh
cargo install --locked --path crates/sleek-cli
```

From the target project's root:

```sh
sleek init all
# Or choose a single agent:
sleek init codex
sleek init claude

# Preview a native entry point without changing anything:
sleek render claude
```

Both agents refer to `.sleek/workflow.md`. Codex receives a pointer from
`AGENTS.md`; Claude Code uses the import in `CLAUDE.md`. Start a new agent
session from the project to pick up the instructions. If an entry point already
exists, Sleek keeps it intact. Review the output of `sleek render <agent>`
and merge the pointer yourself. Commit the shared workflow and chosen entry
points so everyone has the same conventions.

## Architecture

`sleek` (CLI and filesystem) → `sleek-adapters` (agent-native documents) →
`sleek-core` (shared workflow and adapter contract). The CLI also uses the core.
Neither the core nor the adapters read or write the host filesystem.

See [architecture and roadmap](docs/architecture.md). The checked-in policy is
guidance, not a sandbox or a substitute for CI controls.

## Verify

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

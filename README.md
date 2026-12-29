<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/sleek-mark-dark.svg">
    <img src="docs/assets/sleek-mark-light.svg" alt="Sleek guide-rail mark" width="88" height="88">
  </picture>
  <h1>Sleek</h1>
  <p><strong>Hand off the task, not the same explanation.</strong></p>
  <p><strong>English</strong> · <a href="README.ko.md">한국어</a></p>
</div>

Sleek gives the coding agent you already use a shared repository workflow and a separate Git worktree for each task. Define how work starts once, then point Codex, Claude Code, or Gemini CLI at the same project instructions.

**[Install](#install)** · **[Try one task](#try-one-task)** · **[Releases](https://github.com/hubtwork/Sleek/releases)** · **[Contribute](CONTRIBUTING.md)**

## Install

On macOS or Linux with Homebrew:

```sh
brew install hubtwork/tap/sleek
sleek --version
sleek setup --dry-run
```

Setup previews which local agent profiles Sleek found. To attach one, run `sleek setup --apply --agent codex`, or substitute `claude` or `gemini`. Omit `--agent` to attach all discovered profiles. If a profile is missing, start the agent once and preview again. Open a new agent session after setup.

Homebrew installs the binary, not agent configuration. Sleek attaches only when you apply the plan. It preserves text outside its managed blocks and does not change the agent's settings or permissions. After an upgrade, `sleek sync` refreshes previously approved attachments; `sleek doctor` only reports on-disk state. For a custom profile directory, pass `--agent <id> --profile <absolute-directory>`.

<details>
<summary>Prebuilt binaries and source installation</summary>

Choose your OS and architecture on [GitHub Releases](https://github.com/hubtwork/Sleek/releases). Compare the archive's digest with `SHA256SUMS` before extracting it. Use `shasum -a 256 <archive>` on macOS, `sha256sum <archive>` on Linux, or `Get-FileHash <archive> -Algorithm SHA256` in PowerShell. Put `sleek` (`sleek.exe` on Windows) in `~/.sleek/bin` and add that directory to your PATH.

To build from a Sleek checkout with Rust and Cargo:

```sh
cargo install --locked --path crates/sleek-cli --root "$HOME/.sleek"
export PATH="$HOME/.sleek/bin:$PATH"
```

On Windows, run the Cargo command in PowerShell and add `$HOME\.sleek\bin` to your user PATH instead of running the shell export.

</details>

## Try one task

**Share the project rules.** At the root of a repository you trust:

```sh
sleek init all
```

Edit `.sleek/workflow.md` and commit it with the host entry points your team uses: `AGENTS.md`, `CLAUDE.md`, or `GEMINI.md`. An existing entry point is left untouched; use `sleek render claude` (or another host) to preview what to add, then add the reference yourself.

**Open an isolated task worktree.** Set the base branch to a real branch in the example repository:

```sh
sleek project add demo --description "Demo app" --local "$PWD" --branch main
sleek workspace open demo fix-typo --json
```

Use the returned `path` to edit, test, or start an agent session. For a registered remote, Sleek resolves and refreshes its default branch before opening a workspace. If refresh fails, Sleek does not silently open against a stale baseline. Git is required; GitHub CLI is not required for worktrees.

**Review and clean up deliberately.** After integrating the change through your project's normal PR workflow, leave the task directory and preview cleanup with `sleek workspace close demo fix-typo --dry-run --json`. Sleek does not delete worktrees automatically and can refuse cleanup to protect local files or task history. See [workspace safety and recovery](docs/workspaces.md), especially if your project uses squash merges.

## What Sleek does today

| Tool | What it handles |
| --- | --- |
| [Shared project instructions](docs/architecture.md) | Connects the same policy to Codex, Claude Code, and Gemini CLI through their native entry-point files. |
| [Managed workspaces](docs/workspaces.md) | Opens task-specific Git worktrees from registered sources without editing the original checkout. |
| [Commit-pinned inspection](docs/project-inspection.md) | Reads full files or inclusive line ranges and searches a whole snapshot, literal file or directory. |
| [Local operation history](docs/observability.md) | Records outcomes of supported Sleek operations locally and shows them in `sleek dashboard`. It is not a conversation log or a record of everything an agent ran. |
| [Local proposals](crates/sleek-cli/skills/workspace/SKILL.md) | Review unapproved candidates with `sleek knowledge list`. After reviewing a moved project frame, explicitly reclassify the ledger with `sleek knowledge reframe`. |

Sleek does not run the model or bypass native consent. Instructions can guide an agent, but Sleek does not prove the host loaded or followed them. A Git worktree is not a process sandbox, and repository policies do not replace CI or branch protection. Sleek needs no model-provider SDK, API key, or server.

The user starter lives in `~/.sleek/workflow.md` by default. Existing project policies stay project-owned when the starter changes. See the [architecture and roadmap](docs/architecture.md) for what is planned versus shipped.

**[Contribution guide](CONTRIBUTING.md)** · **[Security policy](SECURITY.md)** · **[MIT License](LICENSE)**
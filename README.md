# Sleek

[한국어](README.ko.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/sleek-mark-dark.svg">
  <img src="docs/assets/sleek-mark-light.svg" alt="Sleek guide-rail mark" width="84" height="84">
</picture>

One repository workflow, native entry points for different coding agents.

Sleek is a Rust CLI for sharing project instructions across Codex, Claude Code,
and Gemini CLI. It writes the entry points each agent expects and points them to
one policy. It does not run agents or require a provider SDK, API key, or server.

## Install

The default Sleek home is `~/.sleek`. Homebrew manages its own copy of the
executable and puts it on your PATH; Sleek initializes its home when you first
run `sleek setup` or `sleek init`. A standalone installation uses
`~/.sleek/bin` for the executable.

### Homebrew (macOS and Linux)

Install the latest published release and preview which local agent profiles will change:

```sh
brew install hubtwork/tap/sleek
sleek setup --dry-run
```

If the preview looks right, run `sleek setup --apply`. If no profiles are found,
start an agent once and run the preview again.

Homebrew only manages its binary. Attaching an agent is a separate, explicit
action in your user session. Applying a plan never edits agent settings or
changes their permissions.

### Prebuilt binaries

Download the archive for your operating system and architecture from
[GitHub Releases](https://github.com/hubtwork/Sleek/releases). Compare the
archive's SHA-256 digest with its entry in the release's `SHA256SUMS` file
(for example, use `shasum -a 256 <archive>` on macOS, `sha256sum <archive>` on
Linux, or `Get-FileHash <archive> -Algorithm SHA256` in PowerShell). Extract the
archive, which contains the executable and `LICENSE`. Place `sleek` (or
`sleek.exe` on Windows) in `~/.sleek/bin`, and add that directory to your PATH.

### From source

With Rust and Cargo installed, run these commands from the Sleek checkout on
macOS or Linux:

```sh
cargo install --locked --path crates/sleek-cli --root "$HOME/.sleek"
export PATH="$HOME/.sleek/bin:$PATH"
sleek setup
sleek --version
```

Add the PATH line to your shell configuration if you want it to persist. On
Windows, run `cargo install --locked --path crates/sleek-cli --root "$HOME/.sleek"`
in PowerShell and add `$HOME\.sleek\bin` to your user PATH.

## Attach to local agents

```sh
sleek setup --dry-run                    # report native paths, without writing
sleek setup --apply                      # attach all discovered local profiles
sleek setup --apply --agent claude       # or attach just one
sleek doctor                             # report on-disk state; no agent login required
sleek sync                               # refresh previously approved attachments
```

Use `--agent <id> --profile <absolute-directory>` for a known custom native
configuration directory. Without an explicit path, Sleek uses the agent's
normal home and documented environment overrides. Start the agent at least
once if its profile directory does not exist. Sleek will not guess a custom
Gemini context filename or create agent profile directories.

The global files point to `~/.sleek/workflow.md`. Existing text outside Sleek's
managed section stays intact. Run `sleek sync` after `brew upgrade` to check
for changes immediately; normal `setup` or `init` also checks previously
authorized attachments, never new profiles. Resolve reported drift before
refreshing a changed section. Restart agent sessions so the host can reload
instructions. `doctor` does not claim that an agent loaded or obeyed them.

## Set up a project

Run these commands from the target project's root:

```sh
sleek init all
# Or choose one agent: sleek init codex / sleek init claude / sleek init gemini

# Preview an entry point without writing any files:
sleek render claude
```

Sleek creates `~/.sleek/workflow.md` as a reusable starter. Edit it to set
your defaults for future projects, or set `SLEEK_HOME` to an absolute path
to use a different home. `sleek init` copies the starter into a project only
when its own policy does not exist. Edit the project's `.sleek/workflow.md`
to change its rules.
Codex reads the pointer in `AGENTS.md`; Claude Code and Gemini CLI import
the policy through `CLAUDE.md` and `GEMINI.md`. If Sleek finds an existing entry point, it keeps it intact. Use
`sleek render <agent>` to preview the text and merge the pointer yourself.
Commit the project policy and the chosen entry points, then start a new agent
session. The home directory is per-user; it does not replace the repository
policy. In a nested launch, a host can require consent to load a repo policy
outside the startup directory (for example, Claude Code's external imports).
If the policy isn't available, start from the Git root or approve the native
request; Sleek doesn't bypass it.

## Architecture

- `sleek-core`: shared workflows and the adapter contract.
- `sleek-adapters`: agent-specific entry-point rendering.
- `sleek`: commands and filesystem operations.

See [architecture and roadmap](docs/architecture.md). The policy supplies
instructions, not a sandbox or a substitute for CI controls.

## Contributing

Read the [contribution guide](CONTRIBUTING.md) before opening a PR, and use the
[security policy](SECURITY.md) for private security reports.

## License

Sleek is licensed under the [MIT License](LICENSE). The English license text
in `LICENSE` is authoritative.

## Managed coding workspaces

Managed workspaces are available in Sleek v0.2.0 and require Git, but not GitHub CLI. Register a
project once, then ask an attached coding agent to work on it by name:

```sh
sleek project add demo --description "Demo app" --local /absolute/path/to/demo --branch main
# Or use the remote's current default branch:
sleek project add upstream --description "Upstream app" --remote https://example.org/team/app.git
sleek project list --json
```

Run `sleek setup --apply` for new host profiles or `sleek sync` for existing
attachments. The shared bootstrap tells agents how to read the bundled
`sleek workspace skill`; the skill calls
`sleek workspace open <project-id> <task-id> --json` and uses the returned path.
This does not guarantee that a particular host or model follows the instruction.
Register only trusted Git sources. Remote authentication uses existing Git
configuration; do not put credentials in URLs.

Sleek stores project descriptions and sources in `~/.sleek/sandbox/projects.toml`,
an isolated bare reference repository per project under `sandbox/projects/`,
and task checkouts under `sandbox/worktrees/<project-id>/<task-id>/`. Local
projects use the configured branch's committed HEAD, regardless of which branch
is checked out. Remote projects re-read the default branch on each open.
A failed refresh never opens a stale workspace. The original checkout and
existing task branches are left alone. Worktrees are not an OS security boundary
and Sleek does not clean them up automatically.

To inspect committed code without opening a worktree, see [registered project inspection](docs/project-inspection.md)
for commit-pinned search and read, and how to declare an optional GitHub API target.

Discover and clean up managed workspaces explicitly:

```sh
sleek workspace list demo --json
sleek workspace close demo task-id --dry-run --json
sleek workspace close demo task-id --json
```

See [workspace safety and recovery](docs/workspaces.md).

Sleek also records its own operation outcomes locally. See [local observability](docs/observability.md) for the commands, privacy boundary, and opt-out.

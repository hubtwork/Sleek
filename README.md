# Sleek

One repository workflow, native entry points for different coding agents.

Sleek is a Rust CLI for keeping project instructions in sync across Codex and
Claude Code. It writes the entry points those agents expect and gives both a
shared policy. It does not run agents or require a provider SDK, API key, or
server.

## Install

The default Sleek home is `~/.sleek`. Homebrew manages its own copy of the
executable and puts it on your PATH; Sleek initializes its home when you first
run `sleek setup` or `sleek init`. A standalone installation uses
`~/.sleek/bin` for the executable.

### Homebrew (planned)

Once the first release is available in the tap:

```sh
brew install hubtwork/tap/sleek
sleek setup
```

### Prebuilt binaries (planned)

Once a [GitHub release](https://github.com/hubtwork/Sleek/releases) is published,
download the archive for your operating system and architecture. Compare the
archive's SHA-256 digest with its entry in the release's `SHA256SUMS` file
(for example, use `shasum -a 256 <archive>` on macOS, `sha256sum <archive>` on
Linux, or `Get-FileHash <archive> -Algorithm SHA256` in PowerShell). Extract the
archive, place `sleek` (or `sleek.exe` on Windows) in `~/.sleek/bin`, and add that
directory to your PATH.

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

## Set up a project

Run these commands from the target project's root:

```sh
sleek init all
# Or choose one agent: sleek init codex / sleek init claude

# Preview an entry point without writing any files:
sleek render claude
```

Sleek creates `~/.sleek/workflow.md` as a reusable starter. Edit it to set
your defaults for future projects, or set `SLEEK_HOME` to an absolute path
to use a different home. `sleek init` copies the starter into a project only
when its own policy does not exist. Edit the project's `.sleek/workflow.md`
to change its rules.
Codex reads the pointer in `AGENTS.md`; Claude Code imports the policy through
`CLAUDE.md`. If Sleek finds an existing entry point, it keeps it intact. Use
`sleek render <agent>` to preview the text and merge the pointer yourself.
Commit the project policy and the chosen entry points, then start a new agent
session. The home directory is per-user; it does not replace the repository
policy.

## Architecture

- `sleek-core`: shared workflows and the adapter contract.
- `sleek-adapters`: agent-specific entry-point rendering.
- `sleek`: commands and filesystem operations.

See [architecture and roadmap](docs/architecture.md). The policy supplies
instructions, not a sandbox or a substitute for CI controls.

## Contributing

Read the [contribution guide](CONTRIBUTING.md) before opening a PR, and use the
[security policy](SECURITY.md) for private security reports.

No open-source license has been selected yet. Public access to this repository
is not an open-source license.

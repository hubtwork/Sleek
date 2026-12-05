# Contributing to Sleek

[한국어](CONTRIBUTING.ko.md)

Sleek is early. For a bug, file an issue with the command, expected and actual
behavior, Sleek version, and operating system. Use a small test project if you
can, and remove credentials and private repository details. Report security
concerns through [SECURITY.md](SECURITY.md), not a public issue.

For a feature or a change to the project policy, the user-facing CLI, or the
adapter contract, discuss the scope before writing a large patch. Explain who
needs the change and what would count as done.

## Develop and verify

Use stable Rust and run the checks from the repository root:

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings -F dead_code
cargo test --locked --workspace
python3 -B scripts/check_crate_boundaries.py
```

Review the [code quality rules](AGENTS.md#code-quality) as well: CI
checks the crate graph and compiler-detectable dead code; review covers deep
modules and the need for each comment and test.

When changing the CLI, try it from a disposable project root so existing
instructions stay untouched. Add a regression test when it protects an
observable behavior. Keep filesystem and agent-specific behavior outside
`sleek-core`. Update both README versions when a CLI command or install path changes.

## Submit a change

Open a pull request against `main` from a topic branch or fork. Keep the diff
focused, list what you verified, and call out any compatibility impact. Changes
to `main` go through PRs, not direct or force pushes. The required **CI gate**
must pass before merge. Do not include credentials, private prompts, or logs
from projects you do not have permission to share.

Every PR, including docs-only changes, needs end-to-end verification of its
final revision and an image of the actual result in the PR body. For
non-runtime changes, run `cargo test --locked -p sleek --test cli`. Use a
terminal capture, rendered log excerpt, or UI screenshot. Link the CI run
when applicable and keep the PR in draft while verification or evidence is
missing or failing. See [AGENTS.md](AGENTS.md) for repository rules.

## Release checklist (maintainers)

1. Change the workspace package version in `Cargo.toml` and regenerate
   `Cargo.lock` in the same PR. Merge that PR after CI passes.
2. In GitHub Actions, manually run **Release** on `main` to verify all target
   archives and checksums without publishing.
3. From GitHub Actions, run **Release** on `main` with **publish** enabled
   to create the matching version tag and publish. Alternatively push an
   existing matching `vX.Y.Z` tag. The workflow rejects tags outside `main`.
4. Check the GitHub release for the per-platform archives, `SHA256SUMS`, and
   `sleek.rb`. If the tap automation opened a formula PR in
   `hubtwork/homebrew-tap`, review and merge it. If not, use the attached
   `sleek.rb` to open the tap PR manually. Confirm the Homebrew installation
   after the formula is merged. For automatic tap PRs, configure a Sleek
   Actions secret named `TAP_REPO_TOKEN` with access only to
   `hubtwork/homebrew-tap` and read/write Contents and Pull requests permissions.
   Never share the token in a PR or issue.
5. Run **Homebrew smoke** on `main` with the released version (without the
   `v`). It installs from the real tap and checks attachment in disposable
   profiles on macOS and Linux.

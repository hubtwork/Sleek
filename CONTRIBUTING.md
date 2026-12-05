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

Open a pull request against `develop` from a topic branch or fork. State one
reviewable scope, its acceptance criteria, and any compatibility impact. Use
squash merge after the required **CI gate** passes. Never push directly or
force-push to `develop` or `main`. Do not include credentials, private prompts,
or logs from projects you do not have permission to share.

Every PR, including docs-only changes, needs end-to-end verification of its
final revision and an image of the actual result in the PR body. For
non-runtime changes, run `cargo test --locked -p sleek --test cli`. Use a
terminal capture, rendered log excerpt, or UI screenshot. Link the CI run
when applicable and keep the PR in draft while verification or evidence is
missing or failing. See [AGENTS.md](AGENTS.md) for repository rules.

## Release checklist (maintainers)

1. Prepare the intended version in `Cargo.toml` and regenerate `Cargo.lock`
   together in a topic PR to `develop`. A release may include several PRs;
   merging any of them to `develop` does not publish.
2. Open a same-repository `develop` → `main` RC PR. List the intended version,
   included PRs, and install or upgrade acceptance evidence. After the required
   gate passes, use **Create a merge commit**. **Release** validates the exact
   two-parent RC merge SHA and tests, builds, and packages that revision.
   A manual **Release** run on `main` or `develop` is package-only.
3. For the migration drill, leave the Sleek Actions repository variable
   `SLEEK_ENABLE_RC_PUBLISH` unset or false. Confirm successful packaging and
   that publish and tap jobs were skipped. Do not change the release version,
   create a tag, or publish a release or tap update for this drill. After the
   transition rules are in place, set `SLEEK_REQUIRE_RC=true` so **CI gate**
   rejects non-RC PRs to `main`.
4. For a real RC, maintainers enable publishing only after the drill and branch
   protections are verified. The workflow publishes the archives, `SHA256SUMS`,
   and `sleek.rb` and binds the matching version tag to the RC merge SHA.
   Existing published assets are not replaced. Never initiate a release by
   pushing a tag: a tag on a historical revision can still select that
   revision's older workflow. Keep release tag creation protected; verify
   publisher access before enforcing it.
5. The release workflow proposes the generated formula on
   `release/sleek-vX.Y.Z` in `hubtwork/homebrew-tap`. Configure the
   `TAP_REPO_TOKEN` Actions secret with Contents and Pull requests read/write
   only for that tap; never log or share it. Require **Sleek tap gate** before
   promoting the checked formula-only PR, without bypassing protection. If
   promotion is unavailable, leave the candidate for an authorized maintainer.
   Confirm the public tap through **Homebrew smoke** on Sleek `main` using the
   published version without `v`. A GitHub release alone is not Homebrew delivery.

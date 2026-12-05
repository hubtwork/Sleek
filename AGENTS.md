# Working on Sleek

These are rules for developing this repository, not instructions shipped to Sleek
users. See the [architecture](docs/architecture.md) and [contribution guide](CONTRIBUTING.md).

## Architecture

- Keep the existing three-crate boundary. `sleek-cli` is an inbound adapter:
  parse inputs, call a public core use case, and format outputs. Compose
  implementations at the binary entrypoint.
- Put product policy and use-case orchestration in capability-focused deep
  modules in `sleek-core`. Keep public APIs outcome-oriented and internal steps
  private. Put outbound port contracts next to the capabilities that need them.
- Implement outbound Git, filesystem, and host integrations in
  `sleek-adapters`. The core must not depend on CLI, subprocess, filesystem,
  agent SDK, or concrete adapter implementations. Keep one shared skill;
  skills call complete CLI operations rather than reimplementing workflows.
- Do not create abstractions for every low-level call or mix unrelated
  refactors into feature changes.

## Code quality

- Write code that explains what it does. Keep a comment only for a non-obvious
  rationale, invariant, compatibility constraint, or public API contract.
  Remove comments that repeat the code or describe behavior that no longer exists.
- Add a test only when it gives distinct protection to an observable behavior,
  invariant, regression, or boundary. Use the smallest suitable level. Prefer
  extending an existing test over duplicating its guarantee, and remove tests
  for behavior that no longer exists.
- Remove confirmed dead code, stale branches, and unused helpers in the scope
  of the change. Do not suppress dead-code diagnostics or delete a public or
  supported platform path solely because one local run did not use it.
- CI checks declared workspace dependency directions and compiler-detectable
  dead code. Reviewers still verify that modules hide complexity, comments and
  tests earn their place, and unused paths are not retained speculatively.

## Pull requests and evidence

- Submit one independently reviewable change per topic PR and state its acceptance
  criteria. Target `develop` and squash merge after **CI gate** passes.
- Only a same-repository `develop` → `main` release candidate (RC) PR may advance
  `main`; use a merge commit, not squash or rebase. Never push directly or
  force-push to either protected branch. An ordinary PR is not a release unit.
- Every PR, including documentation-only changes, must run an end-to-end
  check on its final revision and include an image of the actual result in its
  PR body. For docs-only or non-runtime changes, run the existing CLI E2E smoke
  suite: `cargo test --locked -p sleek --test cli`.
- Show the scenario, command or user action, and visible outcome in a terminal
  capture, rendered log excerpt, or UI screenshot. Link the source CI run when
  applicable and state what was not exercised. On failure or a missing image,
  keep the PR in draft or mark it not ready for merge; never substitute artwork
  or an earlier run. Refresh stale evidence after changes. Remove secrets and
  private data before posting any image.
- Required verification must not rely on GitHub API credentials, model logins,
  or live third-party services. Use temporary Git fixtures and disposable
  profiles; real native-agent smoke tests are supplemental, not CI gates.

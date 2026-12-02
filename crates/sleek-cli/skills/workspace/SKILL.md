---
name: sleek-workspace
description: Open, inspect, and safely close managed Git worktrees for registered Sleek projects.
---

# Sleek workspace

Use when the user requests a coding change in a Sleek-managed project. This is
not a requirement for read-only questions or unrelated repositories.

1. Run `sleek project list --json` and match the request to a registered project
   ID. If the project is ambiguous, ask. Do not infer the repository from a
   similarly named folder or auto-register an unknown project.
2. Choose a short, unique, lowercase task ID and run
   `sleek workspace open <project-id> <task-id> --json`.
3. Use the returned absolute `path` for edits and tests. Read the worktree's
   instructions before editing. Do not modify the original checkout.
4. Use `sleek workspace list [<project-id>] --json` to find existing tasks.
   Do not close or push a workspace merely because a session is ending.
   If the user asks to close it, preview from outside the task directory with
   `sleek workspace close <project-id> <task-id> --dry-run --json`.
   Only with authorization for that exact task, run the same command without
   `--dry-run`. Close keeps the task branch.
5. On failure, preserve the workspace and report the precise blocker. Do not
   run a forced Git removal, prune registrations, or clear user files to make
   the check pass. If commits are not reachable from the last fetched baseline,
   integrate them through the project's normal workflow and refresh the baseline
   by opening another workspace before retrying. A squash merge may not make
   the original commits reachable. If needed, preview with
   `--keep-unshared --dry-run` and explain that the branch is retained only
   locally as far as Sleek can verify. Apply `--keep-unshared` only after the user
   separately confirms that exact task and local branch. It does not bypass
   any file or Git ownership checks.

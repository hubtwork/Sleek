---
name: sleek-workspace
description: Open a managed Git worktree to implement a coding task in a registered Sleek project.
---

# Sleek workspace

Use when the user requests a coding change in a Sleek-managed project. This is
not a requirement for read-only questions or unrelated repositories.

1. Run `sleek project list --json` and match the request to a registered project
   ID. If the project is ambiguous, ask. Do not infer the repository from a
   similarly named folder or auto-register an unknown project.
2. Choose a short, unique, lowercase task ID and run
   `sleek workspace open <project-id> <task-id> --json`.
3. Use the returned absolute `path` as the working directory for project edits
   and tests. Read the instructions in that worktree before editing. Do not edit
   the reference repository or the user's original checkout.
4. On failure, report the error. Do not fall back to a stale ref or manually
   assemble Git commands. Do not auto-delete the worktree, push, or open a PR
   merely because the worktree was created.

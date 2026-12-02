---
name: sleek-workspace
description: Open, list, preview, and safely close managed Git worktrees for registered Sleek projects.
---

# Sleek workspace

Use for coding changes in a registered Sleek project or explicit requests to
manage Sleek workspaces. Ordinary read-only questions about repository code do
not need a new workspace. Listing and previewing existing workspaces never open
one.

- **Start a coding task:** Run `sleek project list --json` and match the request
  to a registered project ID. If ambiguous, ask; do not infer a repository from
  a folder name or auto-register it. Pick a unique lowercase task ID and run
  `sleek workspace open <project-id> <task-id> --json`. Use the returned
  absolute path for edits and tests, and read its repository instructions first.
  Do not modify the original checkout.
- **List:** Run `sleek workspace list [<project-id>] --json` to find managed
  tasks. Display their task IDs and branches. For a listing-only request, stop
  here.
- **Preview:** Resolve the exact project and task without guessing. From outside
  the task directory, run
  `sleek workspace close <project-id> <task-id> --dry-run --json`.
  Report readiness or the blocker. A preview-only request is not permission to
  close.
- **Close:** Only if the dry-run is ready and the user authorized closing that
  exact task, run the same command without `--dry-run`. Report the result and
  that the task branch is retained. Do not close or push merely because a
  session is ending.
- **If blocked:** Preserve the workspace, give the reason and the next safe
  action. If files are in the way, ask the user what should be retained before
  applying any change. If locked or inconsistent, report it and leave it for
  repair. Never force removal, prune registrations, or manually delete files
  or worktrees to bypass a check. If commits are not reachable from the last
  fetched baseline, integrate through the normal project workflow; opening a
  different task can refresh the baseline. A squash merge may not make the
  original commits reachable. If needed, preview with `--keep-unshared --dry-run`
  and explain that the retained local branch may be the only verified copy.
  Apply `--keep-unshared` only after separate confirmation for that exact task
  and local branch. It does not bypass any file, lock, or ownership guard.

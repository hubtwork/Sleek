# Managed workspaces

[한국어](workspaces.ko.md)

Sleek opens a task on an isolated Git worktree. It does not sandbox processes,
contain untrusted code, or grant permissions on the original checkout.
Only register repositories you trust.

1. Register a project once. Use `sleek workspace open PROJECT TASK --json`.
   Its `path` is for edits and tests. If non-null, `scratch` is for disposable
   notes, logs and temporary test output. Sleek reserves `.sleek/scratch/`
   only when the path is not owned by the repository. The scratch directory
   ignores its own contents; never force-add them. If the path collides, use a
   task-specific OS temporary directory outside the checkout instead.
2. Discover checkouts with `sleek workspace list [PROJECT] --json`. This is a
   view of managed Git registrations, not a list of files under Sleek Home.
   Locked and prunable records remain visible; detached records have no branch.
3. Stop editing or running tests in the task. From a different directory, run
   `sleek workspace close PROJECT TASK --dry-run --json`. This uses local data
   only and makes no changes. Review anything in scratch before deleting it.
4. If ready, run the same command without `--dry-run`. Sleek repeats validation,
   calls Git's normal worktree removal without force, and verifies both the
   worktree directory and its registration are gone. The task branch stays.
   For a new task, choose a new ID rather than reusing a closed branch's name.

Sleek refuses to close a locked or inconsistent worktree and protects staged,
modified, untracked, and ignored files outside its owned scratch. Existing
workspaces created before scratch ownership was recorded have no automatic
disposable directory. Sparse indexes, assume-unchanged paths and submodules
are not supported by close. The code is not protection against concurrent
third-party changes to Git or files between verification and removal.

For a history blocker, the task tip must be an ancestor of the **last locally
fetched** baseline. Close never fetches or pushes. Integrate commits through
the project's normal workflow, then opening a different task can refresh its
baseline. A squash merge can leave the original task commits unreachable;
normal close keeps that workspace. If you accept the task branch as the only
verified copy, first preview using `--keep-unshared --dry-run`, then apply
`--keep-unshared` explicitly. It only acknowledges the history check and does
not relax any file, lock, or ownership guard.

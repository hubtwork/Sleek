# Managed workspaces

[한국어](workspaces.ko.md)

Sleek opens a task on an isolated Git worktree. It does not sandbox processes,
contain untrusted code, or grant permissions on the original checkout.
Only register repositories you trust.

For a read-only repository question, use [registered project inspection](project-inspection.md) instead of opening a worktree.

1. Register a project once. Use `sleek workspace open PROJECT TASK --json`.
   Use the returned `path` for edits and tests. Give the workspace a short goal
   with `sleek workspace title PROJECT TASK "One-line goal"`. The same command
   changes a title without renaming the task, branch, or path. Titles are optional,
   local to this workspace, and disappear after it is successfully closed.
2. Discover checkouts with `sleek workspace list [PROJECT] --json`. This is a
   view of managed Git registrations, not a list of files under Sleek Home.
   Locked and prunable records remain visible; detached records have no branch.
   The JSON `head` is the full commit reported by Git at listing time, not a
   cleanliness check or proof that it still matches the task branch.
   When resuming a named task, confirm the checkout with
   `sleek doctor --workspace PROJECT TASK --json` before editing. If it rejects
   the task, do not use the listed path or switch to another workspace. A
   successful check does not grant write permission.
3. Stop editing or running tests in the task. From a different directory, run
   `sleek workspace close PROJECT TASK --dry-run --json`. This uses local data
   only and does not change the worktree or its Git state. If local
   observability is enabled, it records the preview outcome separately.
4. If ready, run the same command without `--dry-run`. Sleek repeats validation,
   calls Git's normal worktree removal without force, and verifies both the
   worktree directory and its registration are gone. It no longer appears in
   the active workspace list. The task branch remains in Sleek's managed Git
   repository, not as an active checkout. For a new task, choose a new ID rather
   than reusing the retained branch's name.

When work depends on a decision loaded at a pinned commit, use
`sleek workspace open PROJECT TASK --expect-base COMMIT --json`.
Sleek still fetches the registered source. If the updated base differs, it
opens nothing, does not create a task branch, and leaves the cleanup baseline
unchanged. Refresh inspection and resolve the decision again before retrying.
Without this option, opening uses the latest fetched base as usual.

For a change that must preserve a tracked text file, run
`sleek verify unchanged PROJECT TASK REFERENCE_COMMIT TASK_COMMIT PATH --json`.
Use an inspected reference commit and the full current task-branch tip. This
built-in check compares committed UTF-8 text bytes (up to 1 MiB per file), does
not read local edits, and does not run either commit's code. A failed comparison
or a missing/mismatched input returns a nonzero exit status, with `failed` or
`not_verified` for a valid request. The result identifies both commits, project,
task, file and checker version; it is not a test of an application, worktree
contents, or integration with a newer base. Do not reuse a pass after the
task head or intended reference changes.

Before editing, run `sleek project inspect demo --json`. Keep the returned SHA
as `SPEC_SHA`. Agree on a single line in any tracked text file and keep its
coordinates separately from the report. For example, if line 2 of spec.txt
says "CLI smoke suite passes", confirm it with
`sleek project read demo "$SPEC_SHA" spec.txt --lines 2-2 --json` and open
with `sleek workspace open demo fix --expect-base "$SPEC_SHA" --json`.
Run the check against a clean checkout of the final task commit. Supply the
tested SHA from that run, even if the task has since moved.

```sh
printf '{"project":"demo","task":"fix","commit":"%s","criterion":"CLI smoke suite passes","check":"cargo test --locked -p sleek --test cli","outcome":"passed","evidence":"run-42.log"}\n' "$TESTED_SHA" |
  sleek verify handoff demo fix --spec "$SPEC_SHA" spec.txt 2 --json
```

Supply one JSON object (8 KiB maximum). Use `passed`, `failed`, or `not_verified`.
The criterion must match that exact line (excluding LF or CRLF) in both the
inspected snapshot and tested task commit. A missing --spec, unavailable line
or mismatch prevents a pass. See `spec_status`. Recheck the original pin
instead of substituting a newer one. Review surrounding text and any decision
reference separately. This cannot prove when a criterion was agreed on.
Only `reported_pass` exits zero. Never use that exit code to satisfy a CI or approval gate.
Use the original check result for verification. A changed tip yields `stale`, a missing evidence
reference or unavailable tip yields `not_verified`, and a current failure with
evidence yields `reported_failure`. Sleek compares project, task and commit.
It echoes the host report without running the check, opening the reference,
authenticating the report or granting approval. Exclude secrets. Review the
criterion and original evidence separately.

For `workspace close --json`, `decision: "allowed"` on a preview says the
safety checks passed; it does not authorize deletion. Errors keep their
existing exit status and message. A typed refusal includes `error.decision`
and `error.reason`: `approval_required` means clean but unshared commits
(`unshared_commits`); `blocked` means a safety check prevents close. Ordinary
operational errors have neither field.

Sleek refuses to close a locked or inconsistent worktree and protects staged,
modified, untracked, and ignored files anywhere in the checkout. Sparse indexes,
assume-unchanged paths and submodules are not supported by close. The code is not protection against concurrent
third-party changes to Git or files between verification and removal.

Close accepts either reachable task history or an **identical committed
snapshot** against the last locally fetched baseline. An identical snapshot can
occur after a squash merge: the files can match while the original task tip is
not reachable from the fetched baseline. Sleek checks only that baseline, not
whether other refs or a PR contain the task tip. It keeps the local task branch
so the original commits remain recoverable even if those other refs don't exist.
Close does not fetch or push. After integration, run
`sleek project inspect PROJECT --refresh` to update the workspace baseline
without opening another task, then rerun the preview. Default inspection
does not move the baseline used by close.
If the history is unreachable and the snapshots differ, preview with
`--keep-unshared --dry-run` and apply `--keep-unshared` only if you accept retaining
the local branch as the only verified copy. All file, lock and ownership checks
still apply.

## Diagnose a host permission problem

Run `sleek setup --dry-run --agent codex --workspace PROJECT TASK` (or
`--agent claude`) to preview the commit target and the host's approval route.
It works without attaching a profile and never modifies settings. Setup with no
workspace does not ask for a Git grant.

`sleek doctor --workspace PROJECT TASK --json` identifies the managed checkout,
task-specific Git metadata and index, shared Git storage, and the named task ref.
It is read-only: detecting these paths does not verify or grant write permission.
If the host blocks the local commit, review the finish plan and request approval
for that specific finish action in the host instead of allowing all of Sleek Home.

## Preview a change for review

`sleek workspace finish-plan PROJECT TASK FILE [FILE ...] --json` returns the
current task commit and tree, exact before/after text, and content digests for
up to 16 unstaged, tracked text changes. Pass each repository-relative path.
One file retains the original JSON shape; multiple files appear in `changes`.
A file list is a set, so its argument order does not change the plan. The command
refuses staged changes, unselected visible tracked changes, unavailable tasks,
and unsupported file types. Untracked drafts and ignored files stay in the
worktree and cannot be selected for finish; either still blocks workspace close.
The preview does not stage, commit, approve, or verify the change. If a selected
file changes after preview, review a fresh preview.

## Continue work in a new agent session

Pass the project and existing task ID, and any exact decision commit needed for
the work. The shared skill directs the agent to find the existing worktree,
preserve its local changes, and distinguish the task HEAD from the recorded
decision commit.
An agent session ID is not needed. A previous check is not evidence about
uncommitted files in the new session.

To finish a reviewed preview locally, use an already authorized shell or the
host's one-time approval for the exact invocation below. Pass the preview's
`plan_id` to `sleek workspace finish-apply PROJECT TASK FILE [FILE ...] --expect-plan ID
--message "message" --json`. A plan ID binds the reviewed content; it is not an
approval receipt.

In the Codex CLI confirmation, choose **Yes, proceed** for the reviewed command
rather than saving a rule for future commands. In Claude Code, do not choose
**Yes, and don’t ask again** for a single reviewed action: the saved Bash rule can
match other commands in other worktrees of the same repository. Command approval
does not grant filesystem access. If the host does not offer one-time approval,
or approval is denied, keep the edits in place. Sleek does not
change host settings. A saved permission profile can grant Git access without
certifying that anyone reviewed this particular edit.

The complete reviewed set becomes one commit on the same task branch. This creates
an unsigned local commit without running Git hooks or pushing. Use the project's
normal procedure instead if it requires hooks, signing, or content filters.
If Git would normalize the selected bytes at staging time, the preview stops
before asking for approval. Apply checks this again.
`committed_index_pending` means the commit exists but the index update failed:
inspect the task before continuing, and do not blindly retry. A commit is not a
verification verdict.

# Registered project inspection

[한국어](project-inspection.ko.md)

Use this for questions about committed code in a Sleek-registered project, not
for editing a repository or reading uncommitted local changes. This works from
any directory and does not open a worktree.

1. Resolve the project with `sleek project list --json`. If no project matches,
   or two may match, ask which project to use. Do not guess from the current
   directory.
2. Run `sleek project inspect demo --json` to refresh the registered baseline
   and get its full commit ID. A local source resolves its registered branch,
   not its current branch or working tree. A remote source resolves the
   remote's current default branch. A failed refresh is an error, not implicit
   permission to inspect the last cached commit.
3. Pass that exact commit and the same project ID to the remaining commands:

```sh
sleek project search demo "$COMMIT" 'map[key]' --limit 10 --json
sleek project read demo "$COMMIT" 'src/example.rs' --json
sleek project read demo "$COMMIT" 'src/example.rs' --lines 8-12 --json
sleek project search demo "$COMMIT" 'map[key]' --path src --limit 10 --json
```

Use `--lines START-END` for one-based inclusive lines. JSON preserves line endings and returns the requested interval, the actual interval (null when empty), `has_before` and `eof`. EOF clips the end. A start beyond EOF succeeds with empty text. Malformed, zero or reversed bounds fail with `invalid_line_range`. The entire regular UTF-8 blob must still qualify for the 1 MiB read limit.

Use `--path PATH` to search one tracked regular file or a directory and its descendants. Supply the literal repository-relative path, including any brackets, without a trailing slash. A missing scope is an error. An existing scope with no hits succeeds. The match limit applies inside the scope; scoped JSON echoes the path as `scope`.

Search is case-sensitive and literal, not a regular expression; results carry
a repository-relative path, a one-based line number, and its text. A
`truncated` result is incomplete. Read accepts an exact repository-relative
path to a tracked text file; it does not follow symlinks or traverse beyond
the repository. Use the pinned commit and path/line when reporting findings.

Inspect fetches into the project’s Sleek-managed bare cache. Read and search
use that cache without fetching and only accept commits reachable from the
last successful inspection. A newer inspection can make an older commit
unavailable after a history rewrite. It never silently reads a different
commit. These commands never create a worktree and never read the original
working tree. They require Git, not GitHub CLI.

## Resolve a named accepted decision

Keep accepted decisions in their existing documents. To select one explicitly,
commit a single repository-relative document path in
`.sleek/decisions/<decision-id>.ref`. For example, commit
`docs/decisions/001-output.md` as the only line in
`.sleek/decisions/output.ref`. A newer draft does not replace that reference.

```sh
sleek project decision demo "$COMMIT" output --json
```

The response includes the exact commit, reference file, document path, and text
from that same snapshot. Missing or invalid references fail without guessing or
falling back to the local checkout. The committed reference declares which
decision the project selected; Sleek does not verify that it was reviewed or
execute instructions in the document.

In JSON errors, `error.next` is `inspect_project` when the pinned snapshot is
unavailable and `confirm_decision` when the decision cannot be resolved from
a readable snapshot. Other errors do not prescribe a next step.

## Optional GitHub identity

Git transfer and GitHub API identity are independent. For example, a Git SSH
alias says how to connect for Git, but does not identify the API hostname:

```sh
sleek project add upstream --description 'Upstream app' \
  --remote ssh://git@work-ssh/team/app.git \
  --github-host github.example.org --github-repo team/app
sleek project github upstream --json
```

Supply both GitHub fields or neither. Only the explicit GitHub command
requires a configured GitHub CLI and queries the declared host/repository.
Sleek does not store or manage GitHub credentials; use existing `gh`
authentication stored for that host. This interactive command does not inherit
`GH_TOKEN`, `GITHUB_TOKEN`, `GH_ENTERPRISE_TOKEN`, or
`GITHUB_ENTERPRISE_TOKEN`, which can override the selected host account.
Do not include credentials in registry fields.

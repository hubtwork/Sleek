#!/usr/bin/env bash
set -euo pipefail

reject() {
  printf '::error::%s\n' "$1" >&2
  exit 1
}

commit="$(git rev-parse HEAD)"
[[ "$commit" == "$GITHUB_SHA" ]] || reject "Validation did not check out its trusted workflow SHA."
publish=false
case "$GITHUB_EVENT_NAME" in
  workflow_dispatch)
    case "$GITHUB_REF" in
      refs/heads/main|refs/heads/develop) ;;
      *) reject "Run the packaging dry run on main or develop." ;;
    esac
    ;;
  workflow_run)
    api="repos/$GITHUB_REPOSITORY"
    jq -e --arg repo "$GITHUB_REPOSITORY" '
      .action == "completed" and (.workflow_run |
       .event == "push" and .head_branch == "main" and
       .status == "completed" and .conclusion == "success" and
       .repository.full_name == $repo and .head_repository.full_name == $repo)
    ' "$GITHUB_EVENT_PATH" >/dev/null || reject "Release requires successful same-repository main push CI."

    read -r run_id attempt event_workflow commit < <(
      jq -er '.workflow_run | [.id, .run_attempt, .workflow_id, .head_sha] | @tsv' "$GITHUB_EVENT_PATH"
    )
    [[ "$run_id" =~ ^[1-9][0-9]*$ && "$attempt" =~ ^[1-9][0-9]*$ &&
       "$event_workflow" =~ ^[1-9][0-9]*$ && "$commit" =~ ^[0-9a-f]{40}$ ]] ||
      reject "Missing or invalid CI identity."

    trusted_workflow="$(gh api "$api/actions/workflows/ci.yml" |
      jq -er 'select(.path == ".github/workflows/ci.yml" and .name == "Rust CI" and .state == "active") | .id')"
    [[ "$event_workflow" == "$trusted_workflow" ]] || reject "CI workflow identity does not match ci.yml."
    gh api "$api/actions/runs/$run_id/attempts/$attempt" |
      jq -e --arg repo "$GITHUB_REPOSITORY" --arg commit "$commit" --argjson run "$run_id" \
        --argjson attempt "$attempt" --argjson workflow "$trusted_workflow" '
        .id == $run and .run_attempt == $attempt and .workflow_id == $workflow and
        .event == "push" and .head_branch == "main" and .status == "completed" and
        .conclusion == "success" and .head_sha == $commit and
        .repository.full_name == $repo and .head_repository.full_name == $repo
      ' >/dev/null || reject "GitHub CI run attempt does not match the successful event."
    gh api --paginate "$api/actions/runs/$run_id/attempts/$attempt/jobs?per_page=100" |
      jq -se '[.[].jobs[] | select(.name == "CI gate")] |
        length == 1 and .[0].status == "completed" and .[0].conclusion == "success"
      ' >/dev/null || reject "The exact CI attempt did not pass its required CI gate."

    git merge-base --is-ancestor "$commit" origin/main || reject "CI commit is not in origin/main."
    read -r merge first second extra <<<"$(git rev-list --parents -n 1 "$commit")"
    [[ "$merge" == "$commit" && -n "$first" && -n "$second" && -z "$extra" ]] ||
      reject "RC promotion must use a two-parent merge commit."
    gh api --paginate "$api/commits/$commit/pulls?per_page=100" |
      jq -se --arg repo "$GITHUB_REPOSITORY" --arg commit "$commit" --arg head "$second" '
        [.[][] | select(.merged_at != null and .base.repo.full_name == $repo and
           .head.repo.full_name == $repo and .base.ref == "main" and .head.ref == "develop" and
           .merge_commit_sha == $commit and .head.sha == $head)] | length == 1
      ' >/dev/null || reject "CI commit does not identify one merged same-repository develop to main RC."

    if [[ "${RC_PUBLISH_ENABLED:-}" == true ]]; then
      publish=true
    else
      echo "Validated RC; publication is not enabled. Building package evidence only."
    fi
    ;;
  *) reject "Unsupported release event." ;;
esac

version="$(git show "$commit:Cargo.toml" | python3 -c '
import sys, tomllib
print(tomllib.loads(sys.stdin.read())["workspace"]["package"]["version"])
')"
tag="v$version"
[[ "$tag" =~ ^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] ||
  reject "Workspace version is not a stable release version."
printf 'tag=%s\ncommit=%s\npublish=%s\n' "$tag" "$commit" "$publish" >>"$GITHUB_OUTPUT"

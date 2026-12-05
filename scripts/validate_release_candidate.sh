#!/usr/bin/env bash
set -euo pipefail

reject() {
  printf '::error::%s\n' "$1" >&2
  exit 1
}

commit="$(git rev-parse HEAD)"
publish=false
case "$GITHUB_EVENT_NAME" in
  workflow_dispatch)
    case "$GITHUB_REF" in
      refs/heads/main|refs/heads/develop) ;;
      *) reject "Run the packaging dry run on main or develop." ;;
    esac
    [[ "$commit" == "$GITHUB_SHA" ]] || reject "Dry run did not check out its event SHA."
    ;;
  pull_request_target)
    jq -e --arg repo "$GITHUB_REPOSITORY" --arg commit "$commit" '
      .action == "closed" and
      (.pull_request | .merged == true and .merge_commit_sha == $commit and
        .head.ref == "develop" and .head.repo.full_name == $repo and
        .base.ref == "main" and .base.repo.full_name == $repo)
    ' "$GITHUB_EVENT_PATH" >/dev/null || reject "Not a merged same-repository develop to main RC."
    read -r merge first second extra <<<"$(git rev-list --parents -n 1 HEAD)"
    rc_head="$(jq -er '.pull_request.head.sha' "$GITHUB_EVENT_PATH")"
    [[ "$merge" == "$commit" && -n "$first" && "$second" == "$rc_head" && -z "$extra" ]] ||
      reject "RC promotion must use a merge commit whose second parent is the RC head."
    git merge-base --is-ancestor HEAD origin/main || reject "RC merge is not in origin/main."
    if [[ "${RC_PUBLISH_ENABLED:-}" == true ]]; then
      publish=true
    else
      echo "Validated RC; publication is not enabled. Building package evidence only."
    fi
    ;;
  *) reject "Unsupported release event." ;;
esac

version="$(cargo metadata --locked --no-deps --format-version 1 |
  jq -er '.packages[] | select(.name == "sleek") | .version')"
tag="v$version"
[[ "$tag" =~ ^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] ||
  reject "Workspace version is not a stable release version."
printf 'tag=%s\ncommit=%s\npublish=%s\n' "$tag" "$commit" "$publish" >>"$GITHUB_OUTPUT"

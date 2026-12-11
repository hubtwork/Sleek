#!/bin/sh
set -eu
s=$1
w=$(mktemp -d)
cd "$w"
export SLEEK_HOME="$w/state" GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=Fixture GIT_AUTHOR_EMAIL=fixture@example.invalid
export GIT_COMMITTER_NAME="$GIT_AUTHOR_NAME" GIT_COMMITTER_EMAIL="$GIT_AUTHOR_EMAIL"
export GIT_AUTHOR_DATE=2001-01-01T00:00:00Z
export GIT_COMMITTER_DATE="$GIT_AUTHOR_DATE"
git init -q -b main --template= repo
cd repo
mkdir -p docs .sleek/decisions
ref=.sleek/decisions/output.ref
echo ready > docs/first.md
echo 'pending alternative: hold' > docs/candidate.md
echo one > docs/source.md
echo docs/first.md > "$ref"
commit() { git add -A && git commit -qm "$1" && git rev-parse HEAD; }
a=$(commit adopt)
"$s" project add demo --description Fixture --local "$PWD" --branch main
inspect() { "$s" project inspect demo --json | jq -e --arg pin "$1" '.commit == $pin'; }
resolve() { "$s" project decision demo "$1" output --json; }
inspect "$a"
git rm -q "$ref"
echo two > docs/source.md
b=$(commit retract)
inspect "$b"
"$s" project read demo "$b" docs/candidate.md --json
echo available > docs/replacement.md
mkdir -p .sleek/decisions
echo docs/replacement.md > "$ref"
c=$(commit replace)
inspect "$c"
resolve "$a" > "$w/a.json"
if resolve "$b" > "$w/b.json"; then exit 1; fi
resolve "$c" > "$w/c.json"
cat "$w/a.json" "$w/b.json" "$w/c.json"
jq -e --arg pin "$a" '.commit==$pin and .path=="docs/first.md" and .text=="ready\n"' "$w/a.json"
jq -e '.error.next=="confirm_decision" and (has("text")|not)' "$w/b.json"
jq -e --arg pin "$c" '.commit==$pin and .path=="docs/replacement.md" and .text=="available\n"' "$w/c.json"
for pin in "$a" "$b"; do "$s" project read demo "$pin" docs/source.md --json; done
echo "A=$a B=$b C=$c"

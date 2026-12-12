#!/bin/sh
set -eu
s=$1
w=$(mktemp -d)
cd "$w"
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 SLEEK_HOME="$w/state"
export GIT_AUTHOR_NAME=Fixture GIT_AUTHOR_EMAIL=fixture@example.invalid
export GIT_COMMITTER_NAME=Fixture GIT_COMMITTER_EMAIL=fixture@example.invalid
export GIT_AUTHOR_DATE=2001-01-01T00:00:00Z GIT_COMMITTER_DATE=2001-01-01T00:00:00Z
git init -q -b main --template= repo
mkdir inbox
cd repo
echo 'Return code 7 means busy.' > protocol.txt
git add protocol.txt
git commit -qm source
"$s" project add demo --description Fixture --local "$PWD" --branch main
cd ..
pin() { "$s" project inspect demo --json | jq -er .commit; }
lookup() { "$s" project decision demo "$1" status --json; }
absent() {
  if lookup "$1" > reply; then exit 1; fi
  jq -e '.error.next=="confirm_decision" and (has("text")|not)' reply >/dev/null
  echo "$1: confirm_decision"
}
a=$(pin)
printf 'Return code 7 means busy.\nSource: demo %s protocol.txt\n' "$a" > input
for delivery in first retry; do
  if ln input inbox/demo-status 2>/dev/null; then echo "$delivery: stored"; else cmp input inbox/demo-status; echo "$delivery: identical"; fi
done
test "$(ls -1 inbox | wc -l | tr -d ' ')" = 1
absent "$a"
reviewed=$(git hash-object inbox/demo-status)
# Synthetic reviewer approves this exact payload at this exact source pin.
test "$(pin)" = "$a"
test "$(git hash-object inbox/demo-status)" = "$reviewed"
mkdir -p repo/.sleek/decisions
cp inbox/demo-status repo/status.md
echo status.md > repo/.sleek/decisions/status.ref
git -C repo add status.md .sleek/decisions/status.ref
git -C repo commit -qm "Fixture reviewer approves $reviewed at $a"
b=$(pin)
lookup "$b" > approved
jq -e --arg pin "$b" --rawfile bytes input '.commit==$pin and .path=="status.md" and .text==$bytes' approved >/dev/null
cat approved
git -C repo rm -q .sleek/decisions/status.ref
git -C repo commit -qm revoke
c=$(pin)
absent "$c"
"$s" project read demo "$c" status.md --json
lookup "$b" > historical
cmp approved historical
absent "$a"
echo "Historical approved response stayed byte-identical after revocation."

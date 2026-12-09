# Explicit local feedback

[한국어](feedback.ko.md)

Feedback is separate from the dashboard and operational journal. It is an
explicit signal for later review, not a rule or proof of who invoked the
command. Sleek never infers a correction from an agent conversation.

```sh
sleek feedback add --kind verification_gap
sleek feedback list --kind verification_gap --json
sleek feedback remove <id-from-list>
```

Choose `context_missing`, `workflow_mismatch`, `tool_friction`,
`verification_gap`, or `other`. The inbox only stores the selected category
and a timestamp rounded down to the minute, plus schema metadata and a local review handle in the
filename. It does not accept free text, session IDs, prompt content, or agent
output. It does not attach to a turn, update a profile, produce rule candidates,
or send telemetry.

The timestamp is activity metadata even though the record contains no conversation.
Keep the inbox in a private local Sleek home, not a shared or synchronized directory.
This command is not a boundary against other programs running as the same user.

Records are kept under `$SLEEK_HOME/state/feedback` (default
`~/.sleek/state/feedback`). They are not governed by the operational journal's
retention. The inbox holds up to 1,000 entries and refuses a new entry rather
than silently deleting one. Use `list` and `remove` to review and delete.
`SLEEK_OBSERVABILITY=off` prevents new feedback, but existing entries can still
be listed or removed. A failed explicit write returns a nonzero exit status.

## Preview a personal correction

`sleek feedback preview <id-from-list> --template <template> [--json]`
shows a fixed candidate rule and the replay cases to check before activation.
Choose the template explicitly; a category is not a diagnosis. The selected
entry must still exist and match the template:

- `accepted-decision-v1` (`context_missing`): resolve the accepted project
  decision at the intended baseline, not a newer draft or local edit.
- `stale-e2e-v1` (`verification_gap`): keep the exact tested revision separate
  from other revisions. This preview is not a checker.
The preview is read-only, remains unverified and inactive, and neither runs
checks nor records an approval.

When handing a preview to another session, keep its `review_ref` along with
the feedback ID. The reference identifies the selected entry, template,
scope, proposed rule, and ordered replay cases. It changes when those review
inputs change. It does not prove a replay ran, authorize activation, or
bind the current effective profile or kit.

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
and a local timestamp, plus schema metadata and a local review handle in the
filename. It does not accept free text, session IDs, prompt content, or agent
output. It does not attach to a turn, update a profile, produce rule candidates,
or send telemetry.

Records are kept under `$SLEEK_HOME/state/feedback` (default
`~/.sleek/state/feedback`). They are not governed by the operational journal's
retention. The inbox holds up to 1,000 entries and refuses a new entry rather
than silently deleting one. Use `list` and `remove` to review and delete.
`SLEEK_OBSERVABILITY=off` prevents new feedback, but existing entries can still
be listed or removed. A failed explicit write returns a nonzero exit status.

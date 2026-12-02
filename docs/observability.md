# Local observability

[한국어](observability.ko.md)

Sleek records the outcomes it owns, not what an agent says it did. The first
version covers registered project inspection, workspace opening, and workspace
closing. A close preview is distinct from a real close. A safety block is not
a runtime failure; repeated blocks can point to workflow friction without
implying that the safety rule should be weakened.

```sh
sleek events
sleek events --limit 20 --json
sleek stats
sleek stats --json
```

Recording is on by default and local only. Set `SLEEK_OBSERVABILITY=off` to skip
new recording for a process or its launched agent session; this does not erase
previous records. Events are not required for the underlying Git commands, and
a write failure does not change their exit status. There is no database engine,
daemon, agent hook, or network exporter.

## Event contract

One typed completion per observed operation. Event metadata identifies the
schema, when the operation finished, and the Sleek version. The operation,
outcome, reason code and duration are structured fields. Recording is not an
audit guarantee: a process killed before completion may leave no record.
Arguments, command output, local paths, project or task names, source code and
conversations are never collected. The absence of an event is not evidence
that an agent did nothing.

The CLI adapts the parsed operation to an observation and supplies the clock.
The core defines event and outcome semantics. The file adapter owns encoding,
storage, retention and reads; future storage changes should not require new
event semantics or an agent-specific schema. Approved user corrections and
evaluation results are future, separate records, not entries in the rotating
operational log.

The v1 contract uses Unix epoch milliseconds (UTC timestamp, monotonic elapsed
time). For a close blocked by an ignored or untracked file, a record looks
like this. `reason` is present only for recognized safety blocks:

```json
{
  "schema_version": 1,
  "timestamp_unix_ms": 1796200000000,
  "sleek_version": "0.3.0",
  "operation": "workspace_close",
  "outcome": "blocked",
  "reason": "local_files",
  "duration_ms": 42
}
```

## Storage and limits

The journal uses UTC-dated JSONL segments in `~/.sleek/state/events/` (or the
same path under `SLEEK_HOME`). Each newline-terminated record is independent.
The reader ignores expired events; ordinary recording prunes expired segments
and caps the journal at 8 MiB, removing the oldest segments first. A day may
have more than one segment. The default 30-day window includes the current UTC day.
Set `SLEEK_EVENTS_RETENTION_DAYS` to an integer from 1 to 90 to change it;
invalid values use the default.
There is no background process: physical cleanup happens on a subsequent write,
not while Sleek is idle. An interprocess lock coordinates Sleek writers and
readers, and recording can repair an incomplete trailing record left by an
interrupted append. Keep the journal on a local disk and do not edit or rotate
its files while Sleek is running.

`events` lists the most recent valid records first. `stats` counts successful,
blocked, and failed outcomes separately and reports p50/p95 durations by
operation. These are statistics for Sleek commands, not agent or model
performance. The close preview is its own operation in both views.

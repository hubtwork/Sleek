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
daemon or network exporter. Host observations are off by default.

## Local dashboard

```sh
sleek dashboard                               # serve on loopback and open the OS browser
sleek dashboard --no-browser                  # print the local URL without launching a browser
sleek dashboard --html > sleek-dashboard.html # standalone snapshot; open the saved file
```

The live dashboard binds to IPv4 loopback (`127.0.0.1`) on an OS-assigned
port, reads the journal again on every request, and refreshes the page every
five seconds, even after a temporary journal read error. Use **Pause auto-refresh**
to read without page reloads; **Refresh now** fetches new data and stays paused,
including after a journal read error. **Resume auto-refresh** restores polling.
It stays in the foreground; press Ctrl+C to stop. If no browser
can open (for example, over SSH), the printed URL still works from a browser
on that same machine. For a remote or headless machine, use the HTML snapshot
instead of exposing the listener. The listener is read-only and does not
authenticate other local processes, so it is not a shared-machine service.
Neither viewer mode sends observations outward or requires JavaScript, a
network service, or external assets. To refresh the file, regenerate it.

The activity series is the current UTC calendar day (partial) and the
previous six, with Sleek successes, blocks, failures, and p50/p95 durations
aggregated per day. Zero means no retained observations, not proof of no
activity. The journal retention window (30 UTC days by default) still governs
the overall totals, and short retention or the size cap can also limit what
appears in chart buckets. Codex Bash completion callback counts are shown
separately and do not indicate commands run, success, or coverage. Recent
blocked rows show the recorded reason as a fixed label, not a path, command
argument, or raw error message.

This is intentionally lighter than Grafana (no metrics backend) or LangSmith
(no agent trace collector). It monitors only recorded Sleek CLI work and the
optional callback counter: no agent-turn timing or end-to-end traces. The
[explicit feedback inbox](feedback.md) is separate and is not shown in the dashboard. Correction replay and evaluation remain separate work
([#16](https://github.com/hubtwork/Sleek/issues/16)).
The file contains observation timestamps and aggregates; keep it local rather
than committing or publishing it.

## Event contract

One typed completion per observed operation. Event metadata identifies the
schema, when the operation finished, and the Sleek version. The operation,
outcome, reason code and duration are structured fields. Recording is not an
audit guarantee: a process killed before completion may leave no record.
Arguments, command output, local paths, project or task names, source code and
conversations are never written to Sleek records. The absence of an event is not evidence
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
  "sleek_version": "0.4.0",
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

## Optional Codex Bash callback

Opt in only for an intended local Codex project. In that project's
`.codex/hooks.json`, add the following entry, preserving any existing hooks.
Replace the example path with the absolute path to your trusted Sleek
executable. Sleek never installs hooks, modifies user configuration, or marks a
hook trusted. Review this exact definition in Codex's `/hooks` before trusting
it. See the [Codex hooks reference](https://developers.openai.com/codex/hooks).

```json
{
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "^Bash$",
        "hooks": [
          {
            "type": "command",
            "command": "\"/absolute/path/to/sleek\" observe codex-post-tool-use",
            "timeout": 1
          }
        ]
      }
    ]
  }
}
```

Launch just the intended session from that project with
`SLEEK_CODEX_OBSERVATION=on codex` (PowerShell: set
`$env:SLEEK_CODEX_OBSERVATION = "on"` in the launching shell; remove it afterwards).
Leaving it unset skips these records. `SLEEK_OBSERVABILITY=off` disables all new
recording even if the hook is configured and opted in. A disabled, malformed,
oversized, unsupported or unwritable callback returns silently; it never blocks
Codex or changes the tool result.

The hook gets a JSON envelope from Codex over stdin. Sleek bounds it to 512 KiB,
reads only the hook event and tool name for classification, and never writes the
other fields to disk. Recorded fields are the schema version, receipt time,
Sleek version, `event: "tool.completed"`, `source: "codex_hook"` and
`tool_family: "shell"`. This is a local callback observation, not authenticated
proof that Codex ran a command. No command, output, prompt, path, host/session
identifier, exit status or duration is persisted. A nonzero shell exit can
also produce `PostToolUse`; a later poll can deliver it for a unified-exec
command. Missing callbacks do not establish that a command did not run, no
coverage ratio is implied, and no other host or tool is observed.

`events --json` may interleave Sleek-operation and Codex callback rows under the
same storage limits. `stats --json` keeps `total`, success/failure counts and
durations exclusive to Sleek CLI operations; it reports Codex callbacks
separately as `host_observations.codex_bash_completions`. Earlier v0.3.0 journals
remain readable; if you roll back to v0.3.0, that reader skips the new host rows
as malformed but still reads the unchanged CLI rows. Previous rows are not
deleted by turning off the hook.

The CLI test suite exercises this entry point with synthetic Codex-format input;
it does not require a signed-in Codex session or install a hook.

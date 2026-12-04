# Native Codex turn signals

[한국어](codex-turn-signals.ko.md)

This is a reproducible compatibility check for #16, not a new Sleek collector.
It does not change the dashboard or add session records. The existing shell
callback counter neither identifies a session nor establishes that a turn ended.

## Contract to test before collecting

| Integration | What a timeline can say |
| --- | --- |
| An opted-in client that receives Codex App Server notifications | Pair `turn/started` and `turn/completed` on the live thread and turn. An observed terminal status can distinguish completed, interrupted, and failed. Use a reported duration only for a matched turn, and describe it as turn wall time, not model inference time. |
| A project that only has Codex hooks | Record an observed marker, not a successful end or a duration. A `Stop` hook can request that the same turn continue. |
| Missing boundaries, process exits, unsupported versions | Show missing or unobserved; never synthesize a completed turn or a zero duration. |

Resume keeps the original thread ID. Fork creates a different thread ID. In the
tested build, a normal fork also reported a different session group. Group
behavior can depend on version and client, so don't merge threads based on a
hypothesis about their group. If an opt-in integration cannot establish real
thread identity or associate an event to it, do not invent a session.

The next implementation decision is an explicit App Server client integration.
It must not attach to arbitrary Desktop sessions, read Codex transcript files,
or launch an authenticated session to discover history. Capture only a typed
summary, discard host IDs after local correlation, and persist no conversation,
command, path, output, or raw host-ID fields. Until there is a collector with
supported client entry points, the dashboard stays aggregate-only.

## Run the optional native check

```sh
python3 scripts/native/codex-turn-signals.py /absolute/path/to/codex
```

The fixture starts native App Server in an isolated temporary `HOME` and
`CODEX_HOME`, with a loopback-only synthetic provider and no live model account.
It verifies completed, failed and interrupted turns, resume across App Server
restart, a fork, and an exact-trust test hook that requests one continuation.
The fixture only prints statuses and boolean identity checks. Its temporary
profile, including synthetic Codex transcripts, is removed after the check.
Tested natively on Apple Silicon with Codex CLI `0.173.0-alpha.4.1`; this is not
evidence for every Codex version/client, other hosts, subagents, or GUI sessions.

Protocol references: [App Server](https://learn.chatgpt.com/docs/app-server#notifications)
and [Codex Stop hooks](https://learn.chatgpt.com/docs/hooks#stop).

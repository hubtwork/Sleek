# Pinned inspection replay (M0)

Run this manual benchmark from the repository root with Python 3, Git supporting SHA-1 object format selection, and the locked Rust dependencies already cached.

```sh
cargo build --offline --locked -p sleek
python3 experiments/inspection/replay.py target/debug/sleek results-1
python3 experiments/inspection/replay.py target/debug/sleek results-2
python3 experiments/inspection/replay.py target/debug/sleek results-3
```

On Windows use the built sleek.exe. Choose a new output directory each time. Every run creates a disposable repository and Sleek home, permits only Git file transport, inspects once, then executes nine retrievals in fixed order. The fixture commit is f9f2f266b7097d9ce9bca9f8c8203e2d65531e8d. The script rejects a different object ID and compares responses against fixture text and hard-coded source coordinates.

The cross-file question has two retrievals: active/routing.txt line 2 selects amber, and policy/limits.txt line 2 permits seven retries. For task totals add both calls. The archived violet route makes an unscoped lookup ambiguous. The long file has 36 complete 267-byte lines; the dirty source contains cobalt while the inspected commit contains amber. An absent literal at a valid pin succeeds; reading at an unavailable full hash fails. Inspect the oracle, requests, exit codes, raw streams and byte counts beside the wall time for each case in the output directory.

Time includes process startup and Git work for that retrieval. Build, registration, initial inspection and evidence writes are outside the timer. OS caches may be warm. Fixed call order and three repetitions support paired replay but do not establish production latency. No model or host session participates. Token usage, task reasoning quality and billable savings require a separate experiment. See [tracking issue #66](https://github.com/hubtwork/Sleek/issues/66).

## Compare retrieval attempts

Pass a binary built with scoped search and ranged read, available together at develop commit `113fb161ea91ccfec37ec339ac4e4958b6108694`:

```sh
python3 experiments/inspection/replay.py /path/to/sleek results-attempts --attempts
```

After the nine baseline calls, three fixed-order repetitions compare recipes for the same task: cite the active route **and** its policy at lines 2–3 of active/routing.txt. The direct recipe searches that file and reads both lines. The widening recipe first searches the archive, gets zero matches, then searches the whole pinned fixture before reading. The short window returns only line 2 and earns `evidence_missing` even though the CLI succeeds.

Group attempts.jsonl by task_id, recipe and repeat. Sum stdout/stderr bytes and elapsed_ns over **every** attempt, including a no-hit. Outcomes distinguish intermediate hits and misses, final correctness and missing evidence. The recorder checks exact serialized JSON against the fixture oracle and saves the measured row and raw streams before stopping on a retrieval mismatch. The ordinary nine-case baseline and results.json remain available without the option.

## Single oversized search hit

Use the same supplied binary with `--long-line` to add a synthetic UTF-8 manifest in a second frozen commit. This keeps the original M0 pin intact. Three repetitions run scoped search with a one-match limit, project a candidate omission response locally under an illustrative 4,096-byte allowance, then execute the recovery command from that response. The working file is dirtied after inspection. The oracle checks the full pinned source bytes and the multibyte review key. Inspect long-line.jsonl for subprocess wall times, exact stream sizes, projection time and evidence completeness.

The local projection receives the complete CLI search response first. Its size describes a hypothetical caller-facing envelope. Recovery explicitly returns a complete line outside the allowance. For a caller that must stay within a hard limit on every response, the evidence remains incomplete. Alternatives for review are to accept a larger response, or design a separate pinned within-line read with UTF-8-safe byte offsets and explicit omitted spans. The latter needs separate approval and evidence that the excerpt answers the question.

The same replay also projects an excerpt around the first literal match using 36 bytes of context on either side, moving split boundaries inward to valid UTF-8. This fixed radius exercises a boundary inside 雪; it is an experiment setting. Half-open offsets and omitted byte counts refer to the original UTF-8 line body, excluding LF. The whole JSON envelope and its newline must fit the allowance. Both projections consume full search stdout internally.

The frozen tasks ask (1) for the exact review key and (2) for that key **and** the number of tiles. An excerpt may support the first while the missing array prefix leaves the second unanswered. Full recovery verifies both the bytes and the 3,000-element array. For interface review, distinguish source completeness from task sufficiency: return a verbatim match-centered fragment with explicit offsets and omissions only when it fits, and retain omission for budgets too small to carry it. A consumer needing omitted evidence must widen explicitly or report incomplete. The experiment confers no product approval.

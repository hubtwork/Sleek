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

# R3 evidence decision

**Redesign before implementing a hard wire budget.** Exact file scope, one match and one source line can still produce over 42 KB of JSON for a short fact. A cap that returns only complete rows would omit the only row. Repeating that request or narrowing its line range cannot make progress. Keep existing commands as the exact-evidence fallback. A future opt-in design should either report that the full row requires a larger allowance or support independently verifiable within-line excerpts with the same commit, path, line and explicit byte offsets. Review UTF-8 boundaries, escaping, omitted extents and minimum error/envelope sizes before implementing. Keep whole-file eligibility and search parser guards independent. These data establish a retrieval limitation; they do not establish an appropriate production default.

## Method

Using the offline method from #68, create three clean deterministic synthetic repositories and isolated Sleek homes. Inspect once per repeat and invoke real CLI binaries, in fixed order, on the resulting commit b212bce854fe57d9fb623857ba336e4279a9dbbb. Validate the pin, complete returned lines, exact read extent, hit count and truncation or expected error. Compare both streams byte for byte across repeats. All 42 retrievals met their oracles. Raw synthetic responses are stored once per case. Each observation in raw/runs.json records argv, build, exit code, both stream sizes, stdout hash and elapsed subprocess time. Registration, inspection and fixture setup are outside the timer. Host/model performance and workload prevalence were outside this study.

Build the following checkout revisions independently using `cargo build --offline --locked -p sleek` with cached dependencies. M0 at 79972726d19d618e873f897d38a1452021825367 supplies the baseline binary (production tree identical to develop 5f988d10b009d03b3bf1304d340bb200fb67dfa0). R1 at 9d35ae017dadbbc7d3211e36bea591c8c6324592 supplies ranged reads. R2 at 4baf94e8ded3f4ca94727875b3b2b69afa8af1f7 supplies scoped search. No combined build was used.

```sh
python3 measure.py /path/to/base/sleek /path/to/r1/sleek /path/to/r2/sleek new-output
```

## Observations

| Task and settings | JSON stdout bytes | Outcome |
| --- | ---: | --- |
| Short route lookup, default search | 152 | One pinned answer |
| Minified manifest, default search | 42,777 | One complete matching row |
| Same literal, exact file scope and limit 1 | 42,798 | Same row, additional scope field |
| Same file, read lines 1–1 | 42,829 | Entire single-line file |
| Plain-text control, read lines 1–1 | 35,624 | Same 35,432 source bytes including LF |
| Search 65,536-byte row body with scope and limit 1 | 65,697 | One complete row |
| Search 65,537-byte row body with scope and limit 1 | 112 | Exit 1, oversized or incomplete Git result |
| Read that row, lines 2–2 | 65,729 | Complete row, entire blob eligible |
| Search short marker in a 1,048,577-byte blob | 169 | One complete short row |
| Read the same blob, lines 1–1 | 88 | Exit 1, document unavailable due to whole-blob size |
| Read windows 1–10, 6–15, 11–20 | 2,786 + 2,785 + 2,787 = 8,358 | Three complete windows |
| Read their union 1–20 once | 5,376 | Same twenty distinct lines |

The manifest has 600 synthetic asset descriptors with quotes and backslashes. The task asks for the exact value of `review_key`, whose 18-byte field starts at zero-based byte offset 35,412 on line 1 of asset.json. All three narrowest applicable requests include the complete source line. Under an illustrative 4,096-byte response allowance, none can return that fact within the allowance. The plain-text control has the same source length. JSON escaping accounts for 7,204 additional wire bytes, with one additional byte from the filename. This illustrates why decoded source bytes cannot define a serialized ceiling.

The two unsuccessful requests produce JSON diagnostics, not partial matches or a successful omission. The Git row-body boundary protects parsing; envelopes can exceed it on success. The whole-blob read limit applies before range selection. Neither guard enforces a per-response wire budget. For repeated windows, coalescing requests saved 2,982 bytes here. Per-call caps alone cannot bound a session's cumulative output. The short route lookup already answers the question in 152 bytes. These cases support retaining current behavior for ordinary requests.

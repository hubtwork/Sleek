# Locating project knowledge in a pinned snapshot

Draft for Alen’s review. The question is whether two ordinary project documents and one existing decision reference are sufficient for a native agent to explain a project term, find the applicable rule and identify the evidence still owed.

## What develop provides

At `5f988d10b009d03b3bf1304d340bb200fb67dfa0`, a registered source and branch identify the project. Inspection pins a Git snapshot. Literal search returns paths, lines and a truncation indicator. Read returns tracked text by exact path. The project can explicitly select an adopted document by committing its path as the single line of `.sleek/decisions/<id>.ref`. The workspace skill describes resolving that reference and carrying the pin into workspace creation with `--expect-base`. The ref selects a document; Git history can show who changed the pointer, but selection alone cannot establish who approved it. See [project inspection](../project-inspection.md) and the [workspace skill](../../crates/sleek-cli/skills/workspace/SKILL.md).

The tree at that revision ships the convention and exercises refs in fixtures. It contains no adopted decision refs of its own. Terms, rules and evidence have no equivalent typed resolver, lifecycle store or ownership check. Personal feedback and proposed personal rules have a separate review boundary ([#7](https://github.com/hubtwork/Sleek/issues/7)). Local observation has its own privacy and retention rules ([#16](https://github.com/hubtwork/Sleek/issues/16)). Neither promotes a statement into project policy. The existing handoff calls for an exact result, existing evidence and outstanding decisions ([#29](https://github.com/hubtwork/Sleek/issues/29)).

## A project-owned example

The [disposable snapshot](https://github.com/hubtwork/Sleek/tree/8877e56b0dcb5c0d24c84ae45d5741fe7f513c29) contains two documents. The team chose the following handles as searchable text. Other projects may keep their own names and document layout.

| Handle | Source and owner in this example | Lookup and lifecycle |
| --- | --- | --- |
| `term:ready` | Release maintainers define readiness in `docs/handbook.md`. | Search the literal, then read the definition at the same pin. Revise the definition through a reviewed Git change. |
| `rule:status` | The maintainers’ checklist in the handbook specifies one line on stdout. | Read the rule in context. A mention in another file is a cross-reference. Mark retired rules and link their replacements. |
| `decision:output` | The project’s `.sleek/decisions/output.ref` selects `docs/output.md`, which credits the maintainers and cites the rule. | Resolve ID `output` at the pin. A proposed spelling in the handbook has no effect. On adoption of a successor, review the pointer change and record which decision it supersedes. |
| `evidence:status` | The decision document records that the task author still owes evidence. | Read the record at the pin. After a run, record its producer, command, outcome, exact tested task SHA and durable result link. An earlier passing run stays attached to its own SHA. |

A maintainer owns the rule and its adoption. A contributor can propose a change or attach a run. Reviewers check attribution, applicability and the cited run during ordinary Git review. Missing ownership or two competing definitions require clarification. A native agent can report ambiguous matches or pending evidence in the handoff without promoting a draft, installing settings or writing a new registry.

## Replaying the lookup

Register a disposable clone of the example at the fixture commit as project `pilot`, then inspect it. Keep the returned full commit as `PIN`.

```sh
sleek project search pilot "$PIN" term:ready --json
sleek project read pilot "$PIN" docs/handbook.md --json
sleek project decision pilot "$PIN" output --json
sleek project decision pilot "$PIN" status --json
```

The first result identified handbook line 3. Reading the handbook exposed both the rule and the proposed spelling. Decision lookup returned the tracked ref, the adopted document and the word `ready`. The final lookup returned `confirm_decision` because the fixture contains no decision ref named `status`, even though the rule and evidence mention that name. The example evidence remains pending. Reading these bytes demonstrates CLI retrieval only; the CLI does not interpret handle prefixes or verify a run.

## A record a maintainer could review

For this pilot a **personal note** belongs to its author and stays private. A **project fact** describes an observation at a cited revision. A maintainer may review it into an ordinary project document. An **adopted decision** states what the project chose. Only the project-owned decision ref selects the adopted document for Sleek lookup. A factual observation can support several decisions without itself becoming a rule.

Here is one possible canonical representation for a single project’s pilot. A native skill could emit these fields as plain JSON after the user opts in. The example describes a candidate to retain the definition in the tracked handbook. The schema and storage location remain open for review.

```json
{
  "id": "release-readiness-definition",
  "namespace": "project:pilot",
  "owner": "fixture release maintainers",
  "kind": "fact",
  "state": "candidate",
  "statement": "Ready means the worker can accept a job.",
  "source": {
    "repository": "pilot",
    "commit": "8877e56b0dcb5c0d24c84ae45d5741fe7f513c29",
    "path": "docs/handbook.md",
    "handle": "term:ready"
  },
  "supersedes": null
}
```

The pair `namespace` and `id` identifies the record across revisions. Bind `pilot` to its registered Git source when resolving it. The source pin identifies the observed material; Git supplies the separate commit that records adoption. For a correction to the same record, preserve its ID and cite the prior ID and revision in `supersedes`. A reviewer records their identity and rationale in the reviewed Git change. Owners may choose another local representation. Sleek currently reads the document as text.

**Capture.** With explicit opt-in, a native agent may automatically propose a selected nonsensitive fact in an ordinary private file outside the checkout. Omit raw turns, credentials and unrelated personal details. The candidate stays local until the project maintainer deliberately selects what to share. Personal preferences stay in the author’s namespace. Replaying identical bytes for the same project, source and ID should have no effect. Changed bytes or a changed source binding require fresh review.

**Promotion.** Read the original pin and compare the cited source at the intended current baseline. If they conflict, preserve the existing project answer and take the discrepancy to the owner. On explicit approval, the maintainer commits the reviewed fact and provenance to a project document. A decision additionally requires a deliberately selected decision ref. An opted-in capture or a prepared diff grants neither authority. Discard unwanted candidates locally.

**Later lookup and retraction.** A later session inspects the registered project, reads the relevant source at that pin and reports its path. For a decision it resolves the ref. To retract, the owner records a reviewed change with the reason and removes or replaces the ref. A new inspection must then resolve the new choice or report unresolved authority. An explicitly requested older reachable pin still yields the historical answer. A disposable replay with Sleek built from develop `113fb161ea91ccfec37ec339ac4e4958b6108694` inspected three successive commits. After the final inspection, the same `project decision demo <pin> output --json` invocation returned the following results.

| Reachable fixture pin | Ref state | Observed result |
| --- | --- | --- |
| `3ad95094ae1dcfca3f76a9a05b1f5696c941f913` | Selected the first document | `docs/first.md`, text `ready` |
| `7520b2bb00b1d208cd625f31bf6157f93c5c0437` | Removed | Nonzero exit and `confirm_decision`. A separate pinned read still found “pending alternative: hold” in `docs/candidate.md`. |
| `89c6aefa226dd6574215e3e16db6c172604c9564` | Selected the replacement | `docs/replacement.md`, text `available` |

Two successful pinned reads of `docs/source.md` returned `one` at the first commit and `two` at the second. This exposes the source change to a reviewer. Deciding whether it conflicts with a candidate still requires comparing the statements and their applicability. To reproduce, run the script with `sh replay.sh /absolute/path/to/sleek`; it creates a fresh Git fixture and Sleek home. [Replay script](https://github.com/hubtwork/Sleek/blob/9d814a9c76dd6adc2c100117b10eecf4d086afd9/retraction/replay.sh) · [CLI output](https://github.com/hubtwork/Sleek/blob/9d814a9c76dd6adc2c100117b10eecf4d086afd9/retraction/result.log)

## Fit with existing Sleek files

| Existing mechanism | What to reuse |
| --- | --- |
| Registered project and pinned Git snapshot | Resolve project identity before saving or looking up a fact. Current develop supports scoped search and line-range reads. |
| Project documents and single-path decision refs | Keep terminology, facts and rationale in team-owned documents. Use the existing ref for adoption of a decision. |
| Local feedback inbox and preview | Reuse the distinction between a review handle and approval. The inbox stores category and time; sending fact text to that inbox would change its privacy contract. See [feedback](../feedback.md). |
| Native project instructions and workspace skill | Prefer a manual note or explicitly invoked skill for the pilot. An opt-in hook might later invite review if manual capture misses useful facts. Deterministic checks can compare pins and bytes. Neither mechanism can establish human approval. |

## Evidence and owner decision

The [disposable replay](https://github.com/hubtwork/Sleek/actions/runs/48897720258/job/150380468074) supplied four synthetic inputs. Two identical inputs left one candidate, the same event ID in another project stayed separate, and the prelabelled private input was skipped. Those three observations describe the fixture’s file operations. The product result was narrower: Sleek returned `confirm_decision` before a maintainer fixture committed the ref, then returned the expected commit, ref, path and bytes. The pre-adoption pin still failed after refresh. The existing decision-ref CLI test also covers a competing proposal and an uncommitted ref edit. It keeps the adopted selection at both tested pins. Neither run tested native extraction, redaction quality or human judgment.

A second offline replay followed one fact end to end: “Return code 7 means busy.” Two deliveries of the same explicit input left one local candidate. A fresh Sleek process returned `confirm_decision` at the source pin. A synthetic reviewer approved the exact candidate bytes and source pin, then committed the document and decision ref. At `9b8e7b0f6f6e290f2639213b7609e84e5e26beed`, a new process returned the exact reviewed text, including its original source pin and path. After revocation, the current decision lookup again returned `confirm_decision`, even though a plain pinned read still returned the document. The historical adopted response remained byte-identical. Only the decision lookup established the project's selection. The local retry and reviewer steps belonged to the fixture. A real promotion still requires the project maintainer to approve the proposed bytes and their applicability. [Replay commands and CLI output](https://github.com/hubtwork/Sleek/tree/545030e7b0aed970eaa9d9169e9833804f197987/candidate-loop)

**Decision for Alen:** approve one manually initiated pilot on a nonsensitive fact. Record the candidate locally, review the source, and have a fresh session cite the adopted project document and its pin. If the source conflicts, success means the session asks the owner and preserves the existing decision. Use the result to decide whether capture guidance earns a place in the workspace skill.

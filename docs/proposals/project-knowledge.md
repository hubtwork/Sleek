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

## One follow-up PR if approved

Add one worked lookup and handoff to the existing workspace skill using the existing commands. Keep the scope to guidance. Replay with an explicitly selected project and pin, an adopted output, a competing proposal and a missing evidence record. Pass if a fresh native session cites the correct term path and line, resolves the adopted document through its ref and reports the evidence gap. Remove the ref in a second fixture revision: pass only if the session reports unresolved authority. Record the exact pins and handoffs. If the current skill already passes both controls, drop the change. Architecture, policy activation and further retrieval features require separate decisions.

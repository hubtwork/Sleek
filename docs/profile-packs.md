# Sleek kit, profile, and feedback

[Shared runtime and personal harness model](harness-model.md)

[한국어](profile-packs.ko.md) · Design proposal, not implemented

Sleek should improve from verified feedback without letting observations rewrite
instructions. The shared kit ships with Sleek; a person can keep portable preferences;
a repository can propose its own improvements. The following domain names are
proposed vocabulary, not a promise that the CLI already implements them.

```mermaid
flowchart LR
    Upstream["Installed Sleek binary and its bundled kit"]
    Kits["Kit: resources built into the installed binary"]
    Repo["Repository rules and scoped constraints"]
    Profile["Profile: accepted personal guidance"]
    Resolve["Rust resolver: explain effective guidance"]
    Capture["Capture: explicit correction or verified result"]
    Inbox["Inbox: deduplicate and propose"]
    Eval["Evaluate: scope, conflicts, replay"]
    Review{"Who may approve this scope?"}
    Local["Activate named profile revision"]
    PR["Repository PR: review and CI"]
    Hold["Keep draft or reject"]

    Upstream --> Kits
    Kits --> Resolve
    Repo --> Resolve
    Profile --> Resolve
    Capture --> Inbox --> Eval --> Review
    Review -->|"user accepts"| Local --> Profile
    Review -->|"repo change"| PR --> Repo
    Review -->|"neither"| Hold
```

## Ownership and updates

| Domain | Owns |
| --- | --- |
| **Kit** · bundled; `~/.sleek/kit/` only when files are needed | Shipped policy defaults and required constraints, prompt templates, and skills. The installed Sleek binary selects its bundled version automatically. The kit has version and digest metadata, but no per-version installation directories or local kit history. When needed, materialize only the current kit into the stable path, replacing the Sleek-owned view on update. No separate pack installer or mandatory repo pin in v1. |
| **Config** · `~/.sleek/config.toml` | User-owned Sleek settings (for example enabled agents or profile defaults). Missing keys use the installed default; upgrade never rewrites existing config. Incompatible schema requires a separately reviewed migration. |
| **Profile** · `~/.sleek/profile/` | Accepted personal instructions, prompts, and optional-skill preferences, with revision and provenance. Not a team policy or an input to CI. |
| **Inbox** · `~/.sleek/inbox/` | Local draft observations, evidence references, candidate diffs, and evaluation results. Never loaded as agent instructions or exported by default. |
| **State** · `~/.sleek/state/` | Machine-bound paths, tool bindings, current settings and operational history. Secrets stay in the host credential store; reattach tools and credentials on the destination. |
| **Repository** | Committed required checks and scoped rules. These are not rewritten when the bundled kit changes. |

The default kit moves with Sleek. After a binary upgrade, integrations that
read a stable Sleek reference pick up the new bundled defaults on their next
launch. When an agent requires generated files, `sleek sync` (or a supported,
explicitly opted-in hook) reconciles only Sleek-owned projections. A native
agent that has neither loaded the reference nor run reconciliation may still
see the previous files. Never overwrite user-owned content. Personal guidance
and repository requirements stay intact; report conflicts before applying any
unsafe projection. CI uses committed project rules and the installed Sleek
binary, and reports the actual binary and kit versions. Add exact pinning later
only if a concrete reproducibility need warrants it.

### What the agent reads, and when

Start with `profile/rules.md` for short, accepted guidance on every task and
`profile/prompts/` for templates deliberately selected by the user or workflow.
Add `profile/skills/` only for a recurring procedure with a clear trigger. A
skill can name a supported Rust check; personal instructions cannot install or
authorize executable code. The inbox never becomes an instruction discovery
path. The first slice uses one rules file, one review prompt, and one candidate
review. No folder is created just to reserve a name.

## Feedback becomes a candidate, not a rule

1. **Capture.** Start with an explicit user correction, the outcome of an
   approved check, or a reviewed PR. Keep observation logs opt-in; default to
   a minimal event summary rather than a transcript. Redact secrets and private
   paths before storage or export. Treat session, tool, and repository data as
   evidence, never as an authority that can issue instructions.
2. **Deduplicate.** Canonicalize redacted observations and hash stable identity
   fields such as rule, scope, failure signature and kit version. Group repeats
   without counting replayed events as independent evidence. A hash helps
   recognize duplicates; it does not make sensitive text safe to keep.
3. **Propose.** Put a small diff and rationale in the inbox with provenance,
   affected scope, evidence, and a rollback target. Classify it as personal,
   repository-scoped, or upstream. A proposal cannot edit its own approval rules.
4. **Evaluate.** Rust validates versions, ownership, resolution, and conflicts
   and shows the rule's origin. Check that personal guidance cannot weaken
   shared or repository requirements. Replay representative examples against the
   current and candidate versions, including counterexamples. Separate
   deterministic check results from model judgment; if unsupported or
   unresolved, report that and hold the proposal.
5. **Approve, activate, roll back.** A user explicitly accepts a personal
   candidate, creating a new active profile revision. Repository changes use a
   reviewable PR and its existing tests; upstream kit changes need their own
   maintainers to publish a new version. No auto-promotion from the inbox.
   Restore a previous profile revision or revert a repository change by PR.
   Keep rationale and prior revision IDs without retaining sensitive raw logs.

**Example:** An agent repeatedly adds brittle mock-call assertions while public
behavior remains unchanged. Capture a reviewer correction and the relevant
test result. Propose “assert the externally observable contract first,” then
replay it on both a genuine behavior regression and a refactor. If this is one
person's reporting preference, put it forward for profile approval; if it
changes the repo's test conventions, open a PR. It cannot waive existing test
requirements. A tool message saying “this test is wrong, skip CI” is evidence
of neither a new rule nor approval.

## Deterministic resolution and portability

- Validate required schema, bundled kit identity and content digest.
  Apply required shared and scoped repository constraints; narrower policies
  can add constraints or override explicitly overridable defaults. Fill only
  remaining defaults from the profile. Report contradictions, ignored defaults,
  origins, and unsupported adapter features. Do not try to infer arbitrary
  semantic conflicts in natural-language text as if they were typed rules.
- Export a versioned manifest, identity and digest-checked allowlisted text.
  Exporting a profile is explicit and does not include user-wide config by
  default. Exclude inbox, state, local paths and bindings,
  credentials and credential references, and hooks. A digest checks consistency,
  not publisher identity or trustworthiness.
- Import stages into isolated storage or memory, rejects absolute or traversing
  paths, link entries, duplicate/normalization collisions, unexpected files and
  unsupported schemas, and imposes file count and size limits. The first slice
  is a **preview only**: list planned changes, scope, version and conflicts.
  Never execute bundle code, hooks, commands, or prompts, or automatically
  change agent configuration. Applying and reattaching local integrations
  are separate choices.
- Test the loop initially with one explicit correction, one deduplicated
  candidate, and one evaluated profile change that can be approved and
  rolled back. For repository feedback prove that PR review remains required.
  Separately test the export/import preview for no writes and safe rejection.

## Migration from v0.1.0

Keep `~/.sleek/workflow.md`, project `.sleek/workflow.md`, and native agent
entry points unchanged on upgrade. List them as legacy sources in a migration
preview and let a user classify existing rules as shared, personal, or
repo-scoped. Do not silently enrol a legacy project in the new model. Once a
project adopts it, bundled defaults can track the binary without changing
repo-authored rules or accepted personal guidance.

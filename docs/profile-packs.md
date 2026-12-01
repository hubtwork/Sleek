# Shared packs and personal profiles

[한국어](profile-packs.ko.md) · Design proposal, not implemented

Sleek should let teams share a versioned engineering workflow without
sharing individual preferences or machine configuration. Rust owns loading,
resolution, archive validation, and previews. An agent reads the resolved
instructions later; exporting or importing never starts an agent or executes
anything from the pack.

```mermaid
flowchart LR
    Pack["Shared pack pinned by project"]
    Profile["Personal defaults in selected profile"]
    Repo["Committed repository and scoped policy"]
    Resolve["Rust resolver: validate, trace origins, report conflicts"]
    Preview["Effective policy and proposed changes"]
    CI["CI: committed inputs only"]
    Attach["Local tools and credentials: attach separately"]

    Pack --> Resolve
    Profile --> Resolve
    Repo --> Resolve
    Resolve --> Preview
    Pack --> CI
    Repo --> CI
    Attach -. "not a policy or export input" .-> Preview
```

## Sources of truth

| Location | Owns |
| --- | --- |
| `~/.sleek/packs/<id>/<version>/` | Locally installed versions of shared packs: a manifest, shared policy, and optional prompt templates and skills. Versions are immutable once installed; changing content means publishing a new version. |
| `~/.sleek/profiles/<id>/` | User-selected defaults, such as enabled optional skills and reporting preferences. Personal instructions are not a team policy or an input to CI. |
| `~/.sleek/state/` | Local active-profile selection, machine-specific paths, tool bindings, and reconciliation state. Credential values stay in the host's credential store; Sleek may hold references. |
| Target repository | A committed lock, where reproducibility matters, and requirements or scoped policy specific to the repository. The lock records the shared pack identity, exact version, and content digest. |

Global means available on the current machine, not automatically active in
every repo. Outside a repo a selected profile can supply defaults. In a repo
with a lock, Sleek resolves that exact shared pack; don't silently use the
newest locally installed version. CI uses only committed policy, the locked
pack bytes, and an explicit Sleek version. It neither reads the developer's
home nor depends on an ambient machine-global policy. Pinning identifies
content; CI still needs an explicit way to obtain or vendor those bytes.

## Resolution contract

1. Validate manifest and schema compatibility first. An unknown required
   schema, missing pinned pack, or digest mismatch is an error, not a silent
   fallback.
2. Apply shared required constraints and applicable repository/scoped
   requirements. Narrower repository scope may add constraints or override
   defaults that were explicitly made overridable. A contradictory required
   rule is a conflict to report, not something to auto-merge or resolve by
   whichever file loaded last.
3. Fill remaining defaults from the selected personal profile without
   weakening any required constraint. Never let personal defaults redefine
   a repository check, permission, or approval boundary.
4. Report the selected version and each effective setting's origin, plus
   ignored defaults, conflicts, and unsupported adapter translations. For
   the same explicit inputs Rust produces the same plan; it does not
   interpret natural-language contradictions or guarantee model compliance.
   Enforceable requirements remain typed checks or external CI gates.

## First slice: export and preview an import

- A portable bundle has a versioned manifest with its kind (shared pack or
  **explicitly selected** personal profile), identity, version, and the
  exact list of text files and their digests. Shared pack exports do not
  implicitly include personal content; review a personal export before
  sharing it. Do not export run history, local paths or bindings,
  credential values or references, or hooks by default.
- Allowlist manifest and declarative text content by path and type. Reject
  absolute and parent-traversal paths, symlinks and hard links, duplicate
  or colliding normalized paths, unexpected files, and unsupported schemas.
  Apply file count and size limits. Read into an isolated staging area or
  memory and verify file digests before planning writes; do not extract into
  the actual home or checkout. No executable files, hook activation, or
  execution of prompt text, commands, or bundled metadata. Digests check
  consistency, not publisher identity or whether text is safe to trust.
- Import defaults to **preview**, showing additions, versions, conflicts,
  and destinations. The first slice stops there; applying, selecting a
  profile, modifying repository or native agent files, and attaching tools
  or credentials are separate, explicit future steps on the destination.
- Test a shared pack round-trip and rejected traversal/collision, corrupt
  content and unsupported version cases. Confirm preview does not change
  the destination and personal data is excluded from a shared export.

## Migration from v0.1.0

Keep `~/.sleek/workflow.md`, each project's `.sleek/workflow.md`, and its
agent entry points unchanged. Show current files as legacy sources in a
migration preview. A user can explicitly classify an existing rule as shared,
personal, or repository-scoped and export the new layer, then propose an
independent project change to pin it. Until that change is applied, existing
agent instructions continue to use the current project policy. Installing
a new Sleek binary does not opt a project into the new resolution model.

# Sleek architecture

Sleek should make the same engineering workflow usable across coding agents
without making those agents share a runtime. Rust owns reproducible operations.
Versioned text guides the parts that need judgment. GitHub and the agent host
retain their own enforcement boundaries.

## Today: a portable policy installer

```mermaid
flowchart LR
    CLI["sleek CLI: setup / init / render"]
    Core["sleek-core: default policy + Adapter contract"]
    Adapters["sleek-adapters: Codex and Claude Code"]
    Home["~/.sleek/workflow.md: personal starter"]
    Repo[".sleek/workflow.md: repository policy"]
    Codex["AGENTS.md: Codex reads the pointer"]
    Claude["CLAUDE.md: Claude Code imports policy"]

    CLI --> Core
    CLI --> Adapters
    Adapters --> Core
    CLI -->|"setup or first init; create only"| Home
    Home -->|"init seeds a missing policy"| Repo
    Adapters --> Codex
    Adapters --> Claude
    Codex --> Repo
    Claude --> Repo
```

The CLI owns arguments and filesystem operations; the core and adapters do not
write files. Existing project policy and entry points are kept intact. The home
policy is a starter, not a live override: editing it does not change existing
projects. Sleek does not yet install skills, execute checks, or launch agents.

## Target: a Rust workflow core and versioned content

```mermaid
flowchart LR
    subgraph Inputs["Versioned inputs"]
        Policy["Repo policy and check config"]
        Pack["Pinned pack: prompt templates and skills"]
        Task["Task: intent, scope and acceptance criteria"]
    end
    subgraph Rust["Sleek: deterministic Rust"]
        Resolve["Core: resolve and validate effective workflow"]
        Project["Adapters: project into supported native surfaces"]
        Check["Check runner: named checks and evidence"]
    end
    subgraph Judgment["Judgment outside the core"]
        Agents["Codex / Claude Code / future agents"]
        Review["Human decision for material changes"]
    end
    CI["Protected PR and required CI"]

    Policy --> Resolve
    Pack --> Resolve
    Task --> Resolve
    Resolve --> Project
    Project -->|"native instructions or manual fallback"| Agents
    Resolve --> Check
    Agents -->|"propose code and design"| Review
    Agents -->|"invoke named checks"| Check
    Check -->|"exit status and evidence"| CI
    Review -->|"approval when required"| CI
```

| Surface | Responsibility |
| --- | --- |
| Rust core | Validate versioned inputs and compute effective config, installation plans, and check specs without provider SDKs or subprocesses. |
| Rust CLI and runner | Read files, apply create-only or explicit reviewed changes, execute configured checks as program plus arguments, and emit exit status and output. Do not turn model-written text into a shell command. Run executable checks only for a trusted checkout. |
| Workflow policy | Durable project rules and decision boundaries: what must hold, who can decide, when to stop. |
| Prompt templates | Task-specific scaffolding for a decision or deliverable. They guide model judgment and do not grant permissions. |
| Skills | Named, discoverable recipes with trigger descriptions, references, and optional calls to named Sleek checks. Keep portable content separate from agent-specific discovery files. |
| Adapters | Translate the same resolved content to native instruction and skill locations. Declare capabilities explicitly; say when a target needs manual loading or does not support a feature. |
| Agent host, human, and CI | Host permissions control local agent tools. Humans decide about material design changes. CI and branch rules enforce objective merge gates. A prompt or a skill is not an enforcement mechanism. |

### Scope and versioning

- **Committed inputs decide reproducible behavior.** An explicit invocation
  selects the task and adapter; it does not silently weaken repository rules.
  The repository selects the pack version and may explicitly override pack
  defaults by ID. User home stores starter content and local preferences for
  setup; implicit home content does not participate in CI or override
  committed policy. Keep conflicting or unsupported requirements visible.
- **One canonical pack, many projections.** Start with a schema version,
  stable IDs and plain text under a pack directory. Keep prompts and skills
  reviewable as code; put reusable check semantics in Rust or a named
  repository command. A new adapter should not copy the underlying policies.
- **No second agent runtime.** Start with native agent sessions. A Rust runner
  can make a check reproducible, not guarantee the underlying build is
  hermetic. Sleek need not own model calls, sessions, sandboxing, or a plugin
  marketplace to prove value.

## First vertical slice: a focused change with evidence

1. Bundle one skill, `verify-change`, with a short prompt: name the behavior
   that could regress, run the relevant check, and report what was not verified.
2. Add a committed config for one named check and expose it as
   `sleek check <id>`. Given the same checkout and toolchain, both agents
   should request the same command, working directory, and pass/fail result.
3. Try that workflow in real Codex and Claude Code sessions on the same fixture:
   one straightforward fix and one change that would alter a public contract.
   Verify the skill is discoverable, failed checks never look green, and the
   contract change is handed to a human rather than silently implemented.
   Keep the existing GitHub merge rule independent of how either model responds.

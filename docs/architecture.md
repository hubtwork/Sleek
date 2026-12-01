# Sleek architecture

[한국어](architecture.ko.md)

Sleek should make the same engineering workflow usable across coding agents
without making those agents share a runtime. Rust owns reproducible operations.
Versioned text guides the parts that need judgment. GitHub and the agent host
retain their own enforcement boundaries.

## Today: a portable policy installer and local attachment

```mermaid
flowchart LR
    CLI["sleek CLI: setup / sync / doctor / init / render"]
    Core["sleek-core: default policy + Adapter contract"]
    Adapters["sleek-adapters: Codex, Claude Code, Gemini CLI"]
    Home["~/.sleek/workflow.md: personal starter"]
    Repo[".sleek/workflow.md: repository policy"]
    Codex["AGENTS.md: Codex reads the pointer"]
    Claude["CLAUDE.md: Claude Code imports policy"]
    Gemini["GEMINI.md: Gemini CLI imports policy"]
    Attachments["Native global files: managed blocks and recorded paths"]

    CLI --> Core
    CLI --> Adapters
    Adapters --> Core
    CLI -->|"setup or first init; create only"| Home
    Home -->|"init seeds a missing policy"| Repo
    Adapters --> Codex
    Adapters --> Claude
    Adapters --> Gemini
    Codex --> Repo
    Claude --> Repo
    Gemini --> Repo
    CLI -->|"explicit approval, then managed sync"| Attachments
    Attachments --> Home
```

The CLI owns arguments and filesystem operations; the core and adapters do not
write files. Existing project policy and entry points are kept intact. The home
policy is a starter, not a live override: editing it does not change existing
projects. Sleek does not yet install skills, execute checks, or launch agents.

## Code boundaries: hexagonal architecture and deep modules

- **Inbound:** `sleek-cli` adapts arguments and JSON to public Rust use-case
  APIs. The binary entrypoint composes the implementations. New command
  handlers do not run Git, write files, or decide product policy.
- **Core:** `sleek-core` owns application policy and use-case APIs. Organize it
  by capability, not by operation or framework layer. Keep the public surface
  small: for example, opening a workspace is one use case, not a protocol the
  CLI or skill reconstructs from fetch, HEAD lookup, and worktree calls.
  Keep ports close to the capability that needs them. A public Rust function
  can be an inbound port; add traits only where a real dependency crosses the boundary.
- **Outbound:** `sleek-adapters` implements core ports for Git, Sleek Home
  persistence, and native agent files. Dependencies point toward the core.
  Skills are shared input-side recipes that invoke the CLI; installing a
  skill into a host is an outbound operation, not host-specific workflow policy.
- **Current vs. target:** `attach.rs` still performs orchestration and writes in
  the CLI crate. Preserve its behavior and move those responsibilities out in
  a focused refactor, not incidentally in unrelated PRs.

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
| Rust CLI and outbound adapters | The CLI translates commands and results. Outbound adapters read files, apply approved writes, and execute configured checks as a program plus arguments without turning model-written text into shell commands. Execute checks only for a trusted checkout. |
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

## Local attachment: implementation and coverage

`setup --dry-run` previews native paths and `setup --apply` attaches them.
`sync` refreshes only manifest-owned sections with intact SHA-256 markers.
The manifest records ownership and the resolved profile path; the section
marker records its digest. `doctor` verifies files on disk, not native agent
context or behavior. The first release does not install startup hooks or
manage profile switches automatically. The remainder of this section describes
the longer-term coverage model.

Installing the binary is not the same as attaching it to an agent. Sleek should
offer an explicit user-scope attach for supported local CLI profiles. The
canonical pack stays in `~/.sleek`; adapters own the agent-specific discovery
rules and project projection. The remaining machine-specific paths never enter
versioned project files.

```mermaid
flowchart LR
    Home["~/.sleek: canonical pack"]
    Attach["Attach plan → review → apply"]
    Profiles["Global bootstrap in each active agent profile"]
    Repo["Versioned repo policy and native project entries"]
    Launch["Start agent from repo root, nested directory, or outside a repo"]
    Native["Agent loads profile baseline and discovers project context"]
    Doctor["Doctor: expected / attached / observed / unsupported"]

    Home --> Attach
    Attach --> Profiles
    Profiles --> Native
    Repo --> Native
    Launch --> Native
    Profiles --> Doctor
    Native -. "native introspection, if available" .-> Doctor
```

| Local CLI | Default global bootstrap | Profile discovery to verify |
| --- | --- | --- |
| [Codex](https://learn.chatgpt.com/docs/agent-configuration/agents-md) | `~/.codex/AGENTS.md` | Honor `CODEX_HOME`; detect `AGENTS.override.md` and explain when it wins. |
| [Claude Code](https://code.claude.com/docs/en/memory) | `~/.claude/CLAUDE.md` | Resolve the configured profile (see [settings](https://code.claude.com/docs/en/settings)); check effective memory and managed exclusions. |
| [Gemini CLI](https://geminicli.com/docs/cli/gemini-md/) | `~/.gemini/GEMINI.md` | Honor [`GEMINI_CLI_HOME`](https://geminicli.com/docs/cli/enterprise/) as a parent of `.gemini`; inspect `context.fileName` and workspace trust. |

- **Resolve the profile rather than guessing paths.** Detect the installed
  executable, supported version, environment overrides, and active instruction
  filename. Accept an explicit profile if a launcher or a different shell
  injects overrides Sleek cannot see. An unknown path is a reported blocker,
  not a reason to write to a default directory.
- **Attach a small, versioned bootstrap.** Render a compact managed section
  or documented native import. Show a diff first, preserve existing content
  and permissions, and refuse to mutate a managed or ambiguous target. Record
  the resolved path and content hash for idempotent updates and safe removal.
  Do not change global settings, PATH aliases, or user tool permissions as
  part of attachment. The common baseline belongs in bootstrap instructions;
  skills publish discoverable metadata but load their full instructions only
  on demand.
- **Treat CWD and host boundaries explicitly.** A supported local profile
  supplies a baseline even outside a repo. For project rules, use the native
  discovery conventions and test a root, a nested path, a worktree, and a
  directory outside Git. For a known agent, an opt-in
  `sleek run <agent> -- ...` can preflight the profile, resolve the repo root,
  and use a documented launch hook or instruction flag when appropriate.
  It must not claim injection when only the disk layout was verified.
- **Distinguish coverage from enforcement.** A direct launch in an
  unattached profile, an already running session, a different machine or
  container, or a cloud/IDE surface without native integration is not
  covered automatically. Use checked-in project files or an explicit
  environment bootstrap there. A loaded instruction does not guarantee
  that the model obeys it; require objective outcomes in protected CI.
- **Keep one canonical skill.** Where discovery overlaps, reuse it instead
  of creating duplicate skill IDs. [Codex](https://learn.chatgpt.com/docs/customization/overview)
  and [Gemini CLI](https://geminicli.com/docs/cli/skills/) support
  `.agents/skills`; use the documented native discovery surface on other
  hosts. Record whether a skill is merely discoverable or actually activated.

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

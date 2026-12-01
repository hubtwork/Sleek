# Sleek: a shared runtime for personal harnesses

[한국어](harness-model.ko.md) · Design proposal, not implemented
· [Local layout and feedback lifecycle](profile-packs.md)

Sleek ships the mechanisms that make a harness usable and improvable. The
user owns the rules, prompts, skills, tools, and decisions that make it theirs.
The public product and each personal harness evolve independently, and meet
through an explicit capability contract.

## Who owns what?

| Public Sleek, shipped from the repository | Personal harness, durable in `~/.sleek` |
| --- | --- |
| Rust resolver, CLI, native adapters, named-check runner, compatibility and permission boundaries | Configuration, accepted rules, user-authored prompts and skills, and declarative tool definitions |
| Built-in kit: starter content and ready-to-use tools | Use the defaults, add new content, or override defaults where allowed |
| Local event format, inspection/monitoring, feedback review, knowledge linking, portability | Decide what is recorded, what becomes guidance, and what is shared |
| Releases can add, improve, or remove public capabilities | Public releases never reset user settings or replace user-owned content |

A repo can own separate scoped policies and enforcement in CI. A personal
coding rule applies to coding; a writing rule applies to writing. Do not
inject every domain's rules and prompts into every session. Start with
explicit profile or task-domain selection, and show each rule's origin and
scope in the resolved result. An adapter translates the resolved result for
the host; the core remains independent of the model and host.

## Install, upgrade, and resolve

1. Install the binary. It provides the currently shipped kit; there is no
   kit history or parallel version directory. With explicit setup, attach
   each supported host and leave user-authored files intact.
2. At session start, resolve relevant built-ins plus the active personal
   content and, if applicable, repository policy. User content can add
   rules or customize allowed defaults; it cannot weaken required repo,
   host, or tool-permission constraints. Report unsupported host features
   rather than claiming the policy was loaded.
3. Upgrade replaces the binary and its built-ins. If a host needs files,
   refresh only Sleek-owned generated projections. A native session
   started immediately after a binary-only upgrade can see stale files if
   no supported start hook or Sleek reconciliation runs. `doctor` should
   distinguish installed, projected, and host-observed status. Where
   automatic refresh is unsupported, tell the user to run `sleek sync`.
4. User content refers to public tools by stable capability ID and input
   contract, not binary path. A removed or incompatible capability is
   reported on the affected prompt, skill, or binding with a migration
   suggestion. Keep the user's definition and do not execute it with a
   guessed substitute. Never reset or silently migrate user config.

**Two-build acceptance case:** Attach build A in a disposable home and seed
config, an accepted rule, a pending proposal, and a repo rule. Replace only
the binary with B, whose kit changes a harmless marker. Start a native agent
before reconciliation and record what it actually sees. Sync or run the
supported start hook; a fresh session must then see B, with the four original
records byte-for-byte unchanged. Only a separate approval can make the
pending rule visible in a later session.

## What Sleek provides for growth

- **Run and inspect.** Offer registered tools through one named interface
  with validated arguments and declared effects. Report which rule, prompt,
  skill, or tool ran and its result; a local status view surfaces drift,
  failed checks, and outdated attachments. Instrument operations Sleek owns
  or that a documented adapter can observe, not every action a native
  agent might take. Host permissions still apply.
- **Capture and improve.** Store minimal local events, with provenance,
  redaction, and opt-in storage for richer evidence. Turn a correction or
  recurring result into a candidate, test it against a representative case
  and counterexample, then route it to personal approval or repository
  review. A log, model response, or imported artifact cannot approve itself.
- **Link knowledge.** Start with typed relationships between records, not a
  graph engine. For example: a rule `applies_to` coding tests, a review
  event `observed` a brittle assertion, a proposal `supported_by` that
  event `amends` the rule, and a deterministic check `evaluates` the
  proposal. Use those links to explain why guidance exists, detect
  duplicates, and find evidence when changing it.
- **Share deliberately.** Export selected accepted rules, prompts, skills,
  and declarative tool definitions or references. Do not export raw logs,
  inbox, credentials, machine bindings, or executables by default. Import
  into preview first: show scope, conflicts, required capabilities and
  permissions. Activating imported content, and binding or approving a
  tool on the destination, are separate choices; import never executes it.

## First end-to-end slice

Use one coding review prompt and one deterministic check. Record one
verified result, propose a small personal rule change, approve it, and
observe the rule in a fresh supported agent session. Export that accepted
content and preview it in a second home without copying credentials or
paths. Test the A-to-B upgrade separately. This proves the common rails can
grow one personal harness; a dashboard, graph database, and plugin
marketplace are not required to prove it.

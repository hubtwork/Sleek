# Sleek workflow

1. Read the surrounding code, repository instructions and relevant tests. Use
   existing module boundaries and conventions. Flag contradictions rather than
   silently treating stale documentation or accidental behavior as policy.
2. Proceed with scoped, reversible changes within the requested behavior. If
   the work would change a public contract, a data invariant, or a module
   boundary beyond the agreed scope, stop before that change. State the
   behavior to guarantee, your recommendation, and its trade-off. Keep
   unrelated refactors out of the diff.
3. Verify the change through the relevant entry point. Add a regression test
   when it can catch a concrete failure. Prefer checks of behavior over
   implementation details. Do not claim that an unrun check passed.
4. Hand off with the change, the commands run and their results, and any
   unresolved decisions or unverified behavior. Do not push or deploy unless
   explicitly authorized.

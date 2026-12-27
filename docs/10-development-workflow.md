# Development Workflow

## 1. Repository bootstrap

Before coding: - Confirm installed Rust toolchain. - Confirm Java 21
availability. - Confirm Node.js LTS and package manager. - Create root
workspace. - Add formatter/linter configuration. - Add CI skeleton. -
Add license and contribution guidance.

Do not generate every module as empty scaffolding. Add modules when the
corresponding phase needs them.

## 2. Branching

Recommended: - `main`: always buildable. - `feat/<short-name>`: focused
feature. - `fix/<short-name>`: focused fix.

## 3. Commit convention

Use Conventional Commits: - `feat(core): add HTTP listener` -
`fix(proxy): preserve response streaming` -
`test(manager): cover restart backoff` -
`docs(architecture): clarify WAR process model`

## 4. Phase workflow

For every phase: 1. Read the phase document. 2. Inspect repository and
current tests. 3. Present implementation plan and risks. 4. Implement
only scoped tasks. 5. Add/update tests. 6. Run format, lint, typecheck,
tests, build. 7. Update docs and examples. 8. Report acceptance
checklist. 9. Stop and wait for approval.

## 5. Change control

An architecture change requires: - reason - alternatives considered -
impact on compatibility/security/performance - migration plan - ADR

## 6. Cursor task template

``` text
Read AGENTS.md and the current phase document.
Inspect the current repository state before changing files.
Implement only the next unchecked task in the current phase.
Do not start future phases.
Explain the design briefly, then make the smallest cohesive change.
Add unit/integration tests.
Run all relevant format, lint, typecheck, test and build commands.
Update docs and checkboxes.
Report files changed, commands/results, limitations, and acceptance status.
If requirements are ambiguous or conflict with an existing ADR, stop and ask.
```

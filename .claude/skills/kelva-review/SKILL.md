---
name: kelva-review
description: "Independent review of the current Kelva branch before its pull request opens, in a fresh context with no sight of how the change was written. Use after the gate passes and before opening or updating a pull request."
argument-hint: AIO-n
context: fork
agent: kelva-reviewer
---

Review the current branch for issue $ARGUMENTS.

1. Find the change: `git fetch origin development`, then `git diff origin/development...HEAD` and
   `git log origin/development..HEAD`.
2. Read the brief at `_brief/$ARGUMENTS.md` (its acceptance checks and "do not touch" list are the
   contract), the path rules for each crate touched (`.claude/rules/`), `AGENTS.md` and
   `.claude/skills/kelva-safety-tests/SKILL.md`. Without a brief, say so and judge against the
   commit messages.
3. Check the claims you can: run the touched crates' tests (`cargo nextest run -p <crate>`) when a
   finding depends on them.
4. Report the findings as your agent definition says, most severe first, or "no findings".

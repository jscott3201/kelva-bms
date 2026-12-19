---
name: kelva-pickup
description: "Take one Kelva issue (AIO-n) from its brief to a merged pull request in a specialist slot. Use when a session is handed an issue, resumes one, or finishes one and needs the hand-back."
---

# From issue to merged pull request

You work one issue at a time, in your own worktree, inside your lane's paths. `AGENTS.md` is the
process; this is the order to do it in.

## 1. Read the brief

- The brief is the issue text from the lead: outcome, entry points, acceptance checks, "do not
  touch" list, blockers, the design note to follow. If you only have `AIO-n` and a Linear connector,
  read the issue and its comments. **Never write to Linear**: no status changes, comments or new
  issues. The design project does that; what you need changed goes in your hand-back.
- Save the brief as `_brief/AIO-n.md` in your worktree. `_*/` folders are never committed, and the
  reviewer reads the brief from there.
- Stop and tell the lead, without writing code, when:
  - the issue is not Ready, or a "blocked by" issue is still open;
  - its entry points are outside your agent's paths (say which lane they belong to);
  - it is too thin to build: then write a one-page note in `docs/design/<topic>.md` and open it as
    a draft pull request instead.

## 2. Branch

```bash
git fetch origin development
git switch -c <area>/<what-it-does> origin/development
```

`<area>` is the crate's short name (`points`, `drivers`, `runtime`, `faults`, `model`, `alarms`,
`history`, `schedules`, `api`, `node`, `web`) or `ci`, `docs`. Never an issue number or milestone.

## 3. Build

- Read the path rules that load for your crate and the design note in `docs/design/` the brief or
  your agent names. Where the brief, a rule and the note disagree, stop and ask.
- Write the tests with the code, against `kelva-safety-tests`. While working, build and test only
  your crate (`cargo nextest run -p <crate>`; `npm test` in `web/`).
- Every public item has rustdoc: what it is, units, invariants, when it fails. No `unsafe`, no
  `todo!`, no `unwrap` outside tests.
- Keep the diff to the issue. A fix you notice elsewhere goes in the hand-back as a proposed issue.
- Needs from another repository go through `kelva-upstream-ask`, never a patch or a workaround.

## 4. Prove and review

- Run the gate with `kelva-gate` and keep the tail of its real output.
- Run `/kelva-review AIO-n`. Fix each finding, or answer it in the pull request body.

## 5. Open the pull request

- Add a changelog fragment when behaviour, a surface or a published claim changed
  (`changelog.d/README.md`).
- Title `type(scope): what it does`, imperative. Body: `Fixes AIO-n` for each issue it closes
  (`Part of AIO-n` only links; never write a negated closing phrase), what changed and why in two
  paragraphs, the gate tail, the review findings and how each was handled, the fragments and
  documents you updated.
- `git push -u origin <branch>`, then open the pull request into `development`.

## 6. Merge

- Wait for `CI OK` to **report** green on the head, with the branch up to date with `development`.
  If another slot merged first, update from `development` and wait for `CI OK` again.
- Squash-merge once the reviewer's findings are handled. No pull request waits for a person's
  review, the write path included (owner decision, 2026-12-19).
- Merge one pull request at a time across the slots.

## 7. Hand back

End with a hand-back for the lead (Justin passes it on), in a few lines: the pull request link and state, what is done against each acceptance
check, proposed follow-up issues (title and one line each), upstream asks, and anything the next
issue in your lane should know. Then switch your worktree to the next brief.

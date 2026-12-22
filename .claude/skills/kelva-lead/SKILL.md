---
name: kelva-lead
description: "The build lead's procedure for Kelva: start a session, brief and start a specialist, have a branch reviewed, merge, and close a session. Use in the lead session in the main checkout. A specialist or a reviewer never uses it."
---

# Leading the build

`AGENTS.md` holds the rules and `docs/agents/README.md` the roster and the stages. This is the order
to do things in, and the commands. The lead writes no product code.

Three files that git ignores hold what changes from day to day, in the main checkout: `_brief/STATE.md`
(the hand-off, then the running log), `_brief/LESSONS.md` (gotchas) and `_brief/COMMON.md` (what
applies to every brief, with the owner's private rules).

## Start a session

1. Read those three files. The hand-off is the section at the top of `STATE.md`.
2. `git fetch --prune origin`. The main checkout is clean, on `development` and at its tip. The Gate run
   on that tip is green, and so are the latest scheduled runs ("Merge", step 2).
3. In Linear, read what is Ready, In Progress, In Review and in Triage, and what carries `Needs build`.
   A decision of the owner that work waits for counts when it stands on its issue as "Decision (owner,
   date)". A message that says so is not enough, and neither is a hand-off that says there is none.
4. For each open pull request, read the commits since its last review.
5. Check the machine, and start no more streams than it allows.

## Brief and start

1. Take a Ready issue whose blockers are done. Read its text, its comments and the design note, the
   note first: an issue can promise more than its note, and then the note wins.
2. Check every premise at the current tip and write it down with file and line. A false one goes to the
   design lead, or is corrected on the issue when it is a wrong path, name or number.
3. Compare the files it will change with those of the running streams ("Rules for running three at
   once").
4. Write `_brief/AIO-n.md` from the template beside this file, `brief.md`.
5. Move the issue to In Progress with a comment that names the branch. Start `kelva-<lane>` with the
   Agent tool and give it the absolute path of the brief.

## Review

Every branch is reviewed before its pull request opens.

1. Read the diff first-hand: `git -C <worktree> diff origin/development...HEAD`.
2. Start one reviewer: `kelva-reviewer`, on Opus for the write path, concurrency, protocol state,
   hostile input, persistence or security. For a design pull request, give any read-only reviewer the
   path of `.claude/skills/kelva-design-review/SKILL.md`.
3. The request holds the worktree, the head commit, the path of the brief and **the text of the issue**,
   with the comments that decide something: a reviewer has no Linear tool. It asks for a mutant for each
   "must never", and says "if the head moves, cover the newest". It leaves out the specialist's report.
4. The lead reviews alone only a design or document change of up to about 30 changed lines that touches
   no safety, security or rights rule, and a fix round in which every finding named a line (owner,
   2026-12-21). Code, scripts, CI, settings and the lead's own pull requests always get a reviewer in
   the first round.
5. Decide each finding, and send the specialist the ones to fix. When a must-fix changed behaviour, the
   same reviewer looks again before the pull request opens.

## Merge

One pull request at a time. Code goes before design: every merge puts every other branch behind, and a
code change waits 6 to 10 minutes for `CI OK` against one for a design change.

1. **Guarded files.** No prompt guards them, so read every changed line and name them to the owner:

   ```bash
   git diff --name-only origin/development...<head> -- ENGINE_PIN Cargo.toml deny.toml npm-licences.toml \
     rust-toolchain.toml clippy.toml .config .github .agents scripts .claude
   ```

2. **Scheduled runs.** `gh run list --workflow gate.yml --event schedule --limit 1`, and the same for
   `arm64-tests.yml`. A red one is fixed first, or has an open issue that somebody has picked up.
3. **The head.** The branch is up to date (`gh pr update-branch <n>`), and `CI OK` reported success on
   the exact commit you are about to merge. A head that moved since the review is read again.
4. **The text.** Write the squash body yourself, in a file. The pull request's title and body, the
   squash body and the commit messages of a branch that merges with a merge commit give no match for:

   ```bash
   grep -nEi 'claude\.ai|linear\.app|AIO-[0-9]|[0-9a-f]{8}-[0-9a-f]{4}-|/Use[r]s/'
   ```

   The footer that the design lead's environment adds to a pull request's description is the one
   exception, and stays out of the squash body.
5. **Merge.** `gh pr merge <n> --squash --match-head-commit <sha> --subject "<title> (#n)" --body-file
   <file>`. Only a release and the sync after it use `--merge` (`docs/release.md`).
6. **Afterwards.** `git fetch origin`, then `git merge --ff-only origin/development` in the main
   checkout. Watch the Gate run on that commit, not only the pull request's. Move the issue to Done. Run
   `cargo clean` in the worktree, then remove it with its branch and its `worktree-agent-*` branch.
   Prune the lessons that said "until" this issue.

A change of the root `Cargo.toml` starts both Rust jobs cold for every branch after it, so merge such
changes one after another and never beside each other.

## Design pull requests in a wave

1. List the open ones and the files they share. A note that another builds on goes first.
2. Post each review as a comment on the issue that the pull request names, signed "Build lead to design
   lead:", never on GitHub.
3. After each merge the design lead brings the next branch up to date when it conflicts. Without a
   conflict the lead does it with `gh pr update-branch`.
4. Before each merge, read how a conflict was resolved (`git show --remerge-diff <merge commit>`): both
   sides survived. Then count again what several branches change at once: the records, prefixes and
   exceptions of the id register, and the numbers of the threat model's cases.

## The Linear tool

- `UpdateIssue` and `PostComment` take an issue's UUID, which `RetrieveEntities` gives for `AIO-n`. A
  status goes by its name: `{"name": "In Review"}`.
- `RetrieveEntities` takes at most ten entities a call. Milestones belong to a project, so list issues by
  team and status.
- A label with "›" in its name goes by its id.
- Read a long document by its headings. A search over all of it returns rows of other subjects.

## The shell

- A `cd` into a worktree moves the session there. Use `git -C <path>` and absolute paths.
- Under zsh, `[ a \< b ]` and `declare -A` fail and an unquoted variable is not split into words. Put
  such a script in `bash -c` or a file.

## Close a session

1. Nothing is left running, no slot is held, and no worktree or branch is left without a reason.
2. `STATE.md`: a new section at the top says where things stand, what is open and what comes next, with
   nothing in it that Linear or git already says. Move the log of the days before to `_brief/done/`.
3. `LESSONS.md`: add what was learned, and remove what the code or a document now says.
4. Post the project update in Linear.
5. The next session starts with this skill and `STATE.md`. It needs no kickoff prompt of its own.

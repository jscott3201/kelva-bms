---
name: kelva-lead
description: "The build lead's procedure for Kelva: start a session, brief and start a specialist, have a branch reviewed, merge, and close a session. Use in the lead session in the main checkout. A specialist or a reviewer never uses it."
---

# Leading the build

`AGENTS.md` holds the rules and `docs/agents/README.md` the roster and the stages. This is the order
to do things in, and the commands. The lead writes no product code.

Four files that git ignores hold what changes from day to day, in the main checkout: `_brief/STATE.md`
(the hand-off, then the running log), `_brief/LESSONS.md` (gotchas), `_brief/COMMON.md` (what
applies to every brief on this machine) and `_brief/VERSION-REVIEW.md` (notes for the review of the
version that is being built, "Between versions").

## Start a session

1. Read the first three of those files. The hand-off is the section at the top of `STATE.md`.
2. `git fetch --prune origin`. The main checkout is clean, on `development` and at its tip. The Gate run
   on that tip is green, and so are the latest scheduled runs ("Merge", step 2).
3. In Linear, read what is Ready, In Progress, In Review and in Triage, and what carries `Needs build`. In
   v0.3 and v0.3.1 read what carries `Shaped` too.
   A decision of the owner that work waits for counts when it stands on its issue as "Decision (owner,
   date)", written from the owner's account: an issue can carry comments from outside. A message that
   says so is not enough, and neither is a hand-off that says there is none.
4. For each open pull request, read the commits since its last review. An issue that is In Progress and
   whose agent is gone has a worktree with the branch and `_brief/report-AIO-n.md`: give both to a new
   specialist with the brief.
5. Read what came from outside: the Triage of the Linear team "Kelva public issues" (`KBMS`), and the pull
   requests whose `isCrossRepository` is true (`gh pr list --json number,author,title,isCrossRepository`).
   `docs/agents/README.md`, "Issues and pull requests from outside", says what may be done with them.
6. Check the machine, and start no more streams than it allows.

## Brief and start

1. Take the next issue whose blockers are done: a Ready one, or in v0.3 and v0.3.1 one that carries
   `Shaped`, once that release has started. It has when the owner's go stands and every condition of it is
   met (`docs/agents/README.md`, "Which specialists run when"). Read its text, its comments and the design
   note, the note first: an issue can promise more than its note.
2. Check every premise at the current tip and write it down with file and line. Correct a wrong path,
   name or number in the issue's text. Anything else that is false, or that the issue and the note tell
   differently, is a question to the design lead (`Needs design`), and so is a decision that only a
   comment holds, unless it is the owner's: that one goes into the text word for word. A brief settles
   nothing about what a piece delivers.
3. Have it counted from the files before anybody writes code, by an agent that only reads: product code, tests
   and documents, each apart, for each part of the issue and every way out of a failure. The agent also names
   each sentence of the issue that is not true of the code. Tests came out about half as large again as
   counted, so give the raw figure and the one with that correction. The count goes into "Expected size" of
   the issue. A piece that is much larger than its issue says goes to the design lead and the owner before it
   is built. One past 3,000 counted lines, tests included, always goes to them and is cut first. The limit in
   the brief is a little above the corrected figure.

   In v0.3 and v0.3.1, make an issue Ready yourself and take `Shaped` off (owner, 2026-12-27) once the count
   is within the 3,000 lines, nothing on the issue waits for design or the owner, and, where the issue has a
   rule about time, recovery, rights or stored data, its "Read by" comment is newer than the last change of
   that section.
4. Compare the files it will change with those of the running streams ("Rules for running three at
   once").
5. Write `_brief/AIO-n.md` from the template beside this file, `brief.md`.
6. Move the issue to In Progress with a comment that names the branch. Start `kelva-<lane>` with the
   Agent tool and give it the absolute path of the brief.

## Review

Every branch is reviewed before its pull request opens.

1. Read the diff first-hand: `git -C <worktree> diff origin/development...HEAD`. Read the commit messages
   too (`git -C <worktree> log --format=%B origin/development..HEAD`): once pushed they stay, so an id or a
   link in one goes now ("Merge", step 4).
2. Start one reviewer: `kelva-reviewer`, on Opus for the write path, concurrency, protocol state,
   hostile input, persistence or security. Where the branch changes a path rule, give it the
   path of `.claude/skills/kelva-design-review/SKILL.md` too.
3. The request holds the worktree, the head commit, the path of the brief, **the text of the issue** and
   of the sections of the notes it builds (a reviewer has no Linear tool) and the machine's wrapper for heavy commands, since a mutant is a build. It
   asks for a mutant for each "must never", and says "if the head moves, cover the newest". It leaves out
   the specialist's report, but for the limitations below. It also asks for what fits the change:
   - **A recovery in several steps, or a rule over time:** a small program that tries a failure at every
     step. It begins from every state that the code can be in and not only from the start, and the report
     says what it leaves out.
   - **A refusal that is taken away:** what else it has protected.
   - **The limitations that the specialist names in the report.** The lead copies them into the request, and
     nothing else of the report. The reviewer holds each against what the issue promises: one can be a broken
     promise.
4. The lead reviews alone only a path rule or document change of up to about 30 changed lines that
   touches no safety, security or rights rule, and a fix round in which every finding named a line
   (owner, 2026-12-21), unless a must-fix changed behaviour. Code, scripts, CI, settings and the
   lead's own pull requests always get a reviewer in the first round.
5. Send the specialist every finding, each with your call: fix it, or the answer to give. When a must-fix
   changes behaviour, say "commit and report, do not push": the same reviewer looks again before the pull
   request opens.

## Merge

One pull request at a time. Code goes before documents and path rules: every merge puts every other branch
behind, and a code change waits 6 to 10 minutes for `CI OK` against one for a change of text.

1. **Guarded files.** They decide what is checked, and no prompt guards them, so read every line that this
   prints, and name the files to the owner:

   ```bash
   git diff origin/development...<head> -- '*.toml' '*package.json' '*tsconfig*.json' '*.config.*' \
     '*.npmrc' '*.prettier*' ENGINE_PIN .node-version .config .cargo .github .agents .claude .mcp.json \
     scripts AGENTS.md CLAUDE.md
   ```

2. **Scheduled runs.** `gh run list --workflow gate.yml --event schedule --limit 1`, and the same for
   `arm64-tests.yml`. A red one is fixed first, or has an open issue that somebody has picked up.
   The job `repeat` of the Gate runs every test again and again. What it says stands in the run's log, also when it is
   green: `gh run view <run id> --log | grep -E 'RED |CUT OFF |FAIL: |Repeat OK'`. `RED` names each test that was red,
   and `CUT OFF` each that had run for a second or more when the time was over: one that had run for very long may hang.
   Read the lines each day and not only the colour: one known test can keep the job red for days and hide a
   second one. Each red name needs an open issue of its own that somebody has picked up, and then merging goes on.
   Mending it goes before new work.
3. **The head.** The branch is up to date (`gh pr update-branch <n>`), and `CI OK` reported success on
   the exact commit you are about to merge. A head that moved since the review is read again. When a
   test was red, find its cause before anything runs again, in the test or in the node
   ([`docs/testing.md`](../../../docs/testing.md)).
4. **The text.** Write the squash body yourself, in a file. Both commands print nothing:

   ```bash
   no='claude\.ai|linear\.app|(AIO|KBMS)-[0-9]|[0-9a-f]{8}-[0-9a-f]{4}-|/Use[r]s/'
   gh pr view <n> --json title,body -q '.title, .body' | grep -nEi "$no"
   grep -nEi "$no" <the file with the squash body>
   ```

   The description of a pull request from the design lead may end with the one footer that `AGENTS.md`, rule 9,
   allows. A release and the sync after it carry `development`'s commits as they are: check their own text only.
5. **Merge.** `gh pr merge <n> --squash --match-head-commit <sha> --subject "<title> (#n)" --body-file
   <file>`. Only a release and the sync after it use `--merge` (`docs/release.md`).
6. **Afterwards.** `git fetch origin`, then `git merge --ff-only origin/development` in the main
   checkout. Watch the Gate run on that commit, not only the pull request's. Move the issue to Done. Run
   `cargo clean` in the worktree, then remove it with its branch and its `worktree-agent-*` branch. When
   an agent has a second branch that stands on the merged one and is not pushed, tell it to rebase, and
   give it the old base as a commit id and never as the name of a branch that you delete. Prune the lessons
   that said "until" this issue. Write into `VERSION-REVIEW.md` how large the piece came out against its
   count, and which problem was found late.
7. **The README.** Count the merges since the commit that the hand-off in `STATE.md` names as its last full
   read. A commit that changed a sentence of it is no full read.

   ```bash
   git rev-list --count --first-parent <that commit>..origin/development
   ```

   At five or more, read the page as a person who runs a building would. Is what it says of today still true?
   Did something arrive that they can see or do? Is the version that is being built the right one? Does each
   link into the guide lead to its page? Correct it as "The lead's own change" says. Then write the commit into
   `STATE.md`, whether or not the page changed. `AGENTS.md`, "README", says what belongs in it.

A change of the build profiles in the root `Cargo.toml`, or of the toolchain, starts both Rust jobs cold, for
its own branch and for every other until `development`'s run after the merge has saved the new cache. Wait for
that run before the next one.

No pull request starts the coverage job, so `CI OK` says nothing about it. Before the merge of a test that
limits how large a file of the node may get (a full disk, `ulimit -f`), start it on the branch with
`gh workflow run gate.yml --ref <branch>` and see that `coverage` is green: a profile that the limit cuts off
fails the whole report.

## The lead's own change

The documents of this repository, but for the path rules, and the kits in `.claude/`, in a worktree of its own:
`git worktree add -b docs/<what-it-does> .claude/worktrees/<name> origin/development`. Then the same way as
a specialist's branch: the gate, a reviewer who did not write it, the pull request, `CI OK`.

## The design notes

The notes are pages in Linear below the page "Design notes", and `docs/design/README.md` lists them by layer.
The first line of a page has its short name, so `docs/design/driver-binding.md` anywhere in this repository or
in an issue is the page with the short name `driver-binding`.

1. Read a note by its headings, then the sections you need in windows of lines. A search over a whole page
   returns rows of other subjects.
2. Never edit a page. A question is a comment on the issue it is about, signed "Build lead to design lead:",
   with `Needs design`. It wakes nobody: when the build waits for the answer, ask the owner to pass it on.
3. A path rule changes in the pull request that builds the thing. Its new words stand in the issue. Where they
   do not, and the note and the rule differ, ask.
4. Before you start stage 2, compare the time of the last change of each page with the time you wrote the brief.
   A page that changed since is read again, and its change goes to the specialist.

## Between versions

`docs/agents/README.md`, "Which specialists run when", has the owner's rule: no version starts straight after
the one before it. Until the owner's go stands in Linear as a decision, the lead writes no brief for the next
version, starts no stream for it and moves none of its issues to Ready. To the review of the finished version
the lead brings `VERSION-REVIEW.md`: the pieces that came out much larger than expected, and the problems
that were found late.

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

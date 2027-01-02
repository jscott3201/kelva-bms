# Releasing the node

A release takes `development` as it stands into `main` (v0.12 will not, see "Candidates", and neither will
a patch of v0.5.3, see "A patch of v0.5.3"), with its changelog section assembled from the
fragments, and the lead tags the commit that the merge leaves on `main`. Afterwards `main` goes back
into `development`, so that the next release can merge. The release workflow that builds, signs and
publishes from a tag is designed in the note `releases-and-channels.md`
and not built yet: until it is, a release is its tag and its section in [`CHANGELOG.md`](../CHANGELOG.md). v0.5.3
adds one Debian package for each architecture with its published SHA-256, and no signature. Who builds and
publishes them, and at which step, is not written yet: AIO-1162 writes it here before that tag.

The owner chooses when to release. The lead prepares the release, merges its pull requests and creates the
tag (owner, 2026-12-26). The commands here are git, `gh` and [`scripts/changelog.py`](../scripts/changelog.py),
whose header lists everything it refuses. The build, lint and test commands are the gate's: run
`bash .agents/gate.sh` and read the script, never a copy of it.

## One version, one form

- **The version** is `version` in `[workspace.package]` of the root `Cargo.toml`, `X.Y.Z`. Every crate
  takes it from there.
- **The tag** is `vX.Y.Z`. A candidate is `X.Y.Z-rc.N` and its tag `vX.Y.Z-rc.N`. The release manifest
  will carry the version without the `v`, and its signing certificate the ref `refs/tags/v<version>`
  (design note, "The manifest").
- **The changelog heading** is `## [X.Y.Z] - YYYY-MM-DD`, dated in UTC.
- A milestone named `v0.N` is released as `0.N.0`, and one named `v0.N.M`
  as `0.N.M`. Before v0.12 only v0.5.3 has patches, `0.5.4` and on, because no other release before v0.12
  publishes a package of the node: a defect in one of those is fixed in the next milestone. No milestone takes
  a number after `0.5.3` in that line. From v0.12 on a milestone has two numbers, and the third is for patches
  only.
- v0.4, v0.4.1 and v0.4.2 are for test machines only, because the security gate for all that the API opens
  runs before v0.4.3. Their release notes say so.
- The first release kept the form it was made in: the tag `v0.1` and the heading `## [0.1]`, for the
  version `0.1.0`. Neither changes, and `assemble` reads `## [0.1]` as `0.1.0`.
- Between releases, `development` builds carry the version of the last release, or of the one being
  prepared.
- The `version` in `web/package.json` and `guide/package.json` belongs to private packages that
  nothing publishes. It is not the release version, and nobody bumps it.

## Before you start

- The owner chooses when a milestone is released.
- `main` is an ancestor of `development`:
  `git fetch origin && git merge-base --is-ancestor origin/main origin/development` succeeds. If it
  fails, bring `main` back first (step 5), then start here.

## 1. Prepare the changelog on a branch

Cut `release/assemble-the-changelog` from `development` in a worktree of its own, never by switching
branches in a checkout that others use:
`git fetch origin && git worktree add -b release/assemble-the-changelog <path> origin/development`.

1. **Set the version.** Set `version` in the root `Cargo.toml` to `X.Y.Z` and run
   `cargo update --workspace`, which changes only the workspace's own entries in `Cargo.lock`. The gate
   refuses a lockfile that is out of date. Set the tag in the `git clone` line of `README.md` and of
   `guide/src/content/docs/develop/build-from-source.md` to `vX.Y.Z` too. That tag does not exist until
   the release is tagged (step 4), so neither line works from this merge until then.
2. **Read the section first.**
   `python3 scripts/changelog.py assemble --version X.Y.Z --date YYYY-MM-DD --output <file>` writes
   the whole new changelog to `<file>` and changes nothing else. Pass `--date` with the day the
   release is meant to be tagged: without it, the date is today's in UTC. Correct a fragment that no
   longer holds, such as one that says a part is not there yet which this release has, in the
   fragment itself, take out one that tells only a plan, and read again.
3. **Assemble.** `python3 scripts/changelog.py assemble --version X.Y.Z --date YYYY-MM-DD` writes the
   section under `## [Unreleased]` and deletes the fragments it took. It refuses, and writes nothing,
   a version that is not in the form above, is not the one in `Cargo.toml`, is not the tag of the two
   clone lines, or is not newer than every section already there, as well as a broken fragment, no fragment at all, and text under
   `## [Unreleased]`. A write that fails leaves `CHANGELOG.md` as it was, and a fragment it could not
   delete afterwards is named.
4. **Write the highlights.** A short paragraph right under the new heading, before its first `###`, says
   what the release is for and who it is for. A short summary follows: what the node can do now, and
   what it can't do yet, above all to which equipment it writes (owner, 2026-12-27). The lead checks
   each sentence of it against the code. One line points to the roadmap and to the
   guide's page "How Kelva works". Apart from a late change's bullet (below), it is the only text written by
   hand: every entry comes from a fragment.
5. **Correct what the release makes untrue.** `README.md`, `SECURITY.md`, the guide's first page and
   the banner on every page of the guide (`guide/src/content.config.ts`) say that there is no
   release to install yet, and what the node can do today. Correct what it can do at every release,
   and with it the pages `how-kelva-works.md` and `what-kelva-may-write.md` of the guide, which say
   what holds today. Once the guide is published, a link of `README.md` into `guide/src/` takes the
   page's published address. Give each page of the guide that is new since the last release and that a
   reader of `README.md` looks for a row in its table. The first sentence goes with the first
   release that publishes a build, planned as v0.5.3: a package for a node that only reads. From
   then on the pages say that this one can be installed, that it only reads, and that v0.12 is the
   first release meant for everybody.
   The releases from v0.6 to v0.11.5 publish no package of the node: v0.11.4 builds the full package and
   tests it, and v0.12 is the first to publish it. For v0.5.3, `SECURITY.md` gets a row that
   says that v0.5.3 gets fixes until v0.12 is released. The release notes and the install page say
   that the node only reads, that no real building has run it and no outside party has tested it,
   how to check the SHA-256, and that the building stays on v0.5.3 and its patches until v0.12,
   which takes over everything it has. Until v0.5.3 the banner names the version that the guide
   describes. For v0.12, `README.md`, `SECURITY.md`, the guide's first page and its install page,
   and the release notes say that no real building has run the version, whether an outside
   penetration test was made, which limits of the performance budget
   (`docs/design/performance-budget.md`) are still open, each in words because a reader outside
   cannot open the note, and what the 30 day run left out. Whether "Kelva is not ready for a
   building" stays in `README.md` and `SECURITY.md` then is the owner's decision.
6. **Open the pull request.** Commit those files, `Cargo.toml`, `Cargo.lock`, `CHANGELOG.md`, the two
   clone lines and the deleted fragments, run the gate, and open a pull request into `development` titled
   `chore(release): assemble the changelog for X.Y.Z`. It merges like any other, squashed, once
   `CI OK` is green. A change to the root `Cargo.toml` starts both Rust jobs from a cold cache
   ([`testing.md`](testing.md), "Caches"), so expect a slow run.

From that merge until the sync in step 5 merges, only pull requests for the release itself merge
into `development`: the preparation pull request, a late change the release must carry, and the
sync. Anything else would go out in the release without a line in its section, leave its fragment
over, or put the sync behind `development`.

**A late change.** A change that the release must carry after the preparation pull request merged
writes its fragment as usual and then moves the bullet by hand into the assembled section, under its
`###` heading (added in the order of the sections where the section has none yet) and in the order of
issue numbers, and deletes the fragment. Its reviewer checks the bullet against the fragment rules in
[`changelog.d/README.md`](../changelog.d/README.md). This and the highlights are the only hand edits
to `CHANGELOG.md`.

## 2. Open and merge the release pull request

Open a pull request from `development` into `main`, titled `release: vX.Y.Z, <milestone name>`. Its
body gives the highlights and points at the section in `CHANGELOG.md`.

Before it merges:

- `python3 scripts/changelog.py check --no-fragments --version X.Y.Z` passes on its head: no
  fragment is left, `Cargo.toml` and the newest section of `CHANGELOG.md` both name `X.Y.Z`, and the
  clone lines of `README.md` and "Build from source" name `vX.Y.Z`.
- `CI OK` reported green on its head.
- An ARM64 run on `development` (`gh workflow run arm64-tests.yml --ref development`) is green. The
  rule is about the merge commit (step 3), but a failure costs less here, before anything reaches
  `main`.

The lead merges it with the **merge-commit** method, never squashed:
`gh pr merge <number> --merge --match-head-commit <head commit>`. The merge commit it leaves on
`main` is the commit that the ARM64 run and the tag name. Because `main` was an ancestor of
`development`, that commit's tree is the head's tree.

## 3. Check the merge commit on `main`

The push to `main` starts the Gate workflow on the merge commit, and a pushed merge commit runs every
lane, so `rust-test` runs there too. Use the full 40-character commit id in each command: a short one
finds nothing and reports no error.

1. **`CI OK`.** Confirm that it reported green on the merge commit:
   `gh run list --workflow gate.yml --commit <merge commit>`.
2. **ARM64.** Start the ARM64 run on it while `main` still points at it:
   `gh workflow run arm64-tests.yml --ref main`. Find it with
   `gh run list --workflow arm64-tests.yml --commit <merge commit>`; its title and summary name the
   commit it tested, which must be the merge commit.
3. **The counts.** nextest's summary and the doctest results of the ARM64 run must equal those of the
   Gate run's `rust-test` job on the same commit ([`testing.md`](testing.md), "ARM64 before a
   release"). If `rust-test` was skipped or never ran on that commit, start the Gate workflow by hand on
   `main`: `gh workflow run gate.yml --ref main`, which takes every lane.
4. **The record.** Comment on the release pull request with the merge commit, a link to each of the
   two runs, and the counts of each.

If either run is red, or the counts differ, do not tag: bring it to the owner. What follows is not
settled yet (AIO-1014).

## 4. Tag the merge commit

The lead shows the owner the counts and the changelog's section, and creates the tag. One tag ruleset
lets only a repository administrator create a `v*` tag, and another keeps every `v*` tag from being
moved or deleted, by anyone. Before tagging, check:

- In a checkout of the merge commit, with the version the tag will name,
  `python3 scripts/changelog.py check --no-fragments --version X.Y.Z` passes. Then the tag,
  `Cargo.toml`, the newest section of `CHANGELOG.md` and the two clone lines agree, and no
  fragment is left.
- The comment with the counts is on the release pull request, and `CI OK` is green on the commit.

Then tag the merge commit with an annotated tag and push the tag:

```bash
git tag -a vX.Y.Z <merge commit> -m "vX.Y.Z: <milestone name>" -m "<the highlights>" -m "<the counts>"
git push origin vX.Y.Z
```

The message of `v0.1` has that shape: the name, the highlights and the test counts. A wrong tag cannot
be put right by moving it. That needs the owner to switch the ruleset off and on again, which the
ruleset's history records.

## 5. Bring `main` back into `development`

The release merge left a commit on `main` that `development` lacks, and `main` takes a pull request
only from a head that is up to date with it, so the next release pull request could not merge. Bring
`main` back right after the release merges; it need not wait for the tag.

A pull request from `main` cannot do it: `development` takes only a head that is up to date with it,
and updating that head would push to `main`, which is protected. Instead:

1. Cut `ci/bring-main-into-development` from `development`, in a worktree of its own:
   `git fetch origin && git worktree add -b ci/bring-main-into-development <path> origin/development`.
2. `git merge --no-ff origin/main -m "Merge main (vX.Y.Z) into development"`. It merges cleanly, since
   `development` already holds everything on `main` but the merge commit.
3. Run the gate's hygiene part (`bash .agents/gate.sh hygiene`), push, and open a pull request into
   `development` titled `ci: bring main back into development`.
4. The lead merges it with the **merge-commit** method:
   `gh pr merge <number> --merge --match-head-commit <head commit>`. It is the one pull request into
   `development` that is not squashed: a squash copies the change, here none, and leaves `main`'s
   commit outside `development`'s history, so the next release would still be blocked.
5. Check that `git fetch origin && git merge-base --is-ancestor origin/main origin/development`
   succeeds.

If `development` moves before the sync merges, bring the branch up to date only by merging
`development` into it (`git merge origin/development`), never by a rebase or a squash: either would
leave `main`'s commit out of the branch.

## 6. Publish the guide

Once the tag is pushed, publish the user guide from `main`, so that the public copy says what the
release does: `gh workflow run guide-pages.yml --ref main`. The site is
<https://jscott3201.github.io/kelva-bms/>. Open it, follow a link and try the search.

The lead starts it. The workflow refuses a commit of `main` that no release tag names, and a repository
that is not named `kelva-bms` ([`scripts/guide-source.sh`](../scripts/guide-source.sh)).

A run that fails leaves the pages that are live. Start a new one with the same command, and never run a `deploy`
job again by itself, whether it failed or not: it publishes the pages that its own run built, which may be older
than the live ones.

The settings behind it: in Settings, Pages, Source is "GitHub Actions", and the environment `github-pages` lets
only `main` deploy. GitHub does not redirect a Pages site when a repository is renamed.

## A patch of v0.5.3

An installed node stays on v0.5.3 until v0.12, and `development` soon holds parts of v0.6: the way to command
equipment, and another layout of the store. So a fix for it comes from a branch of its own (design lead,
2026-12-24). The scripts and workflows do not know such a branch yet: AIO-1168 builds that, tries it and writes
the steps here, before v0.5.3 is tagged.

- **The branch** is `release/0.5`, cut from the tag of v0.5.3 when the first fix is due. This one branch has the
  protection of `main`, which only the owner can set, and `CI OK` on every pull request into it.
- **A fix goes to `development` first** and is then taken over, so that none is forgotten. Where the code there has
  changed, the branch gets a fix of its own, and its pull request says so.
- **It takes fixes only:** no new feature, no change of the store's layout, and no advance of the engine or the library
  unless the fix is there.
- **The tag** is on the branch, on a commit whose `CI OK` and ARM64 run are green. A patch does not go through `main`,
  and its section of the changelog comes to `development` by a pull request of its own.

## Candidates

Stop and ask the owner before the first `-rc`. How a candidate is prepared, and how a release's
section takes in the sections of its candidates, is not settled (AIO-1014). The design note says
which releases have candidates ("Channels and the release index"). For v0.12 the release must equal the
candidate that passed its run but for version and changelog. So from the first candidate it is taken from a
branch of its own, not from `development` as it stands
(`performance-budget.md`, "The run of the first release"). The steps for
that join this document with the same issue. The script already takes the form `X.Y.Z-rc.N`, orders a candidate before its release and `rc.10` after `rc.9`.

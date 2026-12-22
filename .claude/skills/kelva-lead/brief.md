# Brief: <n> in the AIO team, <the promise in one line>

Specialist: `kelva-<lane>`. Read `_brief/COMMON.md` and the sections of `_brief/LESSONS.md` for your
lane first, at the paths the lead gives. Follow the `kelva-pickup` skill.

- **Issue:** <n> in the AIO team, "<title>". Its text is below, and it is the contract.
- **Branch:** `<area>/<what-it-does>`, from `origin/development` at <commit>.
- **Note:** `docs/design/<note>.md`, "<section>".
- **Stage 1 ends with a report.** Build, prove, commit, report and stop. Do not push. The pull request
  opens in stage 2, after the review.

## Facts checked by the lead at <commit>

- `<path>:<line>`: <what is there>.

## The issue

<The text word for word, then every comment that decides something, with its author and date.>

## Decided where the issue is silent

- <The call, and why.>

## Acceptance

- <Each check of the issue, as a test or a command.>
- The cases of `kelva-safety-tests` that apply: <list>.

## Do not touch

- <The issue's list, and the files another stream is changing now.>

## Stop and report if

- <The premise that would change the work.>
- Any fact above is false at your base commit.

## Stage 2: the pull request

Title `type(scope): <what it does>`. A changelog fragment under <section>, or none because <reason>.
Guide page: <path>, or none.

# Specialist workstreams

Kelva is built by up to three Claude Code sessions at a time on one machine. Each session runs as a
**specialist**: an agent definition that names its part of the stack, the paths it owns and what
it must read, plus the shared skills and the path rules for the crates it touches. This page is the
plan for those sessions: the roster, what each kit holds, which specialists run in each milestone,
how a session starts and the rules that keep three of them from colliding.

Nothing here changes the process in [`AGENTS.md`](../../AGENTS.md): every specialist works from one
Ready issue, on its own branch, proves it with the gate and opens one pull request.

## The roster

Eight implementation specialists and one reviewer. A specialist is a kind of session, not a fixed
slot: two sessions of the same kind may run at once when their issues touch different crates.

| Agent | Owns | Linear project (Area labels) | Reads upstream | Open issues |
| --- | --- | --- | --- | --- |
| `kelva-field` | `crates/kelva-drivers`, simulated devices | Kelva drivers, bench issues labelled `drivers` | rusty-bacnet, rusty-haystack, rusty-modbus | about 30 |
| `kelva-command` | `crates/kelva-points` | Points and commands (`command`) | rusty-bacnet `bacnet-ops` write calls | about 31 |
| `kelva-control` | `crates/kelva-runtime`, `crates/kelva-faults`, `ENGINE_PIN` | Runtime and sequences, `fdd` issues, bench plant issues | engine, library, ontology | about 32 |
| `kelva-model` | `crates/kelva-model` | Site model (`model`) | ontology, engine `oce-bind`, library point dictionaries | about 19 |
| `kelva-services` | `crates/kelva-alarms`, `crates/kelva-history`, `crates/kelva-schedules` | Site services (`services`) | rusty-bacnet trend logs and schedules | about 51 |
| `kelva-api` | `crates/kelva-api` | API and agents (`api`, `ai`) | rmcp | about 27 |
| `kelva-web` | `web/` | Web workspace (`ui`) | none | about 38 |
| `kelva-platform` | `crates/kelva-base`, `crates/kelva-node`, `.github/`, `.agents/`, `scripts/`, root manifests | Node platform (`host`, `config`) | none | about 35 |
| `kelva-reviewer` | nothing: reads only | none | none | none |

Issue counts are the open build issues on 2026-12-19, sorted by project and label. They show where
the weight is (site services and the web workspace), not a commitment.

## What a kit is made of

Everything lives in the repository, so every clone and every worktree gets the same kits.

| Piece | Where | What it does |
| --- | --- | --- |
| Agent definitions | [`.claude/agents/`](../../.claude/agents/) | One file per specialist: its scope, the paths it owns, what it reads first, what it must never do. Starting a session with `claude --agent <name>` makes that file the session's system prompt; `AGENTS.md` still loads. |
| Skills | [`.claude/skills/`](../../.claude/skills/) | Procedures every specialist shares: `kelva-pickup` (issue to merged pull request), `kelva-gate` (which part to run, what to paste), `kelva-safety-tests` (the edge cases every change owes), `kelva-review` (an independent review in a fresh context), `kelva-upstream-ask` (what to do when the work needs another repository). |
| Path rules | [`.claude/rules/`](../../.claude/rules/) | The invariants of each crate, from its accepted design note. A rule loads when any session reads or edits a file under its paths, so a session that is not a specialist gets it too. |
| Design notes | [`docs/design/`](../design/README.md) | The accepted notes, the source the path rules summarise. Each agent's "Read first" names its notes. |
| Settings | [`.claude/settings.json`](../../.claude/settings.json) | Shared guards: no force pushes, no pushes to `development` or `main`, a prompt before editing `ENGINE_PIN`, a workflow or `deny.toml`. |
| Tools | the agent's `mcpServers` | `kelva-field` gets the `bacnet` tool's MCP server in passive mode (decode only, nothing sent). Live reads against the bench wait for the simulated device (AIO-74) and a bench profile that Justin authorizes once with `bacnet mcp authorize`. |

Agent memory is per user (`memory: user`), so what a specialist learns survives the worktree it
was learned in and stays out of the repository.

## Which specialists run when

Three slots, filled by milestone from the open issue counts. A slot switches specialist when its
lane runs dry; the lead keeps the queue.

| Milestone | Slot 1 | Slot 2 | Slot 3 | Where the weight is |
| --- | --- | --- | --- | --- |
| v0.1 Thin slice | `kelva-field`: AIO-74, then AIO-68 | `kelva-platform` AIO-109, then `kelva-command` AIO-67, AIO-71 | `kelva-control`: AIO-75, AIO-69, AIO-70 | ends with `kelva-api` AIO-72 and `kelva-platform` AIO-73 |
| v0.2 Watch | `kelva-field`, then `kelva-control` | `kelva-services` | `kelva-api`, then `kelva-web` | services 16, platform 15, web 14, field 13, control 11, API 10 |
| v0.3 Command | `kelva-command` | `kelva-services` | `kelva-web` | command 17, services 16, web 13, model 7 |
| v0.4 Sequences | `kelva-control` | `kelva-model` | `kelva-web` | control 13, web 7, model 6, services 5 |
| v0.5 Agents | `kelva-api` | `kelva-command` | `kelva-web` | API 6, command 3, web 2 |
| v0.6 First release | `kelva-platform` | `kelva-services` | `kelva-field` | platform 9, services 6, field 3 |

`kelva-platform` issues are spread through every milestone. They go to whichever slot frees first,
because platform work touches the files every other slot shares.

## Starting a slot

From the main checkout, one terminal per slot:

```bash
claude --agent kelva-field --worktree field
```

`--worktree` gives the session its own checkout under `.claude/worktrees/field`, and Claude Code
refuses its edits to the main checkout. The first message is the issue brief from the lead, or
`AIO-n` when the session can read Linear. The `kelva-pickup` skill takes it from there: it checks
the issue is Ready and in the specialist's lane, creates the branch `<area>/<what-it-does>` from
`origin/development` inside the worktree, and works to a merged pull request.

To run a one-off task without a specialist, start a plain session. The path rules still load for
the crates it touches.

## Rules for running three at once

1. **One issue per slot, one branch per issue, one worktree per slot.** A slot that finishes
   removes nothing by hand: it switches its worktree to the next issue's branch.
2. **Stay in your paths.** A slot edits only the paths its agent owns. Shared files:

   | File | Who changes it |
   | --- | --- |
   | `Cargo.toml` (root), `Cargo.lock` | Any slot may add a dependency its crate needs, in the pull request that uses it. On a lock conflict, take `development`'s lock and let cargo add yours again. |
   | `deny.toml`, `rust-toolchain.toml`, `.github/`, `.agents/`, `scripts/` | `kelva-platform` only, under an issue that says so. |
   | `ENGINE_PIN` | `kelva-control` only, under an issue that says so. |
   | `guide/src/content/docs/` | Any slot, for the pages of the feature its pull request delivers (the Guide rule in `AGENTS.md`). The guide's build, theme and config: `kelva-web`. |
   | The prefix register in `crates/kelva-base` | The slot whose issue introduces an entity kind adds that kind's row. The rest of the crate: `kelva-platform`, or the lane whose issue names it. |
   | A type in another lane's crate | That lane. Stop and tell the lead, unless the issue names the change. |
   | `docs/design/` | The specialist writing a design note for its own issue. |

3. **Contracts go first.** When two slots need the same type, the specialist that owns the lower
   crate lands it first and the other issue is blocked by it. Dependencies point downward
   (`AGENTS.md`, Layout), so the lower crate is never waiting on the upper one.
4. **Merge one at a time.** After a merge, the other slots update their branch from `development`
   and wait for `CI OK` on the new head; a conflict-free update needs no local re-run.
5. **Mind the machine.** Each worktree has its own `target/`, a few gigabytes each. While working,
   build and test one crate (`cargo nextest run -p <crate>`); the whole gate runs once, before the
   pull request. A shared compiler cache (`RUSTC_WRAPPER=sccache`) and a job cap
   (`CARGO_BUILD_JOBS`) keep three builds from starving each other. `cargo clean` at a merge
   boundary, never while a build runs in that worktree.

## The lead

Two roles share the lead, and Justin carries messages between them:

- **The design project** (the Kelva project in Claude) owns design and planning. It keeps the design
  notes and is the only writer of Linear: it shapes issues to Ready, moves them and records
  decisions.
- **The implementation lead** (a Claude Code session in the main checkout) runs the build. It picks
  the next Ready issue for a free slot, writes the brief (the issue text, its blockers, the design
  note to read and anything decided since), prepares upstream asks, and says whose turn it is to
  merge; the specialist does the merge. It brings decisions to Justin one at a time, each with a
  recommendation. It reads Linear and never writes it: status, questions and needed issue changes
  go in a short note for Justin to pass on.

Specialists may read Linear and never write it.

## Review and merge

Before a pull request opens, the specialist runs `/kelva-review`. It forks `kelva-reviewer` with a
fresh context and the diff, not the specialist's account of it, and reports findings with the
missing tests. The specialist fixes them or answers each in the pull request body.

Merging follows `AGENTS.md`: `CI OK` reported green on an up-to-date branch, and the reviewer's
findings handled. That holds for the write path too (the claim ledger in `kelva-points`, a driver's
write half, output delivery in `kelva-runtime`): no pull request waits for a person's review (owner
decision, 2026-12-19). The reviewer and the safety tests are therefore the last check before a
change reaches equipment code; treat their findings on those paths as blocking.

## Other repositories

Engine, library and ontology have their own lead sessions and guides; a session working there
counts toward the three slots, and a Kelva specialist does not edit those repositories. What Kelva
needs from them, or from the protocol stacks, goes through `kelva-upstream-ask`. Justin owns the
protocol stacks, and Kelva work may change them, but only under an issue in that repository and by
that repository's own process.

## Not set up yet

- Live bench tools: the bench profile for the `bacnet` MCP server (after AIO-74), and visual checks
  of the web workspace in a browser.
- Hooks: the guards are permission rules today. A hook that enforces each agent's paths can follow
  once the slots have run for a milestone and show where they stray.

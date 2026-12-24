---
name: kelva-gate
description: "Run the Kelva gate the right way for the change at hand and capture its real output for the pull request. Use before opening or updating a pull request, and when CI is red."
---

# Running the gate

`.agents/gate.sh` is the single source of the build, lint and test commands, and every one that CI
runs is a part of it. Never copy its commands into a document or a pull request as a list: run it and
paste what it printed.

## Which part

| You changed | Run before the pull request |
| --- | --- |
| Rust crates | `bash .agents/gate.sh` (every part; the web part is quick when `web/` is untouched) |
| Only `web/` | `bash .agents/gate.sh` too: the hygiene part checks the fragments |
| `ENGINE_PIN`, a `Cargo.toml` or `Cargo.lock` | `bash .agents/gate.sh`: hygiene alone does not compare the engine pin with the library's |
| `.agents/`, `.github/` or `scripts/` | `bash .agents/gate.sh`: CI runs every lane for them too |
| Only docs, `.claude/` or `changelog.d/` | `bash .agents/gate.sh hygiene` |

Parts can be run alone while you work: `hygiene`, `rust` (or its halves `lint` and `test`),
`clocks` (the end of `lint`, which the ARM64 run has too), `web`. `coverage <crate>...` is a part of its
own, not among the ones a whole run takes: it measures what the tests reach and is no check. `pages` checks
and builds the user guide as it is published; the `web` part covers the same links. CI skips the lanes a change cannot affect; `docs/testing.md`
says how, and how tests stay fast.

## Rules

- Run it first-hand on the last commit you wrote, a merge whose conflict you resolved included. A fix
  round runs it again. An update from `development` without a conflict needs no local run: `CI OK` on
  the new head covers it.
- Paste the **tail of the real output** in the pull request: the last lines of each part and the
  closing `Gate OK (...)` line. A summary of a gate is a claim about a gate. Leave out nextest's run
  ID line, which has the shape of a UUID.
- A red gate is fixed at its cause. Never add `|| true`, skip a test, mark one ignored, loosen a
  lint or widen `deny.toml` to get green.
- A green local run is not a green CI: the merge still waits for `CI OK` to report on the head.
- Up to three specialists share one machine. Run the whole gate at the end of a stage, not after every
  edit.

---
paths:
  - "bench/**"
---

# The simulation bench

Source: `simulation-bench.md` (AIO-212, with the gate plant's physics and the v0.5.2 fault set),
`performance-budget.md` (AIO-393), `building-simulator.md` (AIO-1137) and `haxall-bench.md` (the
Haystack lane). If a rule here disagrees with the note, the note wins, within the limit that
`AGENTS.md` sets: tell the lead so this file is corrected.

- The bench is for tests only. A node crate names a bench crate under `[dev-dependencies]` and
  nowhere else (`scripts/check-bench-containment.py`).
- The gate plant computes its balances from actual positions and boundary temperatures, and each
  controller's loops act on sensor readings. It never serves a value its balances did not compute,
  never reads node state, and never holds a threshold from a fault rule.
- Same seed and inputs, same bytes: no wall clock, no unseeded randomness, on x86-64 and Arm alike.
  The plant uses addition, subtraction, multiplication and division only. Its crate is `no_std` without a
  dependency, so a maths function, a square root or a read of a clock does not compile there. `min`, `max`,
  `clamp` and the `algebraic_` operations do compile and are not used: a limit is a comparison, and a test
  holds both. It also refuses code from outside `src/` and code of one kind of build. The determinism tests
  compare with three digests kept in the repository: one of the physics, one of the loops, and one of all points
  with the plant's defaults. The third is the plant's version in a case file. It moves with each default, and a
  case file that is kept here gets the new one in the same pull request.
- A fault comes from a fault script that names faults and simulated times, never a rule or an expected
  result. On the gate plant it is applied through the override inputs, a sensor's too. A reading
  that drops out is missing in the plant as well; only a wholly silent device is the
  adapter's. On the fidelity plant a sensor fault is the adapter's.
- The plant steps with the clock whatever its devices do. A device that comes back serves the current step.
- What a run must open lives in the reviewed expected-results file, with the least share of
  frames each quiet rule must have evaluated with its gate open. A run that misses a case, opens
  an extra one, meets an unlisted refusal or has a quiet rule that evaluated too few frames is a
  finding: report it, never edit the file to pass. The file changes only in the pull request that
  changes the cause (a pin, a gate, the plant), with the reason in its description.
- A fault-free day that is poorly controlled is a plant defect, fixed in the plant.
- The fidelity plant is BOPTEST's ready built FMU, pinned by digest, on x86-64 Linux only. A sensor
  fault does not reach the control inside it: such a run and its fault-free twin drive the model with
  the bench's own loops, and a relinquished slot falls back to those. A fault that the plant cannot
  apply is refused, never skipped. A receipt injects no fault and keeps the model's own control as its
  baseline; a point that the adapter derives, such as the supply fan status, is named in it.
- The operator's day is one scripted person on the simulated building, through the workspace alone. The
  closing tests of v0.5.3, v0.6, v0.8.1, v0.9, v0.11, v0.11.3 and v0.12 play and extend one script, from
  v0.11.3 with the assistant off and on; no other release's does. A moment without a screen, or a planted
  problem that was not found, fails; more steps for a moment than the release before is explained, not
  hidden. It never claims minutes (AIO-1162).
- A closed-loop receipt compares a program revision with the plant's baseline control over the
  same windows, never across different windows, and records the content id, engine version, plant
  source hash and bench binding. Comfort, ventilation and logic that never acted are reported
  beside energy, never left out (sequence deployment note, "Closed-loop bench evidence").
- A receipt is written by one command an integrator can run for a site's own program (AIO-501).
  A program with a point the plant does not model is refused before the run with a typed error
  that names the point; it never gets a partial receipt.

## Budget runs

- Three hardware classes (edge, industrial PC, server), each with a design load and a budget table
  in the note. The edge class binds: a box with 8 GB of memory and 64 GB of eMMC or SSD must carry
  5,000 points, 100 devices, 2,000 fault rules and 200 sequences inside 1 GB resident memory and
  1 GB of logical writes a day.
- The tags of v0.6.1, v0.8.1, v0.10, v0.11 and v0.12 need a recorded run that meets the rows due by then. Elsewhere the
  tests of the row's own issue show a row that falls due. A failed row is a
  finding: never loosen a budget to pass. A budget changes only by an owner decision with the run
  attached.
- The edge stand-in is an arm64 cloud virtual machine with 4 vCPU and 8 GB (owner, 2026-12-22), and a
  container held to 4 cores and 8 GB for repeats. Memory, bytes written and behaviour under load carry
  over. Startup, the daily seal, processor load, read times, the write lock, the command, stop switch and
  alarm latencies, frame lateness, accepted frame to write and the update time are met there for the tag, marked "stand-in",
  and stay open until the edge reference box shows them, which no longer holds the v0.12 tag (owner,
  2026-12-23). Resident memory is read again on the
  box (16 KB pages). Flash wear, real power cuts, the hardware watchdog and heat have no stand-in figure. The box boots from eMMC or an SSD, never a microSD card. 4 GB is recorded
  once by the boundary search and is never a gate.
- Resident memory is the process RSS; logical writes are the bytes the node's writers hand to
  files, as the resource meter counts them (AIO-394). Read the kernel's per-process bytes beside it.
- Count bytes written per writer (hot store, snapshots, node store, logs), not only bytes per
  sample, and check a soak run against the class's budget file in the repository
  (`bench/budgets/<class>.json`, AIO-396). A run names the release it is for, and the file says from which release each row
  is due, how many hours a run needs for it (24 for what is read over the run, 30 and a whole sealed UTC day for the two seal
  rows), and whether a stand-in shows it only as such. A due row that was not measured is red, also when the run was too
  short; a row that is not due is listed as such and never counts as green. A run below the design load that the note
  asks for at its release never passes. The load is judged outside the disturbances that the run's plan names. The plan is
  fixed before the run, and at least half of the run has to lie outside them. The hour before "steady" memory begins again at
  each start of the node; peak memory is read through everything, a forced overload included. GB is 10^9 bytes, and the upper end of a range is the limit.
- v0.12 is tagged after a simulated year and after 30 days of the packaged node in real time on an arm64
  and an x86-64 virtual machine beside the building simulator, which runs on a machine of its own, with the scenarios of the note's
  table run in that time. The year passes on the first candidate's commit before the stored formats freeze.
  Both machines run the same candidate, and a fix to the node starts both, and the year, again, unless the
  owner accepts less for that fix.
  No real building is part of the plan, and the release notes say so and name the open rows.

## The building simulator

- `kelva-simulator` is in `bench/crates` under the same containment rule. It reads the node's sealed
  history layout with the reader of `kelva-history`; a new type of device is an entry in the site file.
- It binds to loopback unless the site file names an address and the command has `--on-network`. It never
  starts a conversation, and never changes the network of its host.
- On a replayed device a commandable point holds the recording at priority 16, a higher write wins until
  it is relinquished, and nothing else reacts. A control loop, a sequence or the effect of a command is
  judged on a modelled device only; the scenario runner refuses a replayed one.
- A gap or a bad sample in a recording is served with the fault flag, never as a good value. The one
  exception is a source that says `gaps: "hold"`: a gap then keeps the last value without the flag.
- No recorded history of others is in the repository. The list of data sets names the licence, the credit and
  the digest of each file.
- A test build may take identifiers from a source that follows the run's seed, so that two runs end with the
  same digests. A release build has only the system's: the seeded source is behind a test-only feature that
  the gate refuses there. Keys never come from it.

## The Haystack lane

- Haxall is a test tool, never a dependency: not in `Cargo.toml`, `deny.toml`, the node binary or
  the guide's install steps. Kelva does not publish a Haxall image, and the seed data is Kelva's
  own, generated in `bench/crates` from the bench fixture.
- The Haxall container image is built only from the release ZIP named in `HAXALL_PIN`, checked
  by SHA-256, on a JRE pinned by digest; never from Haxall's own Dockerfile. A hash that differs
  from the pin fails the run closed.
- Every run makes a fresh database with generated credentials and signs in with SCRAM; no
  `-noAuth`. Loopback or a job-local network only.
- Haxall runs on wall time, so it is the nightly oracle, not the per-pull-request double; the Rust
  replay double in `bench/crates` serves the pull requests, with the fault logic in process on the
  injected clock. Recordings are redacted by construction (a test holds that none contains a
  credential or token) and compared on shape after normalising times, watch ids and tokens.

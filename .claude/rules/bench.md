---
paths:
  - "bench/**"
---

# The simulation bench

Source: [`docs/design/simulation-bench.md`](../../docs/design/simulation-bench.md) (AIO-212, with
the gate plant's physics and the v0.2 fault set),
[`haxall-bench.md`](../../docs/design/haxall-bench.md) (the Haystack lane). If a rule here disagrees with the note, the note
wins: tell the lead so this file is corrected.

- The bench is for tests only. A node crate names a bench crate under `[dev-dependencies]` and
  nowhere else (`scripts/check-bench-containment.py`).
- The gate plant computes its balances from actual positions and boundary temperatures, and each
  controller's loops act on sensor readings. It never serves a value its balances did not compute,
  never reads node state, and never holds a threshold from a fault rule.
- Same seed and inputs, same bytes: no wall clock, no unseeded randomness, on x86-64 and Arm alike.
  The plant uses addition, subtraction, multiplication, division and square root only, or one
  pinned pure Rust maths library for `exp`, `sin`, `powf` and the like, never the system's. The
  determinism test compares with a digest kept in the repository.
- A fault is applied only through the plant's override inputs, from a fault script that names
  faults and simulated times, never a rule or an expected result.
- What a run must open lives in the reviewed expected-results file, with the least share of
  frames each quiet rule must have evaluated with its gate open. A run that misses a case, opens
  an extra one, meets an unlisted refusal or has a quiet rule that evaluated too few frames is a
  finding: report it, never edit the file to pass. The file changes only in the pull request that
  changes the cause (a pin, a gate, the plant), with the reason in its description.
- A fault-free day that is poorly controlled is a plant defect, fixed in the plant.
- A closed-loop receipt compares a program revision with the plant's baseline control over the
  same windows, never across different windows, and records the content id, engine version, plant
  source hash and bench binding. Comfort, ventilation and logic that never acted are reported
  beside energy, never left out (sequence deployment note, "Closed-loop bench evidence").
- A receipt is written by one command an integrator can run for a site's own program (AIO-501).
  A program with a point the plant does not model is refused before the run with a typed error
  that names the point; it never gets a partial receipt.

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

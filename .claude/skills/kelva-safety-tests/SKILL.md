---
name: kelva-safety-tests
description: "The edge cases every Kelva change must test, because the node commands physical equipment. Use while writing tests for any change, and when reviewing one."
---

# Tests a Kelva change owes

A wrong result moves real equipment, so thin coverage blocks a merge. For what your change adds,
write a test for each case below that can happen to it, and say in the pull request which ones do
not apply.

## The cases

- **Bad input.** Malformed, truncated, oversized, out of range, wrong unit, NaN and infinities,
  empty, duplicate, unknown enum values. Expect a typed refusal, never a panic, and bounded memory
  and time.
- **Stale and missing values.** Never read, stale after its limit, bad, down, disabled. The
  quality must travel with the value; nothing substitutes a value unless a binding names it.
- **Device flags.** Fault holds an input by default, out of service passes with a mark, overridden
  and in alarm pass and are recorded. No flag changes the quality. Try every combination.
- **Loss of a device.** Timeout, refusal, slow responses, a device that goes and comes back, a
  device replaced by another with the same address.
- **Restart.** A crash between recording an intent and acting on it; boot with claims, cases or
  schedules in flight; a snapshot older than its limit.
- **Time.** Never a real sleep. Code reads the node's clock: step a `SimulatedClock`, and Tokio's paused
  clock by the same amount where the code also waits. A case that is stepped is written as rows with
  `kelva_base::cases`. Whatever stores a monotonic time is tested across a restart of the program and
  one of the machine, in rows `restart()` and `power_returns()`: the stored time means something after
  the first and nothing after the second. Rows do not reach the command path, so its tests do both by
  hand, with the same `BootId` and then with another. Monotonic time for ages and periods, UTC for
  records; daylight saving transitions, leap days and a clock that jumps. From AIO-405 on, also lost
  time: the wall clock goes forward an hour and the monotonic clock does not, once with a trusted clock
  on both sides (leases get shorter) and once without (they do not).
- **Concurrency.** No lock held across an await; cancellation of a task midway; two writers to the
  same point.
- **Limits.** The first value past every cap and page size; a full disk or queue.

## How

- Name each test for the property or scenario (`release_leaves_a_foreign_slot_alone`), never the
  function under test and never with a number.
- Invariants get property tests where a rule must hold for every input; decided cases get table
  tests that cite the decision.
- Formats and generated files get golden tests compared byte for byte.
- A failing test is a finding. Never edit an expectation, a tolerance or a vector to make it pass. One
  that fails once in many runs is a finding too: find out why, and never repeat it until it happens to pass.
- A new or changed test runs again and again under load on Linux before you report when it waits in real time, or
  when the node, store or device in it has threads, sockets or files of its own, also if the test's clock stands
  still: `bash .agents/gate.sh repeat '<filter>'`, 200 runs. Where 10 minutes are over first, the report says how
  many runs it was. A filter for the whole module is better than one for the single test, because nextest runs one
  test only once in each round (`docs/testing.md`, "Tests again and again under load").

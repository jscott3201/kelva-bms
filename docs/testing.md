# Testing and CI

How tests are run, laid out and kept fast in this repository. The commands live in
[`.agents/gate.sh`](../.agents/gate.sh); this page explains the choices behind them and does not
repeat them. What a change must test is in the `kelva-safety-tests` skill
(`.claude/skills/kelva-safety-tests/SKILL.md`).

## Runners

- **cargo-nextest** runs every unit and integration test. Each test runs in its own process, so a
  panic, a leaked thread or a global set by one test cannot leak into another. Its configuration
  is [`.config/nextest.toml`](../.config/nextest.toml).
- **Doctests** run under cargo's own test runner, because nextest cannot run them. Edition 2024
  compiles a crate's doctests together, so they stay cheap.
- **Vitest** runs the web workspace's tests.

## nextest profiles

| Profile | Used by | Behaviour |
| --- | --- | --- |
| `default` | you, while working | Stops at the first failure; names a test that runs past 30 seconds. |
| `ci` | the gate | Runs everything and reports every failure; no retries; a test still running after two minutes is stopped and fails; a test that leaves a process or handle behind fails; failures are repeated at the end of the log. Writes a report, from which the gate judges the time of each test ("How long a test may take" below). |
| `repeat` | the gate's part `repeat` | Judges a test as `ci` does. Shows only the failures, and writes a report that the part reads ("Tests again and again under load" below). |

No profile retries a failed test. A test that passes on a second try is a defect to fix, not to
hide: timing, ordering or a shared resource is wrong. No profile says how many tests run at once either: the gate
does ("Keeping tests fast and independent" below), and nextest alone runs one for each core.

## Build profiles

- **Tests run in the dev profile**, in the gate, locally and on ARM64. An integer overflow panics
  there, and so does a failed `debug_assert!`.
- **The release profile is the build a site runs.** It keeps overflow checks on
  ([`Cargo.toml`](../Cargo.toml), `[profile.release]`), so an overflow that fails a test also
  panics in the field instead of wrapping into a wrong value. It unwinds on a panic, which the
  supervisor needs to contain a fault, and it leaves debug assertions off: the engine and the
  other dependencies chose what each of their debug-only checks does in a release build.
- **The gate's lint part builds the node and the `kelva` tool in the release profile** with
  warnings denied, so a compile error or warning that only the release profile shows fails the
  pull request, not the packaging. A dependency's warning cannot fail it: cargo caps the lints of
  every dependency outside the workspace. Each binary is built on its own, as it ships: built
  together, cargo would unify their features and build the tool with the node store. No test runs
  in release codegen.
- **Hygiene keeps the overflow checks on.** It refuses a root manifest whose release profile does
  not turn them on, or that turns them off for any package or for build scripts and procedural
  macros, whose output is shipped code. It refuses `panic = "abort"` in every profile as well. Cargo's
  configuration, its environment variables and `RUSTFLAGS` can ask for the same, and there the node
  itself does not compile.

## Keeping tests fast and independent

- **Time.** Use Tokio's paused clock and advance it; never sleep for real. A timing test should
  run in milliseconds. A case that turns on time, such as a stale value, a lease that ends, a delay
  or a restart, is written as rows with `kelva_base::cases`, which steps the clock and names the row
  that fails. A row does not reach code that waits on Tokio's timers or runs as a task of its own,
  such as the command path: a test of that steps both clocks, as below. Code that reads the time
  takes the node's clock (`kelva_base::clock`): give
  it a `SimulatedClock` and step that. The type needs `kelva-base`'s feature `simulated-clock`,
  enabled in `[dev-dependencies]` only, so that neither binary can ship a steppable clock ("Clock
  reads" below). The two clocks do not follow each other, so a test of code that also waits on Tokio
  steps both by the same amount. `LockstepClock` of `bench/crates/kelva-bench-clock` does that in one
  step of whole milliseconds for the bench. It also keeps Tokio from moving its paused clock by itself
  when every task waits, so there a wait ends only when somebody steps.
- **Parts that fail.** What the node does when a part of it panics or hangs is tested on the part itself:
  whoever holds its `Pulse` puts a `Fault` in (`kelva_base::supervision::faults`), and the part takes it
  where it marks its heartbeat next. It goes on when the test lets go, and at the end of the test. The type
  needs the feature `fault-injection`, in `[dev-dependencies]` only as well.
  What a panic carries can panic again when it is dropped. That the process goes on when a thread dies of such a
  panic is tested with `die_again` (`kelva_base::supervision::dying`), under the same feature.
  A test of a whole node has no `Pulse`. It names the part by its code in the journal (`put_into` there), and
  the next mark of that part takes the fault, also when the part was started again meanwhile. There can be several at once.
  The list of them is one for the process, so two tests of one process that name the same part get in each other's way.
  A node that a test runs as a process of its own gets its faults by the environment, by the same names
  (`FROM_OUTSIDE` there).
  A disk that holds up a service, or a commit of it that hangs, is put into the store with the same feature
  (`kelva_base::store::faults`).
- **A node that is killed.** After the `crash` of a test kit the node sends nothing more: the cable of `kelva-points` lets
  nothing through, also no write that waited in it, and the other two kits wait until the driver has ended. All three then
  wait until every writer, the store's own connection and the thread of the checkpoint have let go of the store, and then
  until every reader of it is closed, also one that reads nothing now. So no test starts the next node, or looks at the
  files, beside one that still closes. A reader that began to open before the store did, or after the store began to close,
  is not counted. The wait is `Closing` (`kelva_base::store::faults`). It takes real time and leaves a paused clock alone.
  The driver and the store have 10 s together. After that the test is red and says what still runs: a part of the node goes
  on, or the test itself has a handle of the node or a reader of its store, which it lets go of before the kill. A node of
  `kelva-node`'s tests that has ended its process by itself is let go of with `Exits::let_go` first.
- **How long a test may take.** At most 60 s on CI, on x86_64 and on ARM64. A test that takes longer is cut in two;
  neither this figure nor the limit of nextest ("nextest profiles" above) is raised for it.
  The gate's part `test` names each test that took longer, the longest first
  ([`scripts/slow-tests.py`](../scripts/slow-tests.py)). One makes the daily run and the daily ARM64 run red ("Daily run"
  below). For a pull request, a push and a run by hand it is a warning beside the run, because the machine may have been
  slow. In all of them the run's summary has every name. On your machine it is a line at the end of the part. When
  nextest ran the tests and its report is missing or broken, the run is red, whatever started it. Doctests are not in the
  report, so nothing judges their time, and the parts `coverage` and `repeat` judge none.
  Run `test` one at a time in a checkout, and not beside `coverage`: it deletes the report before its run, and both write
  it to the same place. Of two at once the first can end red with "the report of nextest is missing", and one beside
  `coverage` can be judged by the slower times of that run.
  What costs time in a test of a whole node on the simulated clock is the frames of its rules, up to a second each,
  because a scan thread looks at the clock once a second. So count the frames that a story needs before it is written.
  On 27 December 2026 the longest part of the story below took 32.2 s on ARM64 and 34.3 s on x86_64, and the one with
  the real binary (`three_starts.rs`) 15.3 s and 13.1 s.
- **The story of the core.** `crates/kelva-node/tests/end_to_end/core_story.rs` walks what the core claims through a whole
  node, and compares the whole journal with the text in the test. A release that adds to these claims adds a part to it, or a
  test on the same harness, and no harness of its own. Each part ends with the store read from outside
  (`outside_checker.rs`). That runs SQLite's own check of the file on a connection that may write and is held by
  `query_only`: on one that can only read, the check passes over a row that breaks a `CHECK`.
- **Three tests at once for each core.** Most tests wait: for a frame, a poll or a limit in time. So the gate's parts
  `test` and `coverage` run three at once for each core that they may use
  ([`scripts/tests_at_once.py`](../scripts/tests_at_once.py)), and print the number before nextest starts.
  `NEXTEST_TEST_THREADS=4 bash .agents/gate.sh test` sets another one. The cores are those that the process may run on,
  its affinity, so under `taskset` only the ones that it leaves count. A quota of CPU time, as a container can have, is
  not seen: whoever runs the gate under one sets `NEXTEST_TEST_THREADS`. **A new test has to bear it:** it shares its
  core with two others, so it waits for an effect and never counts on how soon something happens, and a limit in real
  time leaves room for that. One that cannot, such as a test that measures, runs alone by an override of its own in
  [`.config/nextest.toml`](../.config/nextest.toml), which says how.
- **Ports.** Bind port 0 and read the port back. A test whose subject is a well-known port
  (BACnet/IP 47808, Modbus 502) puts `fixed_port` in its name. nextest then runs it in the `fixed-resource` group, with
  no other test beside it, so two such tests never race for the port.
- **Files.** Write under a fresh temporary directory per test, never into the source tree or a
  fixed path.
- **Property tests.** A property test writes no seed file: set `failure_persistence: None` in its
  `proptest_config`. A failure it finds becomes a named test case.
- **Orders of threads.** A lock or a queue that is written by hand has a test that tries many orders of its
  threads ("Thread orders" below).
- **Network.** Loopback only. Field devices in tests are simulated; no test reaches the internet.
  `bench/crates/kelva-bench-device` is the simulated BACnet controller: in memory on the paused
  clock, or on loopback UDP in real time. Pausing the clock over UDP makes a test flaky.
  Several of them share one in-memory link with the node when each starts with `SimulatedDevice::start_at`
  at an address of its own. A frame reaches the station that it names and no other.
  `bench/crates/kelva-bench-load` serves hundreds of plain ones whose points change all the time, for runs
  that measure the node, not for a test of what one device does ("Design loads" below).
  The bench's tests have these sockets that are wider than loopback:
  - The BACnet stack puts a second socket beside one that binds 127.0.0.1 itself, for broadcasts, at the same
    port: for the simulated device, its test clients, and the devices and clients of `kelva-bench-load`. On
    Linux it is at 255.255.255.255, and a broadcast to that address reaches it. On macOS and the BSDs it is at
    0.0.0.0: any broadcast reaches it, and a unicast to another address of the machine at that port. The stack
    drops, before it reads the frame, what was not sent to a broadcast address, and what came in on another
    interface when the host tells both interfaces.
  - Two tests look up another address of this machine with a socket on 0.0.0.0 that sends nothing
    (`loopback_udp.rs` of the device, `run/tests.rs` of the load): on Linux, bound to 127.0.0.1, it finds no way.
- **Integration test binaries.** Every file directly under a crate's `tests/` is linked as its own
  binary, and linking dominates a small test's cost. Put a crate's integration tests in one binary:
  `tests/<topic>/main.rs` with a module per scenario file, and shared fixtures in a module of
  that binary. A fixture that two binaries of one crate need lives in a folder of its own under
  `tests/`, which each binary includes with `#[path]`, as `kelva-node`'s `tests/node_user/`.
- **A module that only tests use.** Helpers, made-up data and more tests stand in a folder named `tests`
  inside `src/`, beside the code they test: `src/rule/tests/other_bundles.rs` is a module of `rule::tests`.
  One that the tests of several modules use is a module of the crate's own `src/tests.rs`, as
  `kelva-runtime`'s `src/tests/made_up_rule.rs`. A folder named `tests` and the name `tests.rs` are the two
  places that this repository takes for tests, and the coverage leaves both out ("Coverage" below). Hygiene
  refuses another one with [`scripts/check-test-modules.py`](../scripts/check-test-modules.py), whose header
  says what it does not see.
- **Running one crate.** While working, run the crate you touch (`cargo nextest run -p <crate>`),
  and a single test with a filter. The whole gate runs at the end of each
  stage, on the last commit you wrote.

## Clock reads

A node that a site runs reads time through the clock port (`kelva_base::clock`) and its production clock.
The gate checks that in four places:

- **No read around the port.** Clippy's `disallowed_methods` finds a call by what it calls, so a read
  under another name, in a closure, in a macro or handed on as a function is found too. The list is in
  [`clippy.toml`](../clippy.toml). The lint is off in the workspace, because a test may read any clock.
  The gate's part `clocks`, which its lint part ends with, runs Clippy with it on, twice, and never over tests:
  over the libraries and binaries in `crates/` with every feature on, and over each binary alone in the release
  profile, as it is shipped. The second finds a read in code that only a release build has.
  - *Who makes the clock.* A binary makes the production clock once, where it starts, and hands it on.
    `Clock::system` is on the list too: a service that makes one for itself reads a time that no test can
    step. So is `ClockDecider::new`: one place in `kelva-node` says whether the clock is trusted, and everybody
    else asks the handle that it hands out.
  - *A place that has to stay* carries `#[expect(clippy::disallowed_methods, reason = "...")]`, at the
    function or the statement and never for a module. It measures a wait, a limit of I/O or an order
    within the process. A time that a person or a record sees, or that decides about a value, an age or
    a claim, comes from the port. When the read goes, the `#[expect]` fails until it goes too. These are
    all the places: `grep -rn -A3 clippy::disallowed_methods crates`.
  - *The other ways to turn the lint off that we know of* are refused. Clippy refuses an `#[allow]` and an
    `#[expect]` without a reason.
    [`scripts/check-clock-exceptions.py`](../scripts/check-clock-exceptions.py) refuses the lint in an inner
    attribute or a `cfg_attr`, on a module, an impl, a trait, a `static` or a `const`, a group that holds it,
    and code under `cfg(clippy)`. An attribute that only makes a lint stricter passes. An exception for one
    platform is a `#[cfg]` on a statement with an `#[expect]` of its own. A `clippy.toml` in a crate's own
    folder does not replace the list.
  - *The list itself* is held by `bench/crates/kelva-bench-clock/tests/clock/direct_reads.rs`. It has a
    read for each path and for each shape, each with an `#[expect]`, so one that the lint does not see
    fails. Add one there with every new path. A path that is gone from its crate does not compile there.
    That the gate refuses anything is held by the same crate's `examples/refused_reads.rs`, on which its
    flags have to fail.
  - *The lint does not see* what a dependency reads for itself, such as the time in a line of the log or
    the `Date` header of an answer, a time that a file or a database gives, or an instant that a timer
    hands back (`Interval::tick`, `Sleep::deadline`).
  - *It looks at one target*, the one it runs on. A pull request is linted on x86-64 Linux alone. The daily
    ARM64 run ("CI" below) has the part `clocks` too, so a read that only an ARM64 build has, such as one under
    `cfg(target_arch = "aarch64")`, turns that run red, after the merge.
  - *A reviewer looks* for code that only an ARM64 build has, for an attribute that a macro puts together from
    pieces, and for a function that wraps a read: its exception is on one place, and its callers may be anywhere.
- **No steppable clock in the manifests.**
  [`scripts/check-crate-graph.py`](../scripts/check-crate-graph.py) refuses `kelva-base`'s
  `simulated-clock` outside `[dev-dependencies]` for every crate but the bench's, and `fault-injection` and
  `journal-schemas` too.
- **None in what is shipped.** [`scripts/check-shipped-build.py`](../scripts/check-shipped-build.py)
  reads cargo's own account of the release build of each binary, and refuses one with any of the three, with
  Tokio's `test-util`, which steps the clock of every timer, or with a crate of the bench in it. A build of
  the tests has them all: `cargo test --workspace` and `cargo build --all-targets` give a crate every
  feature that the tests of any crate ask for. So nothing is ever packaged from one.
- **The right clock of Linux.** The port reads the time since boot, which counts a suspend. The ordinary
  monotonic clock does not, and tells the same time until then. One test of `kelva-base` starts itself
  again in a time namespace, where the two are set apart, and compares. It needs `unshare` and either a
  user namespace of its own or `sudo` without a password. Where the system allows neither, the test
  passes and says that it did not run. With `CI` set it fails then. nextest shows its output at the
  end of the run, whether it ran or not. On another system than Linux there is no such test, and the
  gate's closing report says so.

## As root

The node refuses to run as root, and `kelva-node`'s process tests start the real binary. A test
process may be root all the same, in a container or an agent's session, so the suites give the
same answer either way:

- **Every process test starts the node as user and group 65534** (nobody) when the test is root,
  with no supplementary group, through the standard library's `CommandExt::uid` and `gid`. It
  first gives the test's folder, and what the test put there, to that user. Each test then checks
  what it checks for any other user. The harness is `crates/kelva-node/tests/node_user/`.
- **The folder is given over through one descriptor.** Once it is nobody's, a program of that
  user could move it and put a link in its place. So the harness takes only the folder the test
  made, by the device and inode it had then, directly in the temporary folder, opened without
  following a link. It gives over what is in it relative to that descriptor, never following a
  link, and refuses an entry that has a second name.
- **One test starts the node as root**, `as_root::started_as_root_the_node_ends_with_1_and_opens_no_store`:
  exit 1, the refusal's message, and no store, no lock and no traffic to the device. It runs only
  when the test is root. Otherwise it passes without checking and says so on stderr, which
  `cargo test` shows and nextest keeps with the test's output. Only this test and the one in a time
  namespace ("Clock reads") may do that.
- **When nobody cannot start the node,** because the build or the temporary folder is somewhere
  only root may enter, or the process may not change its user, every process test fails with the
  same one line. It says to run the gate as a user that is not root.
- **The gate's closing report says whether the refusal of root was tested**, from `id -u`, in
  the parts that run the node's tests (`all`, `rust` and `test`): as root, that it was; otherwise,
  that it was not. Nothing else it runs changes.

CI's runners are not root, so CI never runs the refusal test. A run in a Linux container as root
does.

## Coverage

The daily run measures which lines and regions of each crate the tests reach, with
[cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov). A region is a piece of code that runs as a
whole, often part of a line: a match arm that no test reaches is an uncovered region. Branches are not
measured, because only an unstable nightly compiler counts them and the repository pins a stable one.

**It measures and checks nothing.** No number fails a run or blocks a merge. Property tests try new
cases in every run, so two runs of one commit differ by a few lines; a threshold can come only when that
noise is known. A line that is reached is not yet a line whose result a test checks.

- **Every day.** The job `coverage` in [`gate.yml`](../.github/workflows/gate.yml) puts the table in the
  summary of the daily run, and of a run started by hand, and keeps the lcov report as the artefact
  `coverage-lcov`.
- **While you work.** `bash .agents/gate.sh coverage <crate>...` measures the crates you name, or all
  of them when you name none. It writes `table.md` and `lcov.info` to `target/llvm-cov/`. It needs
  cargo-llvm-cov, in the version `gate.yml` names, and `rustup component add llvm-tools`. Use the
  gate's part and not the tool alone: the tool also reads test binaries that earlier runs left, and
  counts their older source. The instrumented build is a third set of artefacts, about 6 GB for all
  the crates; `cargo llvm-cov clean` removes it.
- **What a change leaves uncovered.** After that run, on a committed branch, this names the uncovered
  lines of the files the branch changes. With `--text` in place of `--show-missing-lines`, and without
  the `grep`, it prints the source with how often each line ran, and a `^0` under a region inside a
  line that no test reaches.

  ```bash
  cargo llvm-cov report -p <crate> --show-missing-lines |
    grep -F "$(git diff --name-only origin/development...HEAD)"
  ```

  A reviewer may ask for a test when a line the change adds or edits is uncovered, or for the reason why
  none can reach it.

To read the table:

- **A crate measured alone can stand lower than in the daily table.** There, a line counts as reached
  when a test of any crate reaches it. Alone, only the crate's own tests run.
- **A file that only tests can have does not count as the crate's code.** The tool leaves out folders named
  `tests/`, `examples/` or `benches/`, and files named `tests.rs`, `*_tests.rs` or `*-tests.rs`. Hygiene holds
  such a file to two of these places ("Keeping tests fast and independent" above).
- **Two kinds of test code do count:** a test module inside a source file, and a file that a feature can turn
  on for a build too. `kelva-base` has nine of these, for the tests of other crates. `src/cases.rs`, `src/cases/utc.rs`
  and `src/clock/simulated.rs` are under `any(test, feature = "simulated-clock")`, `src/store/faults.rs`,
  `src/supervision/faults.rs` and the two files in `src/supervision/faults/` are under `feature = "fault-injection"`,
  `src/supervision/dying.rs` is under `any(test, feature = "fault-injection")`, and
  `src/journal/schemas.rs` is under `any(test, feature = "journal-schemas")`.
- **A line can count more than once.** A line that two functions share, such as a closure and the
  function around it, counts once for each. The list of uncovered lines names it only if neither was
  reached.
- **"No file measured"** means that the crate holds no code that can run yet. The row comes only when
  another crate is measured too: measured alone, such a crate fails, because the tool finds no data. A
  crate with code that no test reaches stands at 0.0 %. A percentage is rounded down, so 100.0 % means
  every one.
- **Not measured:**
  - Doctests, which need a nightly compiler.
  - A process that a test kills, which never writes its counts. A line that only such a process ran shows
    as uncovered.
  - Code for another system than the one the tests run on. It is neither counted nor listed, so the
    command above says nothing about it. The daily numbers are those of x86_64 Linux.
- **The bench has rows too,** and is part of the total.

## Design loads

`kelva-bench-load` serves the simulated devices for the runs that measure the node: the 100, 500 or 2,000 of a
design load in `performance-budget.md`. A number that is measured against a load
is worth only what the load is, so the program can check itself:

```bash
cargo run --release -p kelva-bench-load -- edge --seconds 3600 --seed 7 --check
```

With `--check` a reader in the same program reads every device for the whole run. Each value has to be one that the
plan of the seed has for that moment, and each class has to change as often as the mix says. The exit code is 1 when
anything was wrong, with a line for each mistake on standard error. The report on standard output comes in both cases.

- **To read the report:** `configured` is what the mix gives on average for that time, `made` what the devices changed
  and `holds` whether the two agree. `latest_change_seconds` is how far behind its time the latest change was: above 1
  the machine was too slow for the load, and the run is bad for that reason. `generator` is what the devices took, and
  `reader` what the reader took. A run beside a build costs more than one on a quiet machine.
- **What a good run does not show:** that a node reads the devices right or keeps up with them, because the reader is
  no node. That devices are found by broadcast on many hosts, because all share one address and send no broadcast. That
  a building changes like this, because nobody measured the mix at a site. The page of the program
  ([`main.rs`](../bench/crates/kelva-bench-load/src/bin/kelva-bench-load/main.rs)) names the mistakes that the
  check does not find.
- **Every day.** The gate's part `loads` runs each load for a minute with a fixed seed ("CI" below). It is not in a whole
  run of the gate, because it takes four minutes.

## The gate plant

`kelva-bench-plant` is the air handler and the five VAV boxes of the gate's simulated building: the physics on simulated time, and
the loops that control them on sensor readings. Its page ([`lib.rs`](../bench/crates/kelva-bench-plant/src/lib.rs)) has what can be
read and the order of a step.

- **Plain operations.** The crate is `no_std` without a dependency, so a maths function, a square root or a read of a clock does
  not compile. A build for unit tests or benchmarks loads `std` and would let them in: every test is in `tests/plant/`, and `[lib]`
  has `test = false` and `bench = false`. `min`, `max`, `clamp` and the `algebraic_` operations do compile and are not used:
  `tests/plant/no_std.rs` looks for them in the code. It reads the files directly in `src/`, so it also refuses what it would not
  see: code from elsewhere (`path` and `include`, and in the manifest `path` and `build`), code that only some builds have (`cfg`
  and `debug_assert`), and a value from the environment of a build (`env` and `option_env`).
- **Read it through the points.** `Loops::points` gives a row of 62 points with the names and units of the library's point
  dictionaries: 12 of the air handler and 10 of each box. `src/points.rs` is the one place for a name or a unit, and
  `tests/plant/points.rs` compares it with the dictionaries at the library's pin. When that is red after the pin moved, take
  the name or the unit that the dictionary has now. A name that no dictionary has is marked as ours in the table and stands
  in a list in that test. A row is that of the last step that was made, so a step that the plant refuses changes none of it.
- **A fault goes through the overrides.** `src/overrides.rs` has what can be done to a sensor, the fan, an actuator, a command and
  the water, and in which order when there are several on one. They are given in each step beside its commands, in
  `StepInput::overrides`, and the plant keeps no times: the test that wants a fault from 09:00 to 10:00 gives it in each step of
  that hour. Without an override the plant gives the bytes that it gave before there were any, which the kept digests hold.
- **Well controlled days.** `tests/plant/days.rs` runs three days of each type and says in numbers what a well controlled day is. When
  it is red, the plant or its loops get other numbers, in `Params`, `Tuning` or `DayType`. The line is never moved to fit a fault rule.
- **The two digests with numbers of their own.** `tests/plant/digest.rs` folds every value after each step of one run and compares
  the result with a number that stands there. `tests/plant/digest_of_the_loops.rs` does the same with a run of the loops, over what
  they read, give and keep. The gate of a pull request checks it on x86-64 and the daily run on ARM64. Each run has numbers of its
  own, so a default that is tuned does not move it. Nor does a value of the physics that becomes readable: it is not added to the
  list in `readable.rs`.
- **The plant's version** is a third digest, `VERSION` in `src/lib.rs`. `tests/plant/version.rs` folds each number of the
  plant's defaults, in `Params`, `Tuning` and `DayType`, and then the 62 points after each step of four runs with them: a day of each
  type, and a winter day in which each override of the table in `src/overrides.rs` acts once. So it moves with each default, however
  little that changes and also when the runs do not show it. A fault case names the version as its `source.plant_version`, and one for another is refused.
  When the test is red and the change of the plant is meant, put the version that it prints into `VERSION`, and give it to each
  case file that is kept in this repository, in the same pull request. An override that is new in the table gets a time in the
  fourth run.
- **When one of the other two is red,** the physics changed, or the loops and their sensors when only the second one is. If nobody
  meant to, that is the fault. If the change is meant, put the number that the failed test prints into `DIGEST`, and say in the
  pull request which balance or loop changed and why. Never do so for a number that differs between two machines, nor for the
  version.

## A fault case

A fault case is a file `<id>.case.json` that says which faults a simulated or a measured building has, and when. Its format,
`ocl/fault-case/v1`, is the library's, and so is the reader that judges the library's own cases. `kelva-bench-fault-case`
reads the same files for the bench, strictly: what it does not know is an error and never passed over. An error has a name of
the format, the line, the place as a JSON Pointer, and what was expected there. The crate's page
([`lib.rs`](../bench/crates/kelva-bench-fault-case/src/lib.rs)) says what is refused and what is left to the library's reader.

**On the gate plant.** `gate_plant::prepare` takes a case that was read and gives the plant with its loops at their start, and the
overrides of each step. It makes no step. Whoever runs the case gives each step what `Faults::overrides` has for it, so a fault of a
sensor reaches the loops too. It also says which readings are missing after a step and in which form, and in which seconds a device
is silent, for the devices that stand in front of the plant. What the plant cannot do is refused before it is made, with
`plant-mismatch`, `cannot-run-clock` or `cannot-apply`, the item's place in the file and the reason. So a fault is applied or it is an
error. These are not obvious when you write a case:

- It names the plant by its version (`VERSION`, "The gate plant" above), and its start less its warm-up is a midnight.
- A fault from second 0 needs a warm-up, and every fault but a silent device needs a step of 10 s that ends in its time.
- A fault of a sensor is seen by the controller and the recorder, and a silent device by the recorder alone.
- No clock of its time zone changes in the case or its warm-up.
- `warmup_s` and `step_s` are multiples of 10 s, the plant's step.

The list of the kinds and the names is on the page of the module
([`gate_plant.rs`](../bench/crates/kelva-bench-fault-case/src/gate_plant.rs)).

A case never says what a fault rule should find. A file that names a rule, or has a field of the labels, is refused.

Its tests are tables: each row changes one thing in a whole case, and says the line, the name and the pointer of the error.

## Tests again and again under load

A test that is red by chance, once in fifty runs, is green in most runs of the gate. It shows itself in many runs, and
sooner on a machine that has more to do than it can:

```bash
bash .agents/gate.sh repeat 'package(kelva-node) and test(/^node::tests::publishing::/)'
```

This builds what the gate's test part builds. Then it runs the tests that the filter names in rounds, each test once in a
round, three at once for each core and beside one and a half busy processes for each core. `NEXTEST_TEST_THREADS` does
not change that number here. It ends after 200 rounds or 10 minutes, whichever comes first. `--minutes <n>` gives
another time and then no count, `--runs <n>` another count, and both can stand together. The `kelva-safety-tests` skill
("How") says when a change needs it.

| It ends with | What it means |
| --- | --- |
| `RED 4 of 11 runs: <test>`, one line for each, then `FAIL` | These tests failed by themselves. Find out why, as for a red test in the gate. The line with `FAIL` also says how many of the red runs were red only by the time limit of 120 seconds for one test: nextest ended them there, and found no panic and no error in what they had printed. That number is only a guide: a slow test that panics on purpose or prints a line that begins with `Error: ` is missing from it, and a test that really hangs is in it. |
| `Repeat OK` | No test was red in the whole rounds that it counts. When the time was over first, that can be far fewer than were asked for. |
| `FAIL: the time was over before one whole round` | None was red, and some tests never ended. Give it more time or fewer tests. |
| `FAIL: … There is no result.` | The filter, the build, nextest or its report was at fault, or somebody stopped it. The line says which. When somebody stopped nextest alone or set the clock, each test that was red in a round before that is named first. |

- **The end of the time cuts off the tests that run then.** They count as neither red nor green. Each that had run for
  a second or more is named with its seconds, the longest first, and one line counts the others. nextest's own lines
  above call them failed (`SIGTERM`). A test that ended in the last tenth of a second counts as cut off too, because
  nextest's times are no more exact than that on a busy machine.
- **A test that hangs when the time is over does not make the run red:** look for it among those that were cut off. It is
  red only when it began two minutes or more before the end, because that is the limit for one test. So a run of two
  minutes or less never shows a hang as red.
- **On a shared machine** put `taskset -c 0-3` in front (Linux): the tests and the load then keep to four cores.
- **A kill leaves nothing of the run,** also when SIGKILL hits the command or its whole process group: the load sees it,
  stops nextest and ends. Three kills leave something, which then ends by itself. One during the build leaves the build.
  One in the moment between the start of nextest and that of the load leaves nextest until its count or its time is
  over. So does one that hits the load too, as `pkill -KILL -f repeat-tests` does.
- **One at a time in a checkout:** nextest writes the report of every run to the same place.
- **What a green run does not show:** anything about doctests, which nextest does not run, or about a slow disk.
- **Every day** the job `repeat` does this for every test ("CI" below).

## Planted faults in command code

A line that a test reaches is not yet a line whose result a test checks. For the code that decides whether a
value may go to equipment, the review asks that too. [cargo-mutants](https://mutants.rs/) plants one fault at a
time in the lines that a branch changes, such as a check that is always true, `<` for `<=`, or a function that
answers `Ok` at once, and runs the tests each time. A fault that turns no test red has survived (owner,
2026-12-23).

**When.** For a change to `crates/kelva-points/src/command/`, or to another place that decides whether a value
may go to equipment. It is a step of the review, not a job of CI, and no other change waits for it.

**How.** With version 27.1.0 (`cargo install --locked cargo-mutants --version 27.1.0`). `<worktree>` is a clean
one at the branch's head, and `<out>` a folder outside every checkout.

```bash
git -C <worktree> diff origin/development...HEAD > <out>/change.diff
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 \
  cargo mutants --dir <worktree> --in-diff <out>/change.diff \
  --package kelva-points --file 'crates/kelva-points/src/command/**' \
  --test-tool nextest --jobs 2 --output <out> -- --lib --test command
```

- **It says `Found N mutants to test`** when it has something to plant. Without that line nothing was tried, and
  the run still ends with 0: the diff is empty or no diff at all, has only tests or documents, or belongs to
  another checkout than `--dir` names.
- **It works in a copy** in the system's temporary folder, and the checkout stays as it is. `--in-place` would
  plant the faults in the checkout itself: never use it. The copy has everything that lies in the worktree, so undo
  a fault of your own there first.
- **What makes it fast enough** is the build without debug information and only the tests that can notice the
  fault: after `--` stand the crate's own unit tests and its `command` tests. Another module or crate that decides
  gets a run of its own, with its own `--file`, `--package` and tests.
- **Jobs and time.** Each job builds and tests in a copy of its own. Two fit in 16 GB beside other work. There a
  fault took about 20 seconds, and the first build and test about a minute (23 December 2026). So run it in the
  background, and put the machine's wrapper for heavy commands before `cargo`.

| Exit code | What it says |
| --- | --- |
| 0 | A test caught every planted fault, or there was nothing to plant (see above). |
| 2 | At least one fault survived. `<out>/mutants.out/missed.txt` names each by file and line. |
| 3 | A test ran out of time, for instance in a loop that a fault made endless. `timeout.txt` names the fault, which is neither caught nor missed. **This code wins over 2, so read `missed.txt` too.** |
| 4 | The tests were red, or hung, before any fault was planted. |
| 5 | The diff does not fit the files in the checkout. |

Any other code is not a result. A fault that does not compile is listed as unviable and says nothing about the
tests.

**What it does not plant.** It deletes no line and no call, and it changes no plain number. A branch that drops a
check, or raises a limit that is written as one number, can end with exit code 0. So the fault that the reviewer
plants by hand for each "must never" stays.

**Each survivor gets an answer:** a test that catches it, or one sentence that says why it cannot matter, such as a
wording that only the log shows. An exclusion, in a settings file of the tool or in the code, has its reason
beside it.

## Thread orders

A test with real threads sees the few orders that the machine happens to give them.
[shuttle](https://docs.rs/shuttle/0.9.12/shuttle/) runs one thread at a time instead, and picks the next one by
chance wherever a thread takes or gives back a lock, waits or wakes another. So a test tries thousands of orders in
less than a second, new ones in every run, and threads that wait for each other for ever turn it red at once (owner,
2026-12-23).

**When.** For a lock, a queue or a hand-over that is made by hand from `Mutex`, `Condvar` or atomics, when it is
written or next changed. Code that only takes a lock and gives it back needs none.

**How.** The queue of the node store is the example, in `crates/kelva-base/src/store/`:

- **One small module names the locks.** `locks.rs` hands on those of the standard library, and `queue.rs` takes them
  from there. Everything that the threads coordinate through comes from that module, atomics included: what stays with
  `std` is no place to change threads, and the test does not see it.
- **The test compiles `queue.rs` a second time,** with `#[path]` in `tests/thread_orders.rs`. Beside it stands a module
  `locks` with those of shuttle, and small ones for whatever else the file takes from its neighbours. It is the same
  text, so the test cannot fall behind it, and it needs no feature and no `cfg`. A lock of shuttle panics outside of a
  run of shuttle, and no other test can reach these.
- **A scenario has few threads and looks from outside:** how many write now, whose name the store has, and what is left
  at the end. Each lock or yield that only the scenario adds makes a rare order rarer, so count with a plain atomic.
- **Plant a fault before you trust it,** and count over 20 runs or more how often the test is red. With two needless
  yields and fewer orders, the queue's first test missed a fault in 18 of 30 runs.
- **`[dev-dependencies]` only.** No program that ships has shuttle in it. The gate refuses it and its parts anywhere
  else, in the bench too ([`scripts/check-crate-graph.py`](../scripts/check-crate-graph.py)).

**A red test** prints the seed of the order that failed. This runs that order first, with nothing changed in the source:

```bash
SHUTTLE_RANDOM_SEED=<seed> cargo nextest run -p kelva-base --all-features <test>
```

A seed means the same order only for the same code. So look for the cause with it, and prove the repair without it.

**What it cannot show.** Green means that no order that was tried is wrong, and never that none is. Beside that:

- **A wait that says that it ran out.** `wait_timeout` never ends for its time here, and `timed_out()` is always false.
  The stand-in for the wait is used up by wake-ups instead, so the queue's test also has a writer whose wait ends just as
  its turn comes. Code that decides by `timed_out()` is seen by a test with real threads alone, and not in every run. So
  the queue keeps that test too.
- **A missing loop around a wait,** when only a wake-up without cause would show it. The operating system may wake a
  thread that nobody told to go on, and shuttle never does. It finds such a loop missing only where a thread is told
  and still has to wait.
- **A fault of a weaker memory order.** It treats every atomic as `SeqCst`, whatever the code says.
- **A neighbour that has changed.** Only `queue.rs` is the node's own text. When the real `Wait` or `Holding` comes to
  mean something else under the same names, the stand-ins do not, and the test stays green. So change them together.

## CI

The workflow [`gate.yml`](../.github/workflows/gate.yml) runs the gate's parts as parallel jobs.
`CI OK` is the one required status. It reports on every pull request and on every push to
`development` and `main`, so the merge commit of a release has a `CI OK` of its own.

- **Lanes.** [`scripts/ci-lanes.sh`](../scripts/ci-lanes.sh) reads which paths a change touches
  and turns the Rust lane, the web lane or both on. The web lane also covers the user guide in
  `guide/`. The guide page on the configuration file runs the Rust lane too, because a test of
  `kelva-node` checks the sample on it. So does every page in `guide/src/content/docs/api/`,
  because a test of `kelva-api` sends the requests on it and checks what it says. In the other
  direction, `crates/kelva-api/openapi.json` runs the web lane too, because the guide's build writes
  the API reference from it. A change confined
  to `docs/`, `changelog.d/`, `.claude/`, the licences and root Markdown runs hygiene only. The
  script fails closed: a path no rule names runs every lane, and so does a push of anything but one
  squash commit: several commits, a new branch, or a merge commit such as a release merged into
  `main`. `CI OK`
  accepts a skipped job only when its lane was off
  ([`scripts/ci-ok.sh`](../scripts/ci-ok.sh)). Both scripts test their own rules in the hygiene
  part, and [`scripts/check-lane-inputs.py`](../scripts/check-lane-inputs.py) refuses a crate or
  web module that reads a file whose change would skip the lane that reads it: an include, a module
  path or an import that leaves its own directory, a string in a crate that climbs to such a file
  (`"../../docs/x.md"`), which is how a test or a build script reads one at run time, and a symbolic
  link to one. The script's header lists the reads it does not see. When you add a top-level path,
  add a rule and a self-test case for it.
- **Pins.** [`scripts/check-pins.sh`](../scripts/check-pins.sh) runs twice. Hygiene reads
  files of this tree alone, so it needs no toolchain and no network. Lint compares `ENGINE_PIN` with the
  library's own, read from git at the pinned commit in the checkout cargo resolves, and fails when
  it cannot read it. Both hold the BACnet stack's crates to one commit, and the constant that a site
  revision takes that commit from to the same one.
- **A part that stops early.** Three functions of the gate remove what they wrote with an `EXIT` trap: the parts for
  the web workspace and for the guide, and the check of the pins. When a script stops at a variable that nobody set,
  the bash of macOS (3.2) gives such a trap the status 0, and the part would end green.
  [`scripts/check-exit-traps.py`](../scripts/check-exit-traps.py) plants such a variable in front of the last line of
  each of the three and expects a red result, with the bash that `PATH` names and with `/bin/bash`. It refuses any
  other line with a trap in the shell scripts of `.agents/` and `scripts/`, but for those of two self-tests, which it
  names and does not try. Hygiene runs it after its own cases. CI has bash 5 alone and cannot see the fault, so a
  change to a trap needs a run on a Mac.
- **Bench containment.**
  [`scripts/check-bench-containment.py`](../scripts/check-bench-containment.py) refuses a crate in
  `crates/` that builds with one in `bench/`, directly or through another crate. A dev-dependency is
  allowed. Lint runs it, on the graph cargo resolves, and hygiene checks its rules.
- **Crate graph.** [`scripts/check-crate-graph.py`](../scripts/check-crate-graph.py) holds the
  crates to the layer order in `AGENTS.md` ("Layout"). It refuses a dependency of any kind on a
  crate in a layer above, and one between the two binaries or between two services, which reach each
  other only through what `kelva-node` wires; crates of the core may use each other. `kelva-cli`'s
  normal and build dependencies are `kelva-base` only, while its own tests may build with other
  crates of the node. It also refuses `kelva-base`'s `simulated-clock`, `fault-injection` and `journal-schemas`
  turned on outside `[dev-dependencies]` by any crate but the bench's. A crate in `crates/` that its table does not
  place fails it too, and so does a crate of this repository that does not take the workspace's lints, which forbid
  `unsafe` code. Only `kelva-kernel-clock` has a list of its own, which may differ in that one word, and only
  `kelva-node` may name that crate. Hygiene holds the code to the one place with `unsafe` in it
  ([`scripts/check-unsafe-code.py`](../scripts/check-unsafe-code.py)). Lint runs the check of the graph on what cargo
  resolves, and hygiene checks its rules. Lint
  then checks each workspace member alone, with warnings denied. Clippy and the tests build the
  workspace together, and there cargo builds each crate once with every feature any member asks of
  it, so a crate that compiles only because another member turns a feature on would pass them
  (`kelva-base` is never built there without `store`).
- **Journal kinds.** Each crate has one list of the kinds of entries that it writes into the node journal
  (`kelva_base::journal::journal_kinds!`), beside the type of the body of each. The schema of each body is checked in
  as `journal/<kind>.json` in the crate. The list makes a test of the crate, `each_kind_of_an_entry_has_its_schema_checked_in`,
  which fails for a schema that differs, a kind without a file and a file without a kind.
  `KELVA_WRITE_JOURNAL_SCHEMAS=1 cargo nextest run -p <crate> each_kind_of_an_entry` writes them anew. For a new kind, add
  its body and its line in the list, and run that. Hygiene refuses a kind that is made outside of a list with
  [`scripts/check-journal-kinds.py`](../scripts/check-journal-kinds.py): nothing would hold its schema.
- **Settings.** A test of `kelva-base` holds `settings-register.json` in that crate to the settings register, for whatever
  does not read Rust. [`scripts/check-settings-reference.py`](../scripts/check-settings-reference.py) holds the table in the
  guide to that file, and refuses a setting whose owning note is not in the list of the design notes. Hygiene runs it after its own cases, so a
  change of the page alone or of the list alone is checked too. [`guide/README.md`](../guide/README.md), "The list of the
  settings", has the two commands that write both anew.
- **Raw values.** A secret and a personal value, such as the name of a person, are in the two types of
  `kelva_base::redacted`, which print a marker. [`scripts/check-raw-values.py`](../scripts/check-raw-values.py) has the
  files that may make the call for the value itself, each with its reason. Hygiene refuses the call in any other file
  of `crates/`, and a file on the list that has none. Tests may make it. The script's header says what it does not see.
- **Design index.** [`scripts/check-design-index.py`](../scripts/check-design-index.py) refuses a mention of a
  design note, in any tracked file, that [the list](design/README.md) does not have, a name that stands in the
  list twice, a note that is a file in `docs/design/` or below it, a relative link in a tracked Markdown file
  that leads to no file, and a path rule that is over 12 KiB or not UTF-8. The notes are pages in Linear, so it
  does not see their text. Hygiene runs it after its own cases.
- **Profiles.** [`scripts/check-profiles.py`](../scripts/check-profiles.py) reads the root
  `Cargo.toml` and refuses build profiles that would ship a build the tests do not stand for, one
  rule per function; its header lists them. Hygiene runs it after its own cases.
- **File size.** [`scripts/check-file-size.py`](../scripts/check-file-size.py) refuses a source file
  with more than 700 lines of code. Hygiene runs it, so a change to any file is checked. Its header says
  what counts.
- **npm licences.** [`scripts/check-npm-licences.py`](../scripts/check-npm-licences.py) holds every
  package in the lockfiles of `web/` and `guide/` to the licence list in `deny.toml`, except the
  packages [`npm-licences.json`](../npm-licences.json) names build-only, each with a reason, which
  may also use the licences listed there. The web part builds each workspace once more with source
  maps, outside `dist/`, and a build-only package whose files the maps name fails. CSS and files
  written outside the bundler have no maps, so a person classifies the packages behind them.
  Hygiene runs the self-test.
- **Parallel Rust jobs.** Lint (the engine pin, bench containment, the crate graph, format, Clippy,
  each crate alone, rustdoc, cargo-deny, clock reads and the release builds) and test (nextest, doctests,
  then the name of each test that took too long) run on separate runners with separate caches: check
  and release builds do not share artefacts with test builds, so one cache would hold both and evict
  sooner. The lint cache keeps the dependencies'
  release builds and release checks beside their check builds, so a warm run compiles only the
  workspace's own crates in release.
- **Caches.** `Swatinem/rust-cache` keeps the dependency builds and the Cargo registry, keyed by
  toolchain, lockfile and the crates' own manifests; it never caches the workspace's own crates. It
  does not hash the root `Cargo.toml`, so each Rust job's key also names a digest of the build
  profiles there (`scripts/check-profiles.py --digest`). The same script, in hygiene, refuses a job
  that uses the action without this key, because GitHub reports no error for a key that is empty.
  - A changed profile restores no cache of the old one, which would count as a full match. Both Rust
    jobs then start cold, about 6 minutes for lint against its 20-minute timeout and about 9 for test
    against its 30.
  - A dependency that a crate gains or loses, or a new version of one, changes the lockfile. The jobs
    then restore the newest cache of the same profiles and build what is missing from it. rust-cache
    first drops from it what was built more than a week ago.
  - A feature that the root `Cargo.toml` turns on for a dependency changes neither, unless it brings
    in another crate. The old cache then counts as a full match and is not saved again, so every run
    builds what the feature changed until the lockfile or a crate's manifest changes. That costs time
    and is never a wrong build: cargo builds a dependency again when its features differ.

  Only runs on `development` save caches (each merge, in its own run, and the gate's daily run). A
  pull request or a push to `main` restores `development`'s cache and saves nothing, so new branches
  start warm and neither can evict `development`'s entries from the repository's 10 GB, seven-day
  cache. The web job caches npm's download cache.
- **Tools.** nextest, cargo-deny and cargo-llvm-cov are installed as pinned prebuilt binaries, not
  compiled.
- **Debug information.** Dependencies build without it (`Cargo.toml`, `[profile.dev.package."*"]`):
  smaller target directories, smaller caches and faster links. The workspace's own crates keep it.
  Since Rust 1.90 the x86_64 Linux toolchain links with LLD by default, so no linker setup is
  needed.
- **Daily run.** Every lane runs once a day on `development`: new advisories reach cargo-deny, a
  changed runner image shows up under an unchanged tree, and the caches stay warm. No pull request
  shows this run, so the lead reads the latest one before a merge
  (`gh run list --workflow gate.yml --event schedule --limit 1`). A red one is fixed first, or has an
  open issue that somebody has picked up.
- **Coverage job.** The daily run and a run by hand also measure coverage ("Coverage" above), in a job
  that no other event starts. `CI OK` does not wait for it, but a test that fails in it makes the run
  red. It builds from nothing and keeps no Rust cache: its instrumented build would push the lint and
  test caches out of the repository's 10 GB.
- **Loads job.** The daily run and a run by hand also check the design loads ("Design loads" above), in a job that no
  other event starts. It puts the three reports in the run's summary, also when a load failed. `CI OK` does not wait for
  it, but a load that fails makes the run red. It keeps no Rust cache.
- **Repeat job.** The daily run and a run by hand also run every test again and again for 20 minutes ("Tests again and
  again under load" above), in a job that no other event starts. One whole round of all the tests is expected in that
  time, sometimes two. `CI OK` does not wait for it, but a red test makes the run red, and the run's summary names each.
  Each name needs an open issue that somebody has picked up, and then merging goes on. Read the names each day and not
  only the colour: one known test can keep the job red for days and hide a second one. It builds from nothing and keeps
  no Rust cache.
- **ARM64 run.** [`arm64-tests.yml`](../.github/workflows/arm64-tests.yml) runs the gate's test part
  and then its part `clocks` ("Clock reads" above) on 64-bit ARM Linux once a day on `development`, because the
  node ships there and the gate's own runners are x86_64. The second runs when a test failed too, and either
  one turns the run red. It is a workflow of its own and not part of the gate: no pull request starts it,
  and `CI OK` does not wait for it. The lead reads the latest one before a merge, as for the daily run
  (`gh run list --workflow arm64-tests.yml --event schedule --limit 1`): once a red run has an issue
  that somebody has picked up, other pull requests go on. To test another commit, start it by hand on
  a branch or tag that points at the commit and holds the workflow file: `gh workflow run
  arm64-tests.yml --ref <branch or tag>`. The run's title and summary name the commit it tested, and
  `gh run list --workflow arm64-tests.yml --commit <sha>` finds the runs of one commit. Give it the
  full 40-character commit id: a short one finds nothing and reports no error. The run builds from
  nothing and uses no Rust cache, so it takes no room from the gate's caches and a green run does not
  rest on an earlier build.
- **ARM64 before a release.** A release tag needs a green ARM64 run on the commit it tags, with the
  same test counts (nextest's summary and the doctest results) as the gate's `rust-test` job on that
  commit. A run that silently leaves tests out on ARM is green too; only the count shows it. If
  `rust-test` was skipped or never ran on that commit, start the Gate workflow by hand on the same
  branch or tag: a manual run takes every lane. [`release.md`](release.md), step 3, has the steps.
- **Guide on GitHub Pages.** [`guide-pages.yml`](../.github/workflows/guide-pages.yml) builds the user
  guide with the gate's `pages` part and publishes it. A person starts it at a release. No pull request
  or merge does, and `CI OK` does not wait for it ([`release.md`](release.md), step 6).
- **Runners.** The repository is public since 2026-12-23, so GitHub's standard runners are free and have
  four vCPUs. While it was private they had two, and their minutes counted against the account's
  allowance: times measured before that day are from the smaller runners. Lanes and caches stay, because
  they save waiting. A pull request from an outside contributor's fork starts no job until a maintainer
  approves the run (Settings, Actions, General).

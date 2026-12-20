# Changelog

All notable changes to the Kelva site node. Releases are assembled from the fragments in
[`changelog.d/`](changelog.d/README.md).

## [Unreleased]

## [0.1] - 2026-12-20

The thin slice: one simulated BACnet device, the fault rule AHU-0039, one Operator write at priority 8
through command authority, and all of it visible through a loopback API with no sign-in. For the
simulated building only.

### Added

- `kelva-points` has point records, samples and the latest-value table in memory. Every value comes in
  through one intake, which checks its kind, that it is finite and that it is in the declared range.
  It is stamped with the time at which it arrived, the boot counter and a sequence number, and ages
  from its arrival however long it waited. What is older than the newest that is known of the point
  is refused. A reader gets a value to act on only when its quality is ok. A point that is stale, bad
  or down shows its last good value beside the quality, with the age of that value. The unit of a
  number says whether it is absolute or a difference (AIO-67).
- `kelva-drivers` has revision 1 of the driver contract and a BACnet driver that reads one device by
  polling. The contract has three separate halves: read, write and diagnose. The tools of the diagnose
  half are declared and answer that the driver does not offer them. A device that misses three requests in a row takes all its points down with the
  reason, and each is ok again only after a read of its own. So does a device that answers under
  another identity, a link that fails and a driver that stops. A point that a device never answers
  for goes down alone, and the others are read as before. The health names the device that was found
  in the place of another and counts how often that happened, whichever call found it. Such a device
  stays replaced until the one that was configured answers a regular read itself that began after
  that. The values of a read that takes several requests count only if the configured device was there
  at its beginning and at its end. The write half tells whether a write may go to a device, and says no
  while none of its points is collected. A driver that fails, or whose link hears nothing any more,
  starts again after a wait that grows to a minute. One that is stopped ends the calls that are under
  way. Every call to a device names its cause in a bounded exchange log, and no caller holds up the
  regular reads for long. `kelva-points` takes what a driver reports into the latest-value table. Where
  a point declares a unit, a number is bad when its device gives another one or none, or when the
  driver does not ask for the unit of that value (AIO-68).
- The runtime runs its first fault rule of the library, AHU-0039, on a fixed clock and behind an input
  gate. Each frame gives fault, clear, or not evaluated with one reason: a rule whose input is missing,
  stale or reported faulty is never shown as clear, and a rule that lost time starts fresh. (AIO-69)
- Store what a fault rule says as events in an SQLite file: one for each change of the answer, its
  reason, its out of service mark or the run of the program, with the inputs, the outputs and the times
  it was worked out from. A reader follows them by number. "Not evaluated" stays apart from "clear" after
  a restart and while the disk is full. When frames are dropped the next one is an event that says how
  many, because a fault can have come and gone in them (AIO-70).
- The crates of the node share one store: one SQLite file that is opened once and belongs to the node by a
  number in its header. A database of another program is refused before anything is changed in it. A change
  counts as stored only when it is on the disk and the database, its log and the index of the log are still
  at their paths. When nobody can know whether it is stored, the store says so. Of a change that is given up
  nothing is stored, also when the disk is full in the middle of it. A fault event of which nobody knows
  waits and is never stored twice. An orderly stop leaves the files alone that somebody has put in the place
  of the store's, and a start is refused while another process still has a log open that was deleted
  (AIO-71).
- The node can write one value to a BACnet device for a person, and end that write. Every request becomes a
  claim in a ledger in the node store, with who asked, why, the value, the slot and the end, and is on the
  disk before anything is sent. Only points on a list can be written, only at the operator's level, and only
  once a person has confirmed the level table of the site. The slot is read right before each request and
  after it, together with who the device is. A value of another system is never written over and never
  released, a write without an answer is never sent again, and another device at the address gets neither a
  write nor a release. What came of a write is what was read back: applied, shadowed by a stronger slot,
  refused, failed, or not known yet. A write ends by itself after four hours, or after the time that was
  asked for and seven days at most, by a clock that no time sync moves. It is over only once its slot was read
  without its value and nothing that was sent for it can still land. An end waits for the disk for one second
  at most. The end of a claim that a person releases is on the disk before the device is asked for anything
  new, however many requests wait, and writes that wait take no place from a release. After a restart every claim that is not over is compared with its slot before anything new is
  written to it. One claim in the ledger that cannot be read keeps no other from its end: it is listed for a
  person, and nothing new is written to its point. Values in the node's slots without a claim are listed and
  left alone. An order has the device for itself from its first step to its last, and waits for one call of the
  regular reads or of an inventory at most. (AIO-71).
- **API:** `kelva-api` serves an HTTP API that reads: list the points, read one, list the fault events, and
  follow both in a stream of Server-Sent Events that a client can go on with after a break. Only a point
  whose quality is ok has a value. A fault rule says fault, clear or not evaluated, and what it says now is
  apart from what it said last. Points and rules go on while the events cannot be read, and `event_log` says
  whether the events got into the store. The API has no sign-in: it serves on a loopback address alone and refuses
  requests of foreign web pages. A refused request gets a problem document with a stable code, unless it is not
  proper HTTP. The OpenAPI 3.1 document is in `crates/kelva-api/openapi.json`. (AIO-72).
- **API:** one command for one point, `POST /api/v0/points/{id}/commands`, through the claim ledger: a value at the
  Operator level for a time, 4 hours unless it says otherwise. The answer is the claim with what was read back from
  the device. That a write was refused, that it failed and that nobody knows are three different answers, with
  `sent_to_device`, and none of them is a success. A command needs an `Idempotency-Key`, and the same key never
  writes twice, also after a time-out or a restart. `GET /api/v0/claims/{id}` gives a claim as it stands, and
  `POST /api/v0/claims/{id}/release` ends one. The node takes 30 commands in a minute unless it is told otherwise, and
  at most 8 wait for their turn. No limit on commands holds a release back. Nobody checks the name of the person yet,
  so this is for the simulator (AIO-72).
- **CLI:** Add `kelva-node --check <file>`, which checks a node's configuration file and prints every
  mistake with its line and its key. It opens no store and no network, and ends with 0 for a file that is
  accepted, 1 for one that is refused and 2 when there is nothing to check. The file is TOML; a key that
  the node does not know and a missing field are refused, and the two defaults are shown (AIO-450).
- **CLI:** `kelva-node --check` finds more mistakes in a configuration file: a priority that the node never writes
  at, levels in the wrong order, and a text point on the list of those that may be commanded. The file takes
  `commands_per_minute` in `[api]`, from 1 to 600, which is 30 without it (AIO-451).
- **CLI:** Add `kelva-node --config <file>`, which runs the node. It starts its parts in order, and the API listens
  last. On SIGTERM, SIGINT or SIGHUP it stops them in the reverse order within 4 minutes, and releases every value that
  it holds on the device. A value that somebody else wrote in the meantime stays. What could not be released is in the
  log and in the store, and the next start goes on with it. A part that fails stops the node in the same order. The
  exit code is 0 only when the node was told to stop, no value is left on the equipment, and the store knows that. A
  second SIGTERM or SIGINT, more than a second after the first signal, ends the node at once. One store takes one node,
  and the node does not run as root (AIO-451).
- **CLI:** Add the `kelva` command line tool with one command, `kelva id new <prefix>`, which prints
  a new entity id as JSON and works offline. Ids have one canonical form, a two-letter prefix, `_`
  and a 26-character lower-case ULID, and the register of prefixes is closed (AIO-109).
- The node's crates read time through one clock, which tells monotonic and civil time in one
  reading. On Linux its monotonic time counts through a suspend of the operating system, so the node
  sees that gap. It does not see a pause of a virtual machine by its hypervisor. A simulated clock
  for tests and the bench is behind a cargo feature, and a build without the feature does not
  contain it (AIO-244).
- **CLI:** Add `kelva-bench-device`, which runs the simulated BACnet fan controller of the bench
  outside a test (`--port`, default 47809; `--instance`, default 1001). It binds 127.0.0.1 and
  answers only what this machine sends there. It prints its address and points, takes the commands
  `fail`, `recover`, `show`, `help` and `stop` on standard input, and stops cleanly on Ctrl+C or
  SIGTERM; a second signal ends it at once with 1, as it does the node. An output that nobody reads
  holds up neither the device nor its stop, and a device that ends by itself ends the program with
  1. A configuration file for the node that matches it ships beside it, with the level table not
  confirmed and the store left for the person to place. The new guide page "Run the node
  against the simulated device" runs the whole thin slice by hand with both: a value, a fault on the
  stream, a command in slot 8 and its release (AIO-73).
- Add the user guide in `guide/`, built with Astro Starlight in the Kelva design system's colours
  and fonts: the "What Kelva is" and "Build from source" pages, the guide's writing rules, and a
  build that fails on a broken link. The gate's web part now builds it. The node does not serve it
  yet and nothing publishes it.
- Add the workspace scaffold: ten node crates, the React web workspace, the pinned toolchain, the
  gate script and the `CI OK` pull request gate (AIO-22).
- CI runs the gate's tests on 64-bit ARM Linux once a day on `development`, and by hand on a chosen
  branch or tag. The run is not a required status and names the commit it tested. See
  `docs/testing.md` (AIO-360).
- The gate refuses a source file with more than 700 lines of code, tests included. Blank lines, comments
  and documentation do not count. It covers Rust, TypeScript, JavaScript, CSS, Python and shell.
- A security policy, a contributing guide, issue forms and a pull request template.

### Changed

- The engine pin follows the library. The node takes the Open Control Library as a git dependency at
  one commit, and `ENGINE_PIN` moves from engine 0.13.0 in development back to 0.12.0
  (`2fc24871`), the engine that commit's rules are verified on. The gate fails when the two differ,
  when it cannot read the library's pin, and when an engine or library dependency is written with a
  tag, a branch or another commit, in any form a manifest allows. The check needs Python 3.11 or
  later (AIO-75).
- The gate's `rust` part splits into `lint` and `test`, which CI runs as parallel jobs.
  CI now skips the Rust or web lane when a change cannot affect it (fail-closed), runs on merges
  into `development` and daily, saves Rust caches from `development` only, pins nextest 0.9.154
  and cargo-deny 0.22.3, and stops a hung test after two minutes. See `docs/testing.md`.
- The README and the design notes speak of any building management system that is compatible with
  BACnet or Haystack, and no longer of one vendor's product. The README says which version works
  beside such a system over BACnet (v0.2) and over Haystack (v0.6), and whose trademarks the names are.
- The README is written for the people Kelva is for: what it is being built to do and in which version,
  how it fits beside the controllers of a building, how a write reaches equipment, and what runs
  today. It has two diagrams, in `docs/images/`.

### Fixed

- A BACnet scan ends after its limit also while a station announces itself without a pause, and the next
  call gets its turn. A device in whose place a scan finds another one is marked down right away. Before,
  its points could stay ok until they went stale (AIO-71).
- The gate's engine pin check passes on macOS. It compared a line count as text, and macOS pads
  that count with spaces, so a correct `ENGINE_PIN` was refused.

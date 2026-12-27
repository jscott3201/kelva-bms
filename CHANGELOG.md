# Changelog

All notable changes to the Kelva site node. Releases are assembled from the fragments in
[`changelog.d/`](changelog.d/README.md).

## [Unreleased]

## [0.2.0] - 2026-12-27

This version is the base for everything that comes after it. It is for people who follow the project or want
to build on it. There is no package to install: you run it from the source, against the simulated device. No
real building has run it.

**What the node can do now**

- **Read one BACnet/IP device,** and say for each value how old it is and whether it can be trusted.
- **Run one fault rule,** and say *fault*, *clear*, or *not evaluated* with the reason. On Linux it goes on
  where it was if the node was stopped in order and is back within about 5 seconds. Otherwise it starts fresh.
- **Take commands from programs on its own machine.** It checks each one, writes it down before it sends it,
  reads it back, and releases it when its time is over, when somebody asks, or when the node stops.
- **Keep a record.** Starts, stops, faults, changes of the site and changes of who may command what go into a
  journal that only grows, and it outlasts a crash. Each change of the site is a numbered revision. The site
  is the network, the device, its points, the fault rule and the time zone.
- **Release a command also when something around it fails.** The value still leaves the device when a service
  hangs, or when the store is slow, fails or gives no answer. It can come later than usual then. If the node
  crashes, or ends itself because a part hangs that it cannot go on without, the value stays on the device
  until the node runs again. The next start keeps it for the rest of its time or releases it, and sends no
  value a second time.
- **Start a failed service again,** and set it aside when it keeps failing. The API is never set aside: the
  node starts it again however often it fails. Only when every thread that it could run on hangs does it take
  a restart of the node. The fault rule and the commands in force go on meanwhile.
- **Check its clock** before it trusts the time of day.

**What it can't do yet**

- **It does not command real equipment.** It writes only to a device on its own machine, such as the simulated
  one. A device on a real network is only read. Commands to real equipment are planned for v0.6. No setting
  changes that in this version.
- **There is no sign-in,** so the API answers only on the machine itself. It is planned for v0.4.
- **There are no alarms, trends or web pages.** They are planned for v0.5.
- **It does not search a network for devices.** You write the one device and its points into a file. The
  search is planned for v0.3.

What comes next is in the [roadmap](README.md#roadmap), and how it is to work is in the
[design notes](docs/design/README.md).

**If you have v0.1**

- Release its commands and stop it, move its store file away, and put the new `program_key` into the node
  file. "Migration notes" has the steps.
- **Please move to v0.2.0.** It fixes a security problem of v0.1 that a program on the same machine could use.

### Migration notes

- Before you upgrade from v0.1: this version does not start on a node store that v0.1 wrote, and sends nothing then.
  Stop v0.1 and look for `claims_left=0` in its line `the node has stopped`. With another number, a value may still
  be on the equipment: start v0.1 again when the device answers, and stop it again. Without a number, such as after
  a crash, start v0.1 once more and stop it. If there is still none, look at every point in the `allow_list`. Then
  move the store file away, with its `-wal` and `-shm` files, before the first start of this version. Its claims
  with their history and its fault events go with it, so keep it to look back. The node never releases a value that
  is still in a slot then: the log names it in the line `a slot of the node holds a value without a claim`, but only
  on a point of the `allow_list` whose device answers. You release it on the device yourself. Follow the same steps
  with a store of a `development` build that this version refuses or cannot read (AIO-457) (AIO-462) (AIO-607)
  (AIO-621) (AIO-663).
- Never start v0.1 on a store that this version has made. v0.1 refuses it, but leaves an empty table in it, and then
  this version refuses it too. If that has happened, move this store away as well and start with a new one: the log
  names a value that is still in a slot, as above.
- To go back to v0.1, stop this version and look for `claims_left=0`, as above. After a crash start this version once
  more first, and stop it. Then move its store away, with its `-wal` and `-shm` files. Only then put the old store
  back, with its own `-wal` and `-shm` files if it has them, and the node file that v0.1 ran with. Never put the old
  store file beside the `-wal` file of any other store, such as that of this version: it can overwrite the old store,
  and v0.1 cannot start on it then.
  Keep a copy of the old node file: v0.1 starts only with its old `program_key`. It does not name a value on a point
  that only the newer file allowed (AIO-1285).
- Run `kelva-node --check` of this version on your node file before the first start. It refuses the old `program_key`
  of AHU-0039 under `[rule]` and prints the one to put there. It refuses an end of a `range` below -9007199254740991
  or above 9007199254740991, such as `[-3.4e38, 3.4e38]`: write the lowest and the highest value that the point can
  have, for a value outside them counts as bad. It refuses a `name`, a `device_fault_reason` or a `confirmed_by` that
  looks empty. The node now writes only to a device on loopback. A service manager should start the node again after
  exit code 3, and wait at least 5 minutes for a stop. In the log, the address of the API is now in the line `the API
  listens`, the lines `network` and `device` have `network` and `device` where they had `id`, and `a part has changed`
  takes the place of `started` (AIO-610) (AIO-1029).
- Whoever reads the API, in an answer or on the event stream, reads `last_sample.start` in place of
  `last_sample.boot`; its numbers begin at 1 in a new store, so do not compare them with a `boot` that was kept. Do
  not read `engine_message` of the reason `loading`, which has none any more, and take null for `session` of a rule.
  A client that refuses what it does not know has to take `table` in an `event_log` that is `unavailable` and in
  `last_error`, `stored_state` in `run`, the `not_evaluated` code `parked` with `because` and `engine_message`, the
  causes `panicked`, `restored` and `input_gap` in `began_because`, and the refusals `not_on_loopback` and
  `part_ended`. Read the events from the beginning again, without `after`: a place that was kept from v0.1 means
  nothing in a new store, and a number that was kept can pass over events without a sign. The `sequence` numbers of
  events no longer follow one another. A rule that is `parked` finds no fault until the node starts again, so do not
  show it as one that is about to begin (AIO-663) (AIO-457) (AIO-621) (AIO-687).

### Security

- The node writes only to devices on the loopback interface, such as the simulated one. A command to a point on any
  other device is refused with `not_on_loopback` and logged, and no setting turns that off. Such a device is read as
  before. A claim whose device is no longer on loopback stays open and is named in the log at the start. The node
  releases it once the device is on loopback again (AIO-536).
- **API:** The memory that the body of a request takes is bounded by the limit on its length, however the body arrives
  (AIO-1262).

### Added

- Watch the clock of the system: the node says in one place whether the time of day can be trusted and why, and
  records each change of that and each step of the clock in its journal. After a restart of the machine the node no
  longer releases every value at once. It waits up to 2 minutes for the clock to be trusted, and 10 minutes at most
  when the part that watches the clock hangs. A value then stays until its time is over if the clock is trusted and
  was trusted when the node took the command, and is released otherwise. A new write or a release goes ahead all the
  while. A battery-backed clock counts only when the clock chip agrees with the system clock within 30 minutes. A
  value can be held longer than it was granted, as on a box without a time server, but after a restart it never has
  more time left than it was first given (AIO-83).
- Keep the site's configuration as one stream of numbered revisions that are never written over. At each start the
  node publishes the site in its configuration file as the next revision when it has changed, runs by the newest one,
  and the log says what has changed and which revision is in force. A revision has a digest for every section and one
  over all of them, and one that somebody altered in the store is reported instead of read. The revisions alone cannot
  show a last revision that is removed together with its count, digests that somebody works out again, or an older
  copy of the whole store (AIO-110) (AIO-1029).
- The node stores the program of its fault rule, the revision of it and the binding to the points before the rule runs,
  with the journal entries `runtime.program.stored` and `runtime.binding.stored`. A start with the same rule and the same
  points adds nothing. A store that does not take them refuses the start, and so does one that another program keeps
  busy for more than 5 seconds. A binding that cannot be read is replaced by a new one, and a rule whose stored program
  cannot be read is parked with the new reason `program_unreadable` (AIO-282).
- The user guide can be published on GitHub Pages, by a workflow that a maintainer starts by hand
  (AIO-358).
- The user guide has a reference of the API: a page for each operation, one with every error code and one with
  every type. They are made from the OpenAPI document at each build. The document itself is there as a file,
  `openapi.json`, for API clients and generators (AIO-359).
- The log says how many bytes the node has written: its lines, the log file of its store, what it has moved from there into
  the database, and the last states of the fault rules. It also says how long each part of the node has held the store, and
  how long changes have waited for it. The lines come at the start, once an hour and at the end of a stop, and each number
  says whether it is counted, estimated or the most that it can be (AIO-394).
- The log says about how much memory the API takes: its open connections, the answers that wait on them, and what it has
  ready for its streams. The guide says how much the connections to the store can take, which have no line (AIO-394).
- The log says how much memory the fault rules, the points, the driver and the queue of the log take, how much the whole
  process has on Linux, and how much of that no part explains. The lines come at the start, once an hour and at the end of a
  stop, and say why when a number is not known (AIO-394).
- `kelva-bench-load --check` reads its simulated devices for the whole run, by polling and by subscription, and ends with
  the exit code 1 when a value was not the one that the seed gives, a point was not read, a subscription was refused or
  had not told the last value at the end, or a class did not change as often as the mix says. The daily run of CI checks
  each design load for a minute (AIO-395).
- `kelva-bench-load` serves the 100, 500 or 2,000 simulated BACnet devices of a design load, whose points change
  like those of a building. It writes where they answer for the readers, and reports what was due and made of each
  class and what it took of the machine itself. It is a tool of the bench and no part of the node (AIO-395).
- The log of the node has a line for each change that it makes: a write that is accepted, refused, sent, failed,
  released or over, and a fault event that is stored, each with its ids. A reason is in it with its first 64
  characters. A device that comes and goes has one line a second at most, and `held_back` counts the rest. `address` in
  `[api]` may have port 0 for any free port, and the new line `the API listens` has the address before the API answers
  anybody. The line `the node runs` no longer has it. The lines `network` and `device` name their id in `network` and
  `device`, which was `id`. The line of a write that is refused because its device is off loopback names the point and
  no longer the device (AIO-533).
- The guide lists the settings of the node, each with its default and its bounds, and says how to set the time zone of the
  site. Nobody can change a setting on a running node yet (AIO-549).
- The gate holds the crates to the layer order in `AGENTS.md`. Its lint part refuses a dependency
  on a crate in a layer above or between two services, any crate of the node but `kelva-base` in
  the `kelva` tool's build, and `kelva-base`'s simulated clock turned on outside
  `[dev-dependencies]`, so neither binary can ship a steppable clock. It also checks each crate on
  its own, so a crate that compiles only because another turns a feature on fails. See
  `docs/testing.md` (AIO-593).
- The release procedure is written down in `docs/release.md`: a preparation branch, the changelog
  assembled from its fragments, the release pull request into `main` merged with a merge commit, the
  ARM64 run and the tag on that merge commit, and `main` brought back into `development`. A tag is
  `vX.Y.Z`, the version in `Cargo.toml`, and a candidate's `vX.Y.Z-rc.N`; `v0.1` and its section stay
  as they are. `python3 scripts/changelog.py assemble --version X.Y.Z` writes the release's section
  and deletes the fragments it took, or with `--output` writes the result to a file and changes
  nothing. It refuses a version in another form, one that `Cargo.toml` does not name and one that is
  not newer than every section, and a write that fails leaves the changelog as it was.
  `check --no-fragments --version X.Y.Z`, the last check before a tag, fails while a fragment is left
  or while `Cargo.toml` or the newest section names another version. The gate runs the script's own
  tests (AIO-596).
- The gate's web part checks the npm licences of the web workspace and the guide. Every package
  must pass the licence list in `deny.toml`, except a build-only tool named in
  `npm-licences.toml` with its reason, which may also be under 0BSD, BlueOak-1.0.0, MPL-2.0,
  LGPL-3.0-or-later or CC-BY-4.0. A build with source maps, written outside `dist/`, refutes a
  build-only claim for any package whose code it holds. An unreadable lockfile fails (AIO-606).
- The gate's web part lints the web workspace and checks its formatting: `npm run lint` in `web/`
  runs ESLint with the TypeScript, React hooks and strict jsx-a11y rule sets, with no warning
  allowed, then `prettier --check`. `npm run format` rewrites the files (AIO-606).
- The node store has a journal: one append-only record for the whole node, in which each entry has a number, who
  acted, and a SHA-256 over all of it and over the hash of the entry before. Its first entries are the start and the
  stop of the node. A start has the versions of the node and of its engine, and says whether the run before it
  stopped, ended without notice, or that this is not known. A stop has its cause, the parts that did not stop in time,
  and how many values may still be on the equipment. A start whose entry cannot be stored does not run, and a stop
  waits up to 12 seconds for its own. The first start adds the tables `base_journal`, `base_journal_subject` and
  `base_service` to a store. The API shows only the fault events of the journal, and no page shows it yet (AIO-611).
- **CLI:** `kelva id new` takes the prefix `jn`, a journal, and the help lists it. The next start of a node gives the
  journal in its store such an id, in the new table `base_journal_identity`, and every later start keeps it. Inside
  the node the journal can be followed from the last entry that was read: a place in another journal is refused, and a
  damaged entry is named and holds back no other. The API shows only the fault events, by their number, and no page
  shows the journal yet (AIO-617).
- The node journal has an entry `runtime.scan.overran` when a thread that runs the fault rules has lost frames: when it
  has caught up, and also when it has been behind for a minute. Each thread has at most one entry a minute, and what the
  disk does not take goes into the next one. An entry `node.part.changed` says that it is late only when it waited while
  the disk refused one before it. The body of each kind of entry has a schema that is checked in (AIO-621).
- The check of the configuration file refuses a fault rule when its longest possible event would not fit into an entry of
  the node journal, and names the rule, the size and the cap. So no event is refused in the middle of a fault because it is
  too long. The size is worked out from the names of the inputs and outputs, with the longest value of each. The largest
  rule of the library needs less than a third of the room (AIO-621).
- The log says when the thread that runs the fault rules falls behind: `a scan thread fell behind`, with the number of
  frames that were lost and the longest delay. There is one line for each time that it does, when it has caught up, and
  one before that when it is behind for a minute. Frames that are lost while the machine is suspended do not count
  (AIO-661).
- The node tells systemd when it runs, and sends it a sign of life every second for as long as every part makes progress that
  it cannot go on without. A part that hangs, and a hang of what watches the parts, end these signs, so systemd can end a node
  that does not end itself. A start and a stop ask for the time that they need, so that systemd does not cut them off while
  values are released. A start that hangs at the clock of the system now says so, and no longer blames the disk (AIO-667).
- An orderly stop stores the last state of each fault rule, for the next start only. When another version of the engine
  stored the states, the first start after it has one entry in the journal that says so (AIO-684).
- **API:** `run.began_because` of a fault event can be `restored`, and so can `run_cause` of its entry in the journal: the
  rule goes on with what it remembered before a short stop of the node (AIO-685).
- After a planned stop and the next start of the node, `last_evaluated_at` of a fault rule has the time at which the rule last
  said `fault` or `clear`. Until now it had only what the last event says. It still has that after a loss of power or a kill,
  and when a stop leaves no entry. The event recorder stores the time as the last thing that it does, in an entry
  `faults.rule.stopped` of the node journal, which is no fault event. In most cases the log says why there is none
  (AIO-687).
- **API:** After a start of the node, the events of a fault rule say what became of the state that the last stop had stored:
  `run.stored_state` has the code `restored`, or why the rule started fresh, such as `gap_too_long`, `other_instance` after a
  change in the configuration file, or `damaged`. `gap_ms` in it says how long it was from the last run before the stop to the
  next moment at which the rule could go on, where that counted. The entry in the journal has the same in `stored_state` and
  `stored_state_gap_ns` (AIO-687).
- A fault rule starts fresh when it had no new reading of an input for longer than the input may be silent. Events and
  the API give the new cause `input_gap` for it. After a lost subscription or a step of the clock a rule also waits for
  a new reading of each input concerned. The node tells the rules of each step forward of its clock;
  nothing finds a lost subscription yet (AIO-692).
- A fault rule that finds that time went back, which should never happen, starts fresh with `clock_step` once its inputs
  were read again, and the log has an error with its name. The first time after a start of the node every other rule does
  the same. A rule that finds it twice within an hour is parked as `clock_out_of_range` (AIO-692).
- A part of the node that keeps changing its state has at most one entry `node.part.changed` a minute in the node
  journal. It has the state that holds then, and `held_back` says how many changes were held back since the entry
  before it. The change that it tells of can be one of them. A part that ends without being asked, or is parked, has
  its entry at once. The exceptions have one entry an hour from the fourth time in an hour on: the API when it keeps
  failing, and the state writer or the event recorder when a hanging disk gets it replaced again and again (AIO-744)
  (AIO-1114).
- The node notices when one of its own parts hangs. A part that has not moved for 10 seconds, or for 30 seconds for
  the API, the loader, the state writer and the event recorder, is `stalled`, and `running` again when it goes on. A
  machine that slept and a slow device make no part `stalled`. Each change of a part has the log line `a part has
  changed` with `part`, `before`, `after` and `cause`, in place of the line `started`. The node journal has an entry
  of the new kind `node.part.changed` when a part hangs, goes on after that, or ends without being asked. When what
  watches the parts fails, the node ends itself with exit code 3 (AIO-744).
- When the disk does not take an entry `node.part.changed`, the node writes another one a minute later, with the state
  that the part has then, until the journal has it. `before` goes on from the entry of the part that is stored, and
  `held_back` also counts the changes that a refused entry was to have, but never the end of a part. The log says once
  that the journal misses a change of a part, and once that it has the state again (AIO-745).
- Start the part that builds the engines of the fault rules again in place when it panics, hangs or ends, after a
  wait that doubles from one second. A fourth failure in ten minutes parks it, as do two of its threads that hang at
  once, and the node goes on with every rule that runs. A rule whose program hung it is parked with the reason
  `engine_build_stalled` when it next has to start fresh (AIO-756).
- **CLI:** `kelva-node --check` also says what a start with the file would change of the site, in the words that the log of
  the start has. It ends with 1 when the site or the store would refuse the start, with the reason and what to do. It reads
  the store beside a node that runs and changes nothing that is stored. Run it as the user that runs the node or as root: any
  other user learns that it has not looked into the store. When the file of the store is empty or gone and its log is still
  there, the check says that no node may start with it. It reads only the site: it does not compare the allow list, the
  level table and the commands per minute, and does not see damage elsewhere in the store (AIO-1029).
- The journal has an entry, `node.file_authority.changed`, at each start whose node file has another allow list, level
  table or limit of commands per minute than the start before. It has the digest of the file, and of each of the three what
  it was and what it is now: digests of the list and of the table, and the number. The node goes by none of them before the
  entry is stored, and a store that does not take it refuses the start (AIO-1029).
- The node file can name the site's time zone with `time_zone` in the table `[site]`, by its IANA name. Without it a
  new site has UTC, never the zone that the machine is set to, and a site that has a zone keeps it. The node takes the
  rules from the operating system or from its own copy, whichever is newer, and says in the log and in the journal
  (`node.zone_data.changed`) which copy and which release count. `kelva-node --check` reads the zone files of the
  machine on which it runs, so run it on the machine that the node is for (AIO-1038).
- Add the first equipment parts as assets: 43 pieces in 3D and 18 flat symbols for air handlers,
  terminal units, fan coils, energy recovery, exhaust fans and their controls, under the licence of
  the repository. No page draws them yet (AIO-1061).
- Add the equipment parts of rooftop units, heat pumps and the water plant as assets, and sheet
  metal casings to stand a unit in: 104 pieces in 3D and 23 flat symbols, under the licence of the
  repository. No page draws them yet (AIO-1061).
- The log says how much of its life the eMMC with the store has used, as of the last start of the machine, and warns each hour
  when it is nearly worn out. For any other disk it says why there are no figures. It also counts for each scan thread how
  late the frames of the fault rules started (AIO-1100).
- The log says how often the node has started within an hour, and warns when it was three times or more, at the start and for
  as long as the run is less than an hour old. The hour is measured by the boot clock alone, so a wrong time of day changes
  nothing, and time for which the machine was off counts as none (AIO-1100).
- Bring the API back after a failure, however often it fails: the node goes on with its values and starts another
  one on the same port, after a wait of a minute at most. One that hangs is given up after 30 seconds. While the
  disk does not answer or another program has the port, no API can start, and the next one comes after that. The one
  before begins no further write, and its streams end. Only when every thread that the API could run on hangs does
  it take a restart of the node to have it back. Before, the node stopped when the API ended, and an API that hung
  stayed away until the next start (AIO-1114).
- Say in the log when the API or a request to it hangs in a way that nobody can end, and when that is over (AIO-1114).
- Start the event recorder again in place when it panics, hangs or ends, with the fault events that waited: each of
  them is stored once, and the fault rules and the claims go on. A fourth failure in ten minutes parks it. So do two
  of its threads that hang at once, and a second change in ten minutes that held the store for more than two seconds
  by its own doing. A slow disk is no such failure: the recorder waits up to a minute before it tries again, so a
  fault event can reach the store that much later. Only when a call to the disk takes longer than thirty seconds is
  the recorder replaced, after a wait that doubles each time, up to a minute, and that does not count for the four
  (AIO-1115).
- The gate refuses a design note that the index of the notes does not link, and a link into the notes that leads to
  no file.
- Kelva has a logo: three blocks for the controllers a building already has, and a chevron beside them. The user guide
  shows it in its header and in the browser's tab, with an icon for each section of its sidebar, and the README opens
  with it. The web workspace shows it too; it is still a placeholder that the node does not serve.

### Changed

- **API:** The OpenAPI document names its server, with the address and port of the node as a variable. It groups the
  operations by tags, and it says that no operation asks for a sign-in yet. It gives the priority of a claim as 1 to
  16, and it says what the two error codes mean that a request gets when it reaches no operation (AIO-359).
- **Breaking (API):** A sample says which start of the node took it in: `last_sample.start` takes the place
  of `last_sample.boot`. The number is kept in the node store. It begins at 1 and is higher at each start,
  also after a kill or after the clock was set back; before, it was the time of day of the start. A store that
  was restored from a copy goes on from the copy's number. A node that cannot store its number does not start.
  A table of the store that is not as this version makes it is refused by its name at the start, before
  anything is written, whichever part it belongs to. While the node runs the tables are not compared, but when
  a statement fails or a row cannot be read because somebody changed one, the answers name it: `table` stands
  beside `cause` in `event_log` and in a rule's `last_error`, with the cause `wrong_file` where it was `failed`,
  and the text of a refused question or command has the name too. A command whose key belongs to a claim in
  such a table is refused with `storage_failed` and `same_key`, where it was `earlier_claim_unreadable` and
  `new_key`: the same key gives the claim again once the table is put right (AIO-457).
- **Breaking (format):** The first answer of a fault rule can come up to one period of the rule later after
  a start. A rule runs at a fixed place in its period, which follows from the rule and its equipment, so that
  the rules of one period do not all run in the same second. The place is the same after a restart of the node
  and with a new revision of the rule. Until the first run the API says `no_frame_yet`, as before. The 5
  minutes after which a rule without a value is `unable_to_start` count from its first run. Each fault event
  in the store has the place, in milliseconds (AIO-462).
- **CLI:** `kelva-node --check` says that the level table is confirmed, and no longer by whom. When a service runs the
  check, its output goes to the system journal, and no person's name belongs there (AIO-473).
- The line of the log with which the node ends itself says of the core of the node and of its services apart whether
  they still ran anything, and how late they were, in `core_runtime_answers`, `service_runtime_answers`,
  `core_runtime_late_ms` and `service_runtime_late_ms`. When everything that commands the equipment hung, and not one
  part, the line names it as `core_runtime` (AIO-539).
- The API has threads of its own. However many requests it gets, and even when each of its threads hangs, the node
  goes on reading the equipment, ends each write on time and stops when it is asked to. When every one of those
  threads has hung, no new API can start: the log says so after 30 seconds, and a restart of the node brings it back
  (AIO-539).
- The recorder of the fault events cannot keep the node store from the commands: a change of it that has the store for
  longer than two seconds is ended and leaves nothing behind, and the event is stored at a later try. The wait for the
  store and the last step, in which the disk takes the change, do not count for that. A command that comes meanwhile
  is refused after 0.8 seconds, and a release still goes to the device. `session` of a rule in the API is `null` until
  the recorder has the store. The log says which part of the node has held the store for more than two seconds, or
  that a program outside of it has. A stop gives the recorder 15 seconds for what waits (AIO-540).
- The node's test suites give the same answer when the gate runs as root, as in a container: each
  test that starts the node starts it as user 65534 with no supplementary group, and a new test
  proves that the node, started as root, ends with 1 and opens no store. The gate's closing report
  says whether that refusal was tested, which it is only when the gate runs as root. See
  `docs/testing.md` (AIO-584).
- CI runs the gate on every push to `main` as well as `development`, so the commit a release merge
  leaves on `main` has its own `CI OK`, and a pushed merge commit runs every lane. `main` and
  `development` both take a change only through a pull request, require `CI OK` on an up-to-date
  branch and refuse force pushes and deletion,
  and a release tag (`v*`) cannot be moved or deleted. While these settings stand they bind
  everyone, the owner's account included. See `docs/testing.md` (AIO-590).
- The release build of the node and the `kelva` tool keeps integer overflow checks on, so an
  overflow panics in the field as it does in the tests instead of wrapping into a wrong value. It
  unwinds on a panic and leaves debug assertions off, each for a reason given in `Cargo.toml`. The
  gate's lint part now builds both binaries in that profile with warnings denied, so CI compiles
  the build a release ships. See `docs/testing.md` (AIO-591).
- One Node release, 22.24.0, is pinned in `.node-version` at the repository root, and CI installs
  it for the web workspace and the guide. Both workspaces' `engines` floor is that release, and
  each workspace's `.npmrc` sets `engine-strict`, so npm refuses to install under an older one. The
  gate names a different running release and carries on (AIO-606).
- **Breaking (config):** The node runs AHU-0039 of library v0.3.1 on engine 0.13.0. The logic of the rule is
  the same, but its program has a new key, so a node file with the old `program_key` is refused. A fault
  event carries the new key, content id and engine version (AIO-610).
- **Breaking (format):** Each fault event is an entry `faults.rule.answered` of the node journal, in one order with all
  that the node records, and says whether it was recorded late. The table `faults_event` is gone, and
  `faults_newest_event` names the newest event of each rule and equipment. The `sequence` of an event is the number of
  its entry, so numbers are left out between events. An event on a damaged page of the store no longer keeps a client
  from those behind it, and one that is too long for the journal is given up with a line in the log (AIO-621).
- **API:** A run that begins after a late frame, when no frame was missed between, now says that it began
  because of `frame_late`. It said `frame_missed`. The node now judges whether a frame follows the one before
  it with the engine's own tracker, `oce-cadence`, in place of a stand-in. What a fault rule answers, and
  when, is as before. A rule whose clock leaves the engine's cadence stops until the node starts again: each
  frame says so, and the log says it once (AIO-625).
- **Breaking (API):** A fault rule that panics ends neither its thread nor another rule: it starts fresh, and is parked
  after a second panic within an hour. `not_evaluated` has a new reason for it, with the code `parked`, and `because`
  says why. A rule for whose time the engine has no place, because the clock is wrong, is parked too; before, it said
  `engine_refused` in each frame. A run can begin because of `panicked`. The reason `loading` no longer has an
  `engine_message`: a rule whose engine cannot be built is parked at once and has the text there. `inputs` of an event
  can be shorter than the inputs of the rule, or empty, when the rule panicked or is parked (AIO-663).
- **Breaking (format):** `not_running` of a fault event in the store takes only words from a closed list, with five
  new ones that say why a rule is parked (AIO-663).
- A fault rule goes on with what it remembered when the node was stopped in order and is back before the next run of the
  rule is due. Its first run after that says `not_evaluated` with the reason `restarted`, and the next one can say `fault`
  or `clear` again. After a longer stop, a crash or a gap that nobody can measure it starts fresh, as before. So it
  does when one of its points was given another object or another device, but not for a new address or name (AIO-685).
- The node sees that a write or a release hangs by each call to the device, which may take 15 seconds, and not by the
  whole order. A part that hangs in a call is `stalled` after about 25 seconds. A slow device makes no part `stalled`,
  and neither does a disk that refuses several records in a row (AIO-758).
- The node ends itself at once with the new exit code 3 when it cannot go on: when the driver, command authority, the
  collection or a scan thread hangs for 10 seconds, when one of the last three fails, and when a stop does not come to
  its end. Its values stay on the equipment, and the next start takes care of them, so let your service manager start
  the node again after exit code 3. A part that hangs no longer holds up a stop that you asked for. A BACnet/IP port
  that takes the system longer than 10 seconds to open is `down`, and the node tries it again (AIO-758).
- The guide says why this version sends no command to a real device, that it does not check its store by itself, and how to
  undo a change of the node file (AIO-761).
- **Breaking (config):** The check of the node file refuses what no row of a site configuration can hold: a number of a
  `range` below -9007199254740991 or above 9007199254740991, and a name, a reason or a `confirmed_by` in which nobody can
  see anything (AIO-1029).
- A command no longer waits behind the bulk work of the node: what the node has to store for it goes ahead of all
  else, and waits for one change that is under way at most. When the node store is busy for longer than 0.8 seconds
  the command is refused with `storage_failed`, and `retry_after_s` is 1: the next command is tried at once, where the
  node took none for a second or more before. A release does not wait for a slow disk to store its end. One that is
  due alone, with no write under way, is delayed by just under 2 s at most, and the last of many that are due together
  by longer. `is_recorded` is `false` until such an end is stored, and a restart before that can forget the release.
  After an error of the disk the node opens the store again by itself. The node moves the log of the store into the
  database beside its other work, and has log lines for when that fails or takes longer than a minute. The settings of
  the store keep a changed file from doing more than its tables do (AIO-1042).
- **API:** What has ended or was given up commands nothing any more. A command that the node has not begun when its API
  is over sends nothing, also when it waits in the line or comes free during a stop. The ledger and the log have it as
  refused by the new rule `part_ended`. Its caller may get `outcome_unknown` or no answer, and can safely send the same
  command with the same key again once the API runs. A release always goes through (AIO-1111).
- Before v0.12 only v0.5.2 gets patches. A defect in any other version, this one included, is fixed in the next
  version (AIO-1168).
- The project goes by Kelva BMS in public. The repository, the guide's address and any package on a public
  registry are named `kelva-bms`; the `kelva` tool, the crates, the Debian packages and the paths on a node
  keep their names.
- The licence files name Aionforge Labs Inc. as the copyright holder, and so do the README and the
  crates' metadata. The terms stay `MIT OR Apache-2.0`.
- Shorten the path rules in `.claude/rules/` to what binds existing code and the next releases, with
  a table that names the note for each later part, and split the platform rule by path. The gate
  refuses a path rule over 12 KiB.
- The README is written for the people who run, integrate or choose a building automation system. It says what runs
  today and which version comes next, leads into the user guide on the web, and says that each version is to be
  proven against simulated equipment.

### Fixed

- The log goes on telling how the node is while a request hangs in the driver. Before, it said nothing more of
  any part until the driver came free (AIO-539).
- **API:** While the node runs, a repeat of a command with the same key and the same body is answered from its open
  claim at once. It no longer waits behind a slow device's write or counts for the minute, so the caller can always
  learn the id of a write that may be in force. Another body under the key still waits, counts and is refused with
  `key_of_another_request`. While the node stops, a repeat is refused as any command is (AIO-582).
- A fault rule whose engine answers with more or fewer outputs than its program has, or with an output
  of another type than at load, now gives a refused frame that names the output and what came, and the
  next frame starts fresh. Before, the runtime could read such an answer in part, even as a clear
  answer, or panic the scan thread and stop the node. The workspace lints now also refuse `expect`,
  `panic!` and `unreachable!` outside tests, and each production site that stays says why (AIO-586).
- After a write, the BACnet driver hands what it read back of the slot to the point as an ordinary
  sample, with the device's flags and unit and the time at which that read began, so the point shows the
  new value without waiting for the next poll. When `apply` returns, the stream of every point collected
  at that place holds that sample or a newer one, or its reader has taken it; the latest-value table
  judges it like any other sample and refuses it when it already holds something newer. The flags come in
  one more request after the read back, together with the device's name: three requests on a device that
  reads one property at a time. Nothing is handed on, and no such request is sent, when that read did not
  confirm the device, to a point that is down, not read yet or not watched, or while anything newer is
  known of the device; nothing is handed on either when the flags do not come. A down mark the driver
  tells later is not dated before that sample, so another device that a scan found meanwhile still takes
  the point down. A release reads back for command authority alone and sends exactly the requests it sent
  before, so a mass release keeps its pace; the value it leaves comes with the next regular read. What
  command authority is told of an order is unchanged (AIO-595).
- **Breaking (format):** A release that the device does not carry out is marked abandoned after 24 hours
  even when the node starts anew in between. Before, the day began again at every start, so a node that
  restarted more than once a day never listed the claim for a person. The claim ledger now stores how long
  the end has been under way, counted on the boot clock with the boot id, at each try and about every 10
  minutes while nothing is tried, but not while the disk fails. A start in the same boot counts the time the
  node was down. A start in a new boot counts on from what was stored, so the mark may come about 10 minutes
  late beside the time the machine was off, and later after a disk failure, but never early. The civil clock
  is never read, so a clock set forward marks nothing early. The release is still retried after the mark
  (AIO-607).
- When somebody emptied the file of the store while the node ran, everything that was stored could be lost at the next look
  into it, such as at a restart of the API. The node now leaves the log beside the file alone, and writes back what is in it
  when it stops (AIO-1100).
- When a fault rule had just given a new answer, the state of the event log could say for a moment that every event was
  stored, while the newest one was not. The answer and the count of the events that wait now change together (AIO-1146).
- **API:** A claim whose row in the store says that it is shadowed by a priority outside 1 to 16 is a claim that cannot
  be read (`unreadable_claim`). Before, the API answered with that number, which BACnet does not have. Only a damaged or
  altered store has such a row (AIO-1147).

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

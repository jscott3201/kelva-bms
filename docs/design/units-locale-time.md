# Kelva units, locale and time (AIO-408)

Exported on 2026-12-20 from the note accepted on 2026-12-19 (AIO-408). This file is now the source: amend it by pull request.

Kelva stores every number in the unit the point has and every time as a UTC instant, and converts only at the edge where a person or a caller reads it. Most of that is already decided across nine accepted notes; this note gathers it in one place, fills the parts no note owns, and lists 15 gaps and conflicts found on the way.

**Already decided and kept:** the site’s units of display with a per-person override, English first with every string in a catalogue, one IANA time zone per site, every time shown in site time, storage in UTC, rollups in local time with 23 and 25 hour days, schedules looked up by local time, frames on the monotonic clock, one clock trust gate.

**New in this note:** one unit register shared with the engine’s spellings and QUDT identities; a difference flag, because QUDT has no temperature difference unit; a site locale setting beside units; fixed, unlocalised export formats; the workspace takes zone offsets from the node, not from the browser; a clock port built on a clock that counts suspend time, which also finds a hypervisor’s pause (AIO-361); leap seconds smeared by chrony and never seen by Kelva.

**Owner questions:** five, all decided on 19 December as recommended, listed at the end. The owner accepted the note on 19 December. Design only: nothing is built.

**Since acceptance.** The lost-time rule for a paused virtual machine was refined after this note, with the note on engine time and outages: [runtime-host.md](runtime-host.md) (“Lost time”) and the command authority rules now hold it, and where they differ from the section below on leases and deadlines, they win. The clock port (AIO-244) has merged on the boot clock. Lost-time handling and the virtual machine refusal (AIO-361, AIO-405, AIO-406) moved to v0.6 on 2026-12-20 (owner), because real equipment is first written at the pilot.

## Units

A value is held in the unit its point has, with that unit recorded, and is converted only where it crosses into a program, a person or an export. Nothing normalises a site to SI or to US customary units on the way in (driver binding note, accepted).

### One unit register

`kelva-points` keeps one closed register of units. Each entry carries the identities every neighbour uses, so no layer keeps its own list.

| Field | Example (supply air temperature) | Why |
| --- | --- | --- |
| Identity | QUDT unit local name at the vocabulary pack’s pin, QUDT 3.3.0: `DEG_F` | The ontology, the library dictionaries (`qudt_unit`) and the engine’s QUDT table already use it |
| Difference flag | Absolute, or difference | QUDT 3.3.0 names no unit for a temperature difference, so `DEG_F` alone cannot say which (checked: no unit there carries the TemperatureDifference quantity kind) |
| Engine spelling | `degF`, or `degF_delta` for a difference | The engine’s own strings (`oce_api::QUDT_UNITS`, the `units/v1` table in `oce-verify`) |
| BACnet codes | 64 degrees-fahrenheit; 120 delta-degrees-fahrenheit | Import maps device units to the register |
| Haystack name | `°F` | Haystack’s unit database |
| Quantity kind | Temperature, or TemperatureDifference | The site model’s point meaning and history series (AIO-291) |
| Display symbol and precision | °F, 0.1 | The workspace |

A point whose class is a difference (a setpoint adjustment, a deadband, an approach) gets the difference flag from its meaning in the site model. A device unit code alone never sets it.

### Conversion rules

1. **Same numbers as the engine.** Conversions run in `f64` with the constants and order of the engine’s `units/v1` table (NIST SP 811 and SP 330 sources, divide rather than multiply by a reciprocal). Every pair both tables hold has a golden test that the results are bit-identical, so a commissioning comparison in the engine and a reading in the node never disagree in the last digit.
2. **Kelva’s register is a superset.** It adds what buildings report and the engine table lacks: Btu/h, tons of refrigeration, kWh, therms, gallons, psi, ft/min, ppm and so on. An unlisted pair is refused with a typed error, never passed through.
3. **Absolute and difference never convert into each other.** 2 °F as a reading is 256.48 K; 2 °F as a difference is 1.11 K. Every deadband, deviation limit, setpoint adjustment, hysteresis and rate of change is stored as a difference, in the difference counterpart of its point’s unit.
4. **Percent to fraction is a conversion.** Devices report 0 to 100 %; library routines take a fraction from 0 to 1 at every Real boundary (library schema rule RB-3). The binding names the `% → 1` step like any other, and a binding without it is refused by the unit check.
5. **Stored values are never rounded.** A value a person types in display units is converted to the point’s unit before the node plans the write, and the plan shows both. The write goes out in the device’s type (a BACnet REAL is 32-bit), so the read-back check compares within that type’s rounding.
6. **Missing stays missing.** A NaN or a missing value passes through unchanged; a finite value whose conversion is not finite is refused.

### Where conversion happens

| Layer | What it does with units |
| --- | --- |
| Driver | Maps the protocol’s unit code to a register entry. Never converts a value. Modbus units come from the device profile |
| Point and latest-value table | Holds the value in the point’s own unit |
| Binding to a program | Converts point unit to the program’s declared unit (`K`, `Pa`, `m3/s`, `1`). The engine reads no unit at run time and converts nothing; CDL programs are in SI base units |
| History | Stores in the point’s unit. A unit change on the point starts a new series epoch (histories note) |
| Alarms, gates, node-held ranges, schedule values | Stored in the point’s unit, differences in the difference unit |
| API and agents | Values in the point’s unit with the unit’s identity beside them; a display conversion only when the caller asks for it (decided, owner question 1) |
| Workspace | Converts to the person’s display system for showing, and back for typing |
| Exports and reports | Each column states its unit; converted to a display system only when the request asks |

### Display systems

The first release offers two display systems, SI and US customary, as the operator workspace note decided: a site default with a per-person override, and a few per-quantity choices (°C or °F; L/s, m³/h or cfm; Pa or inH₂O). Display precision comes from a default per unit (0.1 for temperatures, 0.01 for inH₂O, whole numbers for Pa, cfm and percent) and may be set per point. A BACnet object’s Resolution property is evidence for that, never a rule.

Energy and emissions follow one rule regardless of display system (decided, owner question 4): each carrier shows in its billing unit (kWh, therms, gallons), site totals in kWh or kBtu by site setting, and emissions always in kg or t CO₂e. Cost shows in the site’s currency, an ISO 4217 code set once per site.

The ontology carries units as data only. Brick points take QUDT units and quantity kinds; the extension adds nothing here. The library ships SI at routine boundaries and dictionaries in metric display units, so a US customary site converts at every binding: that path is the one most tests must cover.

## Locale

The first release ships in English, with every workspace string in a catalogue so a translation is a file (operator workspace note, decided). What was missing is a home for the locale itself: it becomes a site setting beside the units, overridable per person.

### Site settings and personal overrides

| Setting | Site default | Person may override | Source |
| --- | --- | --- | --- |
| Time zone | One IANA zone, set at install | No: everyone sees site time | Schedules note |
| Units of display | SI or US customary, per-quantity choices | Yes | Workspace note |
| Locale (BCP 47, such as `en-US`) | Chosen at install | Yes | New |
| Clock, 12 or 24 hour | Follows the locale | Yes | Decided, owner question 2 |
| First day of the week | Follows the locale | No | New; week rollups and charts need one answer per site |
| Fiscal year start, billing periods | Site setting, meter facts | No | Energy note |
| Currency (ISO 4217) | Set at install | No | New |
| Language | English | Yes, once a second catalogue exists | Workspace note |

These live in the `node` settings section of the configuration note (AIO-17), which today lists site name, time zone, units of display and backup schedule.

### Formats in the workspace

- Numbers, dates and times are formatted with the browser’s `Intl` in the person’s locale. React Aria Components, the decided component base, takes the locale too.
- **A typed number is parsed in the person’s locale, and the plan shows what was understood.** “1,5” is one and a half in `de-DE` and fifteen in `en-US`. The write plan already shows the value in both units before the person confirms; it shows the parsed number, never the typed text.
- Catalogues use Lingui (6.13.0, MIT) with plural rules. From v0.2 a pseudo-locale runs in the tests: accented, 30 % longer strings catch any text that is not in a catalogue and any layout that breaks when words grow.
- Right-to-left layout is not in the first release (decided).

### Text the node makes

The node returns data and stable codes, not sentences, so a client can word them in any language.

- API errors carry a stable code and an English detail (RFC 9457, API note). Clients translate the code.
- Reports and the journal summary are typed documents; the workspace words them.
- What the node must word itself (an email, a phone notification, the subject line of an alarm) is rendered per recipient: that person’s language, units and clock, in site time with the zone named. Webhooks and work items carry JSON fields and no locale.
- Text from the site and from devices is shown as written. BACnet strings are decoded from their declared character set into UTF-8; bytes that do not decode are replaced and the point is flagged, never dropped.

### Exports

CSV and JSON exports have one fixed format whatever the locale: a full stop for the decimal, no thousands separator, UTF-8, RFC 3339 times with their offset plus a UTC column, the unit in each column header and the zone and zone data version in the file’s header lines. A file that a script reads must not change shape with the reader’s language. A spreadsheet export formatted for a locale is later work.

### The guide, the CLI and the terminal screens

The guide stays English in the first release. Its Starlight configuration names English as the root locale now, so a later language adds a folder without moving any page’s address. Guide examples give both systems, “21 °C (70 °F)”. The `kelva` CLI and the console screens are English; their JSON output is unlocalised with UTC times, and their tables show site time with the zone.

## Time

Kelva records one timeline, UTC instants in POSIX seconds, and times its own work on a monotonic clock that keeps counting while the machine sleeps. Local time is worked out from those two at the edge, by the node, from one zone database, and is never the only record of when something happened.

### Three clocks

| Clock | What it is | Used for |
| --- | --- | --- |
| Monotonic | Linux `CLOCK_BOOTTIME`: never steps, and counts time the machine spent suspended. Rust’s `std::time::Instant` does not count suspend on Linux or macOS, so the clock port must not be built on it (engine lead, 19 December) | Frames, alarm delays, command leases, override and shelve durations, timeouts, sample age, heartbeats |
| Wall | UTC as the operating system keeps it, disciplined by chrony; read with the boot counter and a sequence number | Stamps on samples, journal records, alarms, events, claims and demand events |
| Civil | Site local time: wall time plus the zone rules of the site’s IANA zone | Schedule lookups, day, week, month and billing buckets, report periods, everything shown to a person |

The clock port (AIO-244, in progress) gives monotonic and wall time from one sample. It gives no local time: local time comes from a zone value (site zone plus rules version) that services receive at construction, so the bench can run a site in any zone. A daylight saving change is not a clock jump; in the port’s terms nothing happens at all.

The engine lead’s frame timing work (engine PR #1256) adds three rules for the runtime host: start a new continuity tracker after every restart, so the first frame reads “not continuous”; use the boot clock above; after a detected clock loss, read the time again before using it.

### Zone rules

One zone database answers for the whole node, and its version is recorded in every schedule evaluation record, report header and export. The current IANA release is 2026f, published 27 October 2026; it changed Cuba’s rules five days before a fall-back that no longer happens. Short notice like that is normal, so at start the node uses whichever is newer, the operating system’s zone files or the copy bundled in the Kelva release, and records which (decided, owner question 3).

The workspace never uses the browser’s own zone data for a time it shows. A browser may carry older rules than the node, and the screen would then disagree with the schedule that runs the building. The node sends the UTC offset (or the transitions within the window a chart shows) with each response, and the browser’s `Intl` formats only the digits and words. Abbreviations come from the node too, with the offset on hover, since “CST” names more than one zone.

Every current offset in the database is a whole number of 15-minute steps (Nepal +5:45 and Chatham +12:45 included), which is why 15-minute UTC energy intervals fit inside local hours. A test checks that over the bundled data, so a future zone that breaks it fails the build instead of splitting intervals.

Changing a site’s zone is a journaled site setting change. Stored records do not move, since they are UTC. Rollups are recomputed in the new zone; an energy month already sealed is revised with a reason, as the energy note decided.

### Daylight saving gaps and overlaps

| Where | Clocks go forward (a local hour is skipped) | Clocks go back (a local hour repeats) |
| --- | --- | --- |
| Schedules (decided) | An entry in the skipped hour takes effect at the first instant after it; saving such an entry warns | An entry in the repeated hour applies twice; the value before it returns for the second pass |
| A time a person types (override end, shelve until, maintenance end, report start, “since yesterday 17:00”) | Refused, with the first valid time offered | The picker asks which one, showing both with their offsets |
| A duration a person gives (override for 4 hours, shelve for 8) | Runs on the monotonic clock: 4 real hours. The end is shown in site time, so it may read “ends 05:00” after starting at 00:00 | The same; the end may read 3 hours on the wall clock |
| Histories | Stored in UTC; a local day has 23 hours; a day is sealed by UTC day (decided) | A local day has 25 hours; hourly tables show two 01:00 rows, each labelled with its offset |
| Energy | 15-minute UTC intervals; a local day of 92 intervals, a month of 743 hours | 100 intervals, 745 hours; billing periods and degree days use local dates |
| Alarms and the journal | Delays on the monotonic clock; order by sequence number; quiet hours are a Boolean schedule (decided) | The same; times in the repeated hour are shown with their offset |
| Reports | Periods are local dates; the header names the zone and its data version; a short day is called out | A long day is called out |
| Demand response | OpenADR events and intervals are UTC with ISO 8601 durations; billing periods turn over in local time (decided) | The same |
| Engine programs | Run on frames, which no wall or local clock reaches. `CalendarTime` and `CivilTime` read model time with zone 0, so deployments that use them are labelled calendar-origin; time of day reaches a program through schedule points (decided) | The same |
| Imports and device logs | A local time with no offset that falls in the gap is refused with a reason | A local time in the repeated hour is placed by the source’s own order (a BACnet log record’s sequence number, a file’s row order) and marked ambiguous when the order cannot place it |

Field devices keep their own local clocks. BACnet Trend Log records carry the device’s local date and time with no offset, so the backfill (AIO-133) converts them with the device’s UTC\_Offset (minutes west of UTC) and Daylight\_Savings\_Status read beside them. The drift check (AIO-84) also compares the device’s daylight saving status with the site zone, which finds controllers still running old built-in rules. Where a person opts a device into time sync (decided), the node sends UTC time synchronisation when the device supports it and local otherwise. Green Button files carry UTC with an offset; a utility CSV in local time needs its zone named at import.

### Leap seconds

Kelva never sees a leap second. Its wall time is POSIX, where every day has 86,400 seconds, and the install guide sets chrony to slew a leap second away (`leapsecmode slew`, about 12 seconds of correction on Linux) instead of stepping or repeating a second. The monotonic clock is never touched. Every parser of outside time (RFC 3339, OpenADR, device dates) accepts a second of 60 and reads it as the last instant of second 59, with a test for each; a negative leap second, which skips 23:59:59, needs nothing further.

The risk is shrinking anyway. TAI−UTC has been 37 s since 1 January 2017, IERS Bulletin C 72 (6 July 2026) announced none for the end of December 2026, and the 2026f zone release says leap second tables no longer expire because no more will be added. A report that the 2026 CGPM fixed continuous UTC from 2027 comes from a secondary source and was not checked against BIPM; the design does not depend on it.

### Clock trust and steps

Nothing here changes the accepted rules: one clock trust gate (AIO-83) read from the operating system’s sync state; chrony with authenticated time (NTS) where the source offers it; schedules hold 60 minutes and then release when the clock is untrusted; leased claims release at a restart with an untrusted clock, Schedule claims excepted; a backward step over 2 seconds is a recorded clock event; sequence numbers, not wall times, order records. The boot clock adds one case: a suspended or paused machine resumes with its leases and delays already counted down by the time it was away, instead of extending them.

### A paused virtual machine (AIO-361)

The runtime host note says a suspended virtual machine is seen as a gap. That holds when the guest’s own operating system suspends, because the boot clock counts it. It does not hold when the hypervisor pauses the guest: no guest clock runs. In the build lead’s test a QEMU guest’s boot clock counted 3 seconds while 23 passed on the host. After an hour’s pause, old values would read as fresh, leases would not have lapsed and no frame would be missed.

The design settles it in three parts.

1. **Lost time is found by the wall clock.** The clock port compares each sample’s wall and boot clock advance. When wall time moves forward by more than a limit (default 2 seconds, a site setting) that the boot clock did not see, the port reports *time lost* with the amount. A person setting the clock forward triggers it too, which errs on the safe side. This is the build lead’s suggested answer, taken as is.
2. **Lost time is treated as a gap everywhere.** Every value in the latest-value table becomes stale until it is read again, since its age can no longer be known; an unknown age means a value is not usable (the build lead’s rule for AIO-67). Every frame tracker reads “not continuous”, and an instance starts fresh when the loss is longer than its fresh-start limit. Each lease and timed override also carries a wall-clock deadline beside its boot clock deadline, and ends at whichever comes first, so a pause shortens a lease and never lengthens it. Alarm delays restart from the next read. The journal records a clock event with the amount.
3. **A virtual machine must be able to tell.** The wall clock is corrected after a pause only if something corrects it at once. The install guide’s profile for a virtual machine adds a host time reference (the KVM PTP clock as a chrony reference clock, or the hypervisor’s guest time service) and chrony’s `makestep 1 -1`, which steps any offset over a second at any time instead of slewing it for hours. The node detects that it runs in a virtual machine and checks for that profile at start. Without one it refuses automation writes and raises a High node alarm; reading and a person’s writes go on, and a site setting may relax the refusal with a named approver (decided, owner question 5).

Two facts from the review go to AIO-361 itself: the release check must inspect the artefact that is shipped, because a test build links the simulated clock into the binaries; and a test in a Linux time namespace, where boot and ordinary monotonic clocks can differ, must guard the choice of clock.

## Gaps and conflicts

Fifteen findings, checked against the accepted notes in `kelva/docs/design` at `02154b4`, the engine at `377524cf`, the library at `37b6f1f`, rusty-bacnet at `f7b6df9` and the theme at version `1797705099-7f08`. Three are conflicts with accepted work; the rest are gaps no note owns. The most urgent are U11, since AIO-244 is being built now, and T6, which must be settled before v0.3 writes to real equipment.

| # | Finding | Kind | Resolution and where it lands |
| --- | --- | --- | --- |
| U1 | The engine has its own closed unit table (`units/v1` in `oce-verify`, Modelica spellings) and Kelva plans a second one in `kelva-points` | Gap | One register with the engine’s spellings as a field, and bit-identical golden tests on shared pairs (AIO-179) |
| U2 | QUDT 3.3.0 has no temperature difference unit, so a closed list keyed by QUDT cannot tell 2 °F from a 2 °F difference as the driver binding note requires | Gap | Difference flag from the point’s meaning in the site model (AIO-179, AIO-201) |
| U3 | The library’s point dictionaries spell the `unit` field six ways for two units (`DEG_C` 56, `°C` 41, `degC` 18; `%` 29, `PERCENT` 23); `qudt_unit` is consistent but null on 52 of 185 rows, mostly Booleans | Gap | Kelva reads `qudt_unit` only. A note for the library lead, relayed; Kelva writes no library issue |
| U4 | Library routines take fractions 0 to 1 (RB-3); devices report 0 to 100 % | Gap | The binding names the step; a test that a missing step is refused (AIO-179) |
| U5 | The alarms note stores limits “in the point’s unit” but says nothing of deadbands and deviation limits, which are differences | Gap | Difference counterpart for every deadband, deviation and rate (AIO-81, AIO-117) |
| U6 | The driver binding note converts “at the API”; the API note says only “units with every value” | Conflict | Owner question 1 (AIO-139) |
| L1 | No site setting holds a locale, clock, first day of the week or currency; AIO-17’s node section lists only site name, time zone, units of display and backup schedule | Gap | Add them as site settings (configuration and display preference work, AIO-224) |
| L2 | The workspace note formats with the site’s locale, which gives a 12-hour clock in `en-US`; the theme’s personal preference screen defaults to 24-hour. That screen also offers no personal units choice, though the per-person override is decided | Conflict | Owner question 2; a line for the theme’s next pass |
| L3 | Node-worded messages (alarm email, phone notification) have no rule for language, units or zone | Gap | Rendered per recipient (AIO-98) |
| T1 | The schedules note bundles zone data into the node release; `jiff` 1.x reads the operating system’s zone files first by default | Gap | Owner question 3 (AIO-87) |
| T2 | The workspace formats site time with the browser’s `Intl`, whose zone data can be older than the node’s | Gap | Offsets come from the node (AIO-228, AIO-224) |
| U11 | AIO-244 tests that “a civil time jump (daylight saving, a set clock) does not move monotonic time”. Daylight saving is not a jump of the port’s UTC time, and the monotonic clock must be the boot clock, not `std::time::Instant` | Gap | A comment on AIO-244 before it merges: boot clock, UTC only, a suspend test |
| T4 | BACnet Trend Log timestamps are device local time with no offset; the repeated hour is ambiguous | Gap | Convert with the device’s offset and status; order by record sequence; mark ambiguous (AIO-133) |
| T5 | File imports and utility CSVs in local time have no rule for the skipped and repeated hours | Gap | Refuse the gap, place the overlap by row order, mark ambiguous (AIO-128) |
| T6 | The runtime host note says a suspended virtual machine is seen as a gap; a hypervisor’s pause is seen by no guest clock (build lead’s review of AIO-244) | Conflict | Lost time found by the wall clock and treated as a gap; virtual machine clock profile; amend the runtime note (AIO-361, owner question 5) |

Not checked: `jiff`’s handling of a second of 60, rusty-haystack’s mapping of Haystack zone names to IANA zones (AIO-134 needs it), the text of ASHRAE 135 on log record timestamps (taken from the standard’s known shape and rusty-bacnet’s comments), and the reported CGPM decision.

## Owner questions

Asked one card at a time, each with a recommendation. All five were decided on 19 December, each as recommended.

| # | Question | Recommendation | Why | Status |
| --- | --- | --- | --- | --- |
| 1 | In what unit do API callers and agents get values? | The point’s own unit with its identity, always; a converted display value only when the caller asks | One meaning per number in logs, scripts and agent reasoning; display is a client choice | Decided 19 Dec, as recommended |
| 2 | What sets the default clock and number formats? | A site locale setting (`en-US` gives 12-hour), which each person may override | Sensible default per site, nothing locked; replaces the theme’s fixed 24-hour default | Decided 19 Dec, as recommended |
| 3 | Where does the node get time zone rules? | The newer of the operating system’s zone files and the copy bundled in the release, chosen at start; the version used is recorded and shown | Governments change rules at days’ notice (Cuba, 2026f); either source alone can lag | Decided 19 Dec, as recommended |
| 4 | Which units do energy and emissions reports use on a US customary site? | Each carrier in its billing unit, totals in kWh or kBtu by site setting, emissions always kg or t CO₂e | GHG and LL97 reporting are in metric tonnes (eGRID’s lb/MWh rates are converted); ENERGY STAR totals are kBtu | Decided 19 Dec, as recommended |
| 5 | What does a node in a virtual machine do without a host time reference? | Refuse automation writes and raise a High node alarm until the clock profile is in place; reading and a person’s writes go on; a site setting may relax it with a named approver | A pause it cannot see would leave stale values fresh and leases long; strict by default, configurable | Decided 19 Dec, as recommended |

## Build issue lines

These lines were written onto the issues in the AIO team; the milestones below are as accepted and may have moved since.

| Issue | What it gets | When |
| --- | --- | --- |
| AIO-244 (in progress) | Boot clock, not `std::time::Instant`; the port gives UTC only; reword the daylight saving test | Now, before it merges |
| AIO-361 | Lost-time detection and handling as decided above; shipped-artefact check; time namespace test | v0.2 |
| AIO-7 note amendment | Runtime host note: replace the suspended virtual machine sentence and add a paused row to the failure table | With AIO-361 |
| AIO-67 (Ready) | The point’s unit field holds a register identity and a difference flag | v0.1 |
| AIO-179, AIO-201 | The unit register, engine goldens, percent to fraction, difference flag from the point’s meaning | v0.2 |
| AIO-81, AIO-117 | Deadbands, deviations and rates stored as differences | v0.2, v0.4 |
| AIO-139, AIO-224, AIO-228 | API units (question 1); site locale settings; zone offsets from the node; locale number parsing; pseudo-locale test | v0.2 |
| AIO-87, AIO-84 | Zone rule source and version (question 3); device daylight saving status check; UTC time sync where supported | v0.2 |
| AIO-98, AIO-122, AIO-225 | Messages per recipient; fixed export format with zone and version | v0.2, v0.3 |
| AIO-128, AIO-133, AIO-134 | Local-time imports, Trend Log timestamps, Haystack zone names | v0.3, v0.6 |
| AIO-339 | Energy units, currency (question 4) | v0.5 |
| New: time profile for the install | chrony leap slew, the virtual machine profile, parser tests for a second of 60 | v0.2, Node platform |
| New: guide locale groundwork | English root locale in Starlight; both unit systems in examples | v0.2, Low |

Relayed, not written by Kelva: the library’s mixed `unit` spellings (U3) go to the library lead; the clock default and the personal units choice (L2) go to the theme’s next pass.

## Sources

- [IANA Time Zone Database releases](https://www.iana.org/time-zones/releases) and [release 2026f](https://www.iana.org/time-zones/releases/2026f)
- [IERS Bulletin C 72, forwarded on the tz list](https://lists.iana.org/hyperkitty/list/tz@iana.org/thread/QXCI2R2IOCR6XHSWBBTYXXE4WT2LEY3R/) and [leap-seconds.list](https://ftp.iana.org/tz/code/leap-seconds.list)
- [chrony.conf manual](https://man.archlinux.org/man/chrony.conf.5): `leapsecmode`, `smoothtime`
- [Secondary report of a 2026 CGPM resolution](https://braindetox.kr/en/posts/utc_leap_second_suspension_2027.html), not checked against BIPM
- [QUDT 3.3.0 unit vocabulary](https://github.com/qudt/qudt-public-repo/tree/v3.3.0), read for temperature difference units
- Repositories read on 19 December 2026: engine `docs/host-responsibilities.md` and `oce-verify` `units/v1`; library point dictionaries and `SCHEMA.md`; rusty-bacnet `bacnet-types` units and `bacnet-device-core` clock; Kelva’s accepted design notes
- crates.io and npm, 19 December 2026: `jiff` 1.1.1, `jiff-tzdb` 1.0.0, `@lingui/core` 6.13.0, `@astrojs/starlight` 0.43.3, `react-aria-components` 1.23.0

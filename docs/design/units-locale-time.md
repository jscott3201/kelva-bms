# Kelva units, locale and time (AIO-408)

Exported on 2026-12-20 from the note accepted on 2026-12-19 (AIO-408). This file is now the source: amend it by pull request.

Kelva stores every number in the unit the point has and every time as a UTC instant, and converts only at the edge where a person or a caller reads it. Most of that is already decided across nine accepted notes; this note gathers it in one place, fills the parts no note owns, and lists 15 gaps and conflicts found on the way.

**Already decided and kept:** the site’s units of display with a per-person override, English first with every string in a catalogue, one IANA time zone per site, every time shown in site time, storage in UTC, rollups in local time with 23 and 25 hour days, schedules looked up by local time, frames on the monotonic clock, one clock trust gate.

**New in this note:** one unit register shared with the engine’s spellings and QUDT identities; a difference flag, because QUDT has no temperature difference unit; a site locale setting beside units; fixed, unlocalised export formats; the workspace takes zone offsets from the node, not from the browser; a clock port built on a clock that counts suspend time, which with the wall clock also finds a virtual machine’s pause (AIO-361); leap seconds smeared by chrony and never seen by Kelva.

**Owner questions:** five, all decided on 19 December as recommended, listed at the end. The owner accepted the note on 19 December. Design only: nothing is built.

**Since acceptance.** The lost-time rule for a paused virtual machine was refined after this note, with the note on engine time and outages. [runtime-host.md](runtime-host.md) (“Lost time”) and [command-authority.md](command-authority.md) (which clock a lease runs on) now hold it, and this note keeps only what is its own: detecting lost time by the wall clock against the boot clock, and the default 2 s limit. The sentences that restated the old lease rule are replaced by pointers. The clock port (AIO-244) has merged on the boot clock; it calls UTC `Moment::civil()`, so this note’s clock table now says “Wall (the port’s civil time)” and “Local (site) time”. Lost-time handling and the virtual machine refusal (AIO-405, AIO-406, AIO-478) moved to v0.12 on 2026-12-20 (owner), because real equipment is first written from v0.12 on; the clock discipline checks themselves (AIO-361) are in v0.2 Core. The build lead’s review of 20 December also corrected the driver’s part in units, the write-path rules (with AIO-535), a unit change on a point, the zone rules and four passages in older notes, amended in this change.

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

A point whose class is a difference (a setpoint adjustment, a deadband, an approach) gets the difference flag from its meaning in the site model. A device unit code alone never sets it: a delta unit code is evidence, checked against the point’s meaning and never a silent override, and a mismatch is shown to a person. A point whose meaning is only proposed, not confirmed, is refused for conversion and for writes until a person confirms it, because a wrongly flagged absolute setpoint is a 32-degree error on display and on write.

### Conversion rules

1. **Same numbers as the engine.** Conversions run in `f64` with the operations exactly as the engine’s `units/v1` table writes them (NIST SP 811 and SP 330 sources; for example `x * (5.0 / 9.0)`). Every pair both tables hold has a golden test that the results are bit-identical, so a commissioning comparison in the engine and a reading in the node never disagree in the last digit. The engine table runs one way, from device to program. The reverse (a typed display value, or a program output in K going to a °F point) uses the same constant, and has no engine golden; a round-trip property test holds it instead: a value typed at or below the unit’s precision, converted and displayed at that precision, gives back the typed text.
2. **Kelva’s register is a superset.** It adds what buildings report and the engine table lacks: Btu/h, tons of refrigeration, kWh, therms, gallons, psi, ft/min, ppm and so on. An unlisted pair is refused with a typed error, never passed through.
3. **Absolute and difference never convert into each other.** 2 °F as a reading is 256.48 K; 2 °F as a difference is 1.11 K. Every deadband, deviation limit, setpoint adjustment, hysteresis and rate of change is stored as a difference, in the difference counterpart of its point’s unit.
4. **Percent to fraction is a conversion.** Devices report 0 to 100 %; library routines take a fraction from 0 to 1 at every Real boundary (library schema rule RB-3). The binding names the `% → 1` step like any other, and a binding without it is refused by the unit check.
5. **Stored values are never rounded.** A value a person types in display units is converted to the point’s unit before the node plans the write, and the plan shows both. The write goes out in the device’s type (a BACnet REAL is 32-bit). A write’s range applies to the value as the device will hold it: the driver owns the number type and gives the held form as a pure function; the check narrows the value and the range bounds the same way and compares the narrowed forms, so 21.1 at a maximum of 21.1 passes; the claim records the held value; and the read-back is compared exactly with that held value (AIO-535, v0.6 Command).
6. **Missing stays missing.** A missing value stays missing. A conversion of NaN returns NaN and its callers refuse it: the intake refuses a non-finite number and a write is refused as `not_finite`. A finite value whose conversion is not finite is refused.

### Where conversion happens

| Layer | What it does with units |
| --- | --- |
| Driver | Reports the protocol’s unit code as read (`DeviceUnit`), unjudged. `kelva-points` maps it to a register entry at the intake. The driver never converts between units; decoding a Modbus register’s scale and offset is decoding, not a unit conversion. Modbus units come from the profile |
| Point and latest-value table | Holds the value in the point’s own unit |
| Binding to a program | Converts point unit to the program’s declared unit (`K`, `Pa`, `m3/s`, `1`). The engine reads no unit at run time and converts nothing; CDL programs are in SI base units |
| History | Stores in the point’s unit. A unit change on the point starts a new series epoch (histories note) |
| Alarms, gates, node-held ranges, schedule values | Stored in the point’s unit, differences in the difference unit |
| API and agents | Values in the point’s unit with the unit’s identity beside them; a display conversion only when the caller asks for it (decided, owner question 1) |
| Workspace | Converts to the person’s display system for showing, and back for typing |
| Exports and reports | Each column states its unit; converted to a display system only when the request asks |

**A unit change on a point** suspends every stored number tied to the point: alarm limits and deadbands, node-held writable ranges, schedule values, allow-list limits and agent bounds. Writes to the point are refused until a named person reconfirms or converts each one. A range of 50 to 90 °F re-read as °C would otherwise allow commanding 90 °C. The binding is suspended too ([driver-binding.md](driver-binding.md)). A test holds that a write inside the old range is refused after a unit change.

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

These live in the `settings` section of the configuration note (AIO-17), as site settings from the settings register ([settings-and-rights.md](settings-and-rights.md)). The time zone lives in the `settings` section only, not on the site row of the site model (DF5, AIO-201).

### Formats in the workspace

- Numbers, dates and times are formatted with the browser’s `Intl` in the person’s locale. React Aria Components, the decided component base, takes the locale too.
- **A typed number is parsed in the person’s locale, and the plan shows what was understood.** “1,5” is one and a half in `de-DE` and fifteen in `en-US`. The write plan already shows the value in both units before the person confirms; it shows the parsed number, never the typed text.
- Catalogues use Lingui (6.13.0, MIT) with plural rules. From v0.3 a pseudo-locale runs in the tests: accented, 30 % longer strings catch any text that is not in a catalogue and any layout that breaks when words grow.
- Right-to-left layout is not in the first release (decided).

### Text the node makes

The node returns data and stable codes, not sentences, so a client can word them in any language.

- API errors carry a stable code and an English detail (RFC 9457, API note). Clients translate the code.
- Reports and the journal summary are typed documents; the workspace words them.
- What the node must word itself (an email, a phone notification, the subject line of an alarm) is rendered per recipient: that person’s language, units and clock, in site time with the zone named. Webhooks and work items carry JSON fields and no locale.
- Text from the site and from devices is not translated: it is shown as the node cleaned it at intake (`FieldText`), marked untrusted. BACnet strings are decoded from their declared character set into UTF-8; bytes that do not decode are replaced and the point is flagged, never dropped.

### Exports

CSV and JSON exports have one fixed format whatever the locale: a full stop for the decimal, no thousands separator, UTF-8, RFC 3339 times with their offset plus a UTC column, the unit in each column header and the zone and zone data version in the file’s header lines. A file that a script reads must not change shape with the reader’s language. A text cell (not a numeric column) that begins with `=`, `+`, `-`, `@`, a tab or a carriage return is prefixed with an apostrophe, because device text reaches exports and a spreadsheet would run it as a formula. That protects only a file that is split at commas. In many countries a spreadsheet splits a CSV at `;` when a person opens it, and a name such as `Ann;=HYPERLINK(1)` becomes a formula whatever stands in front of it. So the CSV is for programs, and a person who wants a table gets a spreadsheet file with typed cells (design lead, 2026-12-22; AIO-698 builds the first). Formatting it for a locale is later work.

### The guide, the CLI and the terminal screens

The guide stays English in the first release. Its Starlight configuration names English as the root locale now, so a later language adds a folder without moving any page’s address. Guide examples give both systems, “21 °C (70 °F)”. The `kelva` CLI and the console screens are English; their JSON output is unlocalised with UTC times, and their tables show site time with the zone.

## Time

Kelva records one timeline, UTC instants (microseconds in the store, RFC 3339 in the API), and times its own work on a monotonic clock that keeps counting while the machine sleeps. Local time is worked out from those two at the edge, by the node, from one zone database, and is never the only record of when something happened.

### Three clocks

| Clock | What it is | Used for |
| --- | --- | --- |
| Monotonic | Linux `CLOCK_BOOTTIME`: never steps, and counts time the machine spent suspended. Rust’s `std::time::Instant` does not count suspend on Linux or macOS, so on Linux the clock port must not be built on it (engine lead, 19 December); a build outside Linux falls back to `Instant`, as `clock.rs` does | Frames, alarm delays, command leases, override and shelve durations, timeouts, sample age, heartbeats |
| Wall (the port’s civil time) | UTC as the operating system keeps it, disciplined by chrony; `Moment::civil()` in the clock port, and the `_utc_us` columns; read with the start counter and a sequence number | Stamps on samples, journal records, alarms, events, claims and demand events |
| Local (site) time | Wall time plus the zone rules of the site’s IANA zone | Schedule lookups, day, week, month and billing buckets, report periods, everything shown to a person |

The clock port (AIO-244, merged) gives monotonic and wall time from one sample. It gives no local time: local time comes from a zone value (site zone plus rules version) that services receive at construction, so the bench can run a site in any zone. A daylight saving change is not a clock jump; in the port’s terms nothing happens at all.

The engine lead’s frame timing work (engine PR #1256) adds three rules for the runtime host: start a new continuity tracker after every restart, so the first frame reads “not continuous”; use the boot clock above; after a detected clock loss, read the time again before using it.

### Zone rules

One zone database answers for the whole node, and its version is recorded in every schedule evaluation record, report header and export. IANA release 2026f, the newest when this note was written, was published 27 October 2026; it changed Cuba’s rules five days before a fall-back that no longer happens. Short notice like that is normal, so at start the node uses whichever is newer, the operating system’s zone files or the copy bundled in the Kelva release, and records which (decided, owner question 3).

- **Which is newer** is decided by the IANA release name (`2026f`) each source declares. An operating-system copy that declares no version counts as older than the bundled copy.
- **The operating system’s zone files are parsed input:** each is bounded in size before it is read, and if it fails to parse the node falls back to the bundled copy, never to UTC, and journals it.
- **One source for every zone.** When the bundled copy takes over, it does so for all zones, never for one alone. It also answers when both declare the same release, and when the newer copy of the operating system has no file for the site’s zone and the bundled copy has one. That last case is real: Debian and Ubuntu ship old names such as `US/Central` in a package of their own that is often not installed, while `tzdata.zi` still lists them, so only the zone’s own file counts, and the missing file is the reason in the entry. Otherwise an update of the operating system could take a working zone away (AIO-1038).
- **A change of the source or the version between starts** is journaled with both, because it can move schedule transitions. The kind is `node.zone_data.changed`; the first start of a store writes it with nothing before. A file of the operating system that was refused is a reason of this entry or, when nothing changed, a warning in the log. The entry names the site’s zone too, because a reason such as a missing file says little without it. Another zone alone writes no entry. When the newest entry cannot be read, the start writes a new one with nothing before and `previous_unreadable`, and goes on (design lead, 2026-12-24, AIO-1038).
- **The site’s zone** comes from an optional key of the node file until the head revision has it (AIO-1029), and from then on a start never puts the file’s zone over a person’s. The key is `time_zone` in the section `[site]`. The name has to be spelled exactly, capitals too; an old name is accepted and kept as written; `right/…`, `posix/…`, `posixrules`, `localtime` and `Factory` are refused. The name is checked against the data in use, after the choice above, and one that it does not have is a finding of the file, also when an older copy of the operating system has it. Without a key and without a zone in the head revision the node uses UTC and says so at the start. One function answers for everybody (AIO-1038). From AIO-1029 on a start knows its zone before it writes anything: the head’s when a person has set it, otherwise the key, otherwise the head’s, otherwise UTC. The choice of the zone data above is made for that zone.
- **A change of the site’s zone** moves every schedule, so it is an authority-class change: it is journaled like one and schedule claims are resolved again at once. Leases are unaffected, since they run on the boot clock.

The workspace never uses the browser’s own zone data for a time it shows. A browser may carry older rules than the node, and the screen would then disagree with the schedule that runs the building. The node sends the UTC offset (or the transitions within the window a chart shows) with each response, and the browser’s `Intl` formats only the digits and words. Abbreviations come from the node too, with the offset on hover, since “CST” names more than one zone.

Every current offset in the database is a whole number of 15-minute steps (Nepal +5:45 and Chatham +12:45 included), which is why 15-minute UTC energy intervals fit inside local hours. A test checks that over the bundled data, so a future zone that breaks it fails the build instead of splitting intervals.

Changing a site’s zone is a journaled site setting change. Stored records do not move, since they are UTC. Rollups are recomputed in the new zone; an energy month already sealed is revised with a reason, as the energy note decided.

### Daylight saving gaps and overlaps

| Where | Clocks go forward (a local hour is skipped) | Clocks go back (a local hour repeats) |
| --- | --- | --- |
| Schedules (decided) | An entry in the skipped hour takes effect at the first instant after it; saving such an entry warns | An entry in the repeated hour applies twice; the value before it returns for the second pass |
| A time a person types (override end, shelve until, maintenance end, report start, “since yesterday 17:00”) | Refused, with the first valid time offered | The picker asks which one, showing both with their offsets |
| A time of day in a setting (backup start) | Counts at the first instant after the skipped hour | Counts once, on the first pass |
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

Kelva never sees a leap second. Its wall time is POSIX, where every day has 86,400 seconds, and the install guide sets chrony to slew a leap second away (`leapsecmode slew`, about 12 seconds of correction on Linux) instead of stepping or repeating a second. The monotonic clock is never touched. Every parser of outside time (RFC 3339, OpenADR, device dates) accepts a second of 60 only at 23:59:60 UTC, reads it as the last instant of second 59 and refuses it anywhere else with a typed error, with a test for each; a negative leap second, which skips 23:59:59, needs nothing further.

The risk is shrinking anyway. TAI−UTC has been 37 s since 1 January 2017, IERS Bulletin C 72 (6 July 2026) announced none for the end of December 2026, and the 2026f zone release says leap second tables no longer expire because no more will be added. A secondary report says the 2026 CGPM fixed continuous UTC from 2027; it was not checked against BIPM, and the design does not depend on it.

### Clock trust and steps

Nothing here changes the accepted rules: one clock trust gate (AIO-83) read from the operating system’s sync state; chrony with authenticated time (NTS) where the source offers it; a step over 2 seconds either way is a recorded clock event; sequence numbers, not wall times, order records. What an untrusted clock, a restart or a suspend does to schedules, leases and claims is in [command-authority.md](command-authority.md) (“Leases across a restart”, “Which clock a lease runs on” and “Fail-safe: what an output does when something is lost”): within one boot the boot clock decides, so a suspend the operating system makes counts down leases and delays by the time away.

**When the clock is trusted** (design lead, 2026-12-22, AIO-83). One state for the node, with its reason. Whoever records a time asks for the trust first and reads the clock after it, and keeps the two together. The other way round, a time from before a synchronisation could be recorded as trusted. The watch looks once a second, so a time that is recorded after somebody sets the clock by hand and before the next look counts as trusted in either order. That is accepted: within the boot a claim runs on the boot clock, and after a reboot none gets more than it was first given. Through this window a fault rule continues over a reboot wrongly only if the clock was set within the second before its last frame, and by just the length of the outage; what a chip that fell behind adds is in [runtime-host.md](runtime-host.md), “Gaps”. Any one of three is enough:

1. **Synchronised.** The kernel says so and gives a maximum error of at most 5 s. The kernel adds 500 µs of possible error for each second without an update, and systemd-timesyncd polls as rarely as every 2,048 s, so a bound of 1 s would drop trust before every poll. 5 s is also the root distance that timesyncd accepts by default. An answer of the kernel counts only when a reading of the clock that comes after it shows no step. A look that finds a step asks the kernel once more and takes that answer.
2. **Kept.** It was synchronised in this boot, at most 7 days ago by the boot clock, and has not stepped by more than 2 s since. A clock that runs free drifts by a minute at most in that time.
3. **Battery-backed clock.** Linux set the system clock from a clock chip at this boot (`hctosys` is 1), and at the node's first look in this boot the own time of the same chip (`since_epoch`) is at most 30 minutes from the system clock, and the earlier of the two is not before the node’s build date and at most 30 minutes before the newest entry, by sequence number, that an earlier boot left in the journal. The earlier one counts because the system clock judges the claims: with the chip alone the two rooms could add up to an hour. There is no upper limit, since an outage can be long. It counts until the first synchronisation of the boot, from when the first two decide, and a step of more than 2 s ends it.

**Why the chip is read and not `hctosys` alone** (2026-12-22, with the edge hardware). `hctosys` says that Linux copied the chip's time, not that the chip kept it. The edge reference boards have a clock chip that keeps time only with a battery fitted. Without one it starts again after a power cut, Linux copies that, and systemd-timesyncd then moves the system clock forward to the time it last saved, which it does every minute. The clock then reads about the moment of the cut, however long the outage was, and passes both other checks. The chip, still years behind, gives it away.

**Why 30 minutes** (design lead, 2026-12-22). Without a time server nothing sets the chip and the system clock against each other, and they drift apart. At 20 to 40 parts in a million that is 2 to 3.5 s a day: under 2 minutes in a month, about 20 in a year. With less room, an ordinary reboot after a few weeks would end the trust in a clock that is right to a minute or two, and with it the schedules. 30 minutes covers more than a year at that rate, counted from when the chip was last set, since the drift adds up over reboots. A chip that lost its power is years behind, so the room does not hide it. The room is a limit for a chip that falls behind. Past it the box is untrusted, which is right: the time of day itself is in doubt, and somebody has to set it. `timedatectl set-time` writes the chip too, and the next reboot brings the trust back.

**What the room costs.** After a reboot, the end of a claim from before it is judged by a clock that may be behind the one that gave the end. So on a box without a time server a claim can be held longer than it was granted, by as much as the chip fell behind: usually a minute or two, and no more than 30 minutes where the journal was written just before a short reboot. After a longer gap the rule cannot see how far the chip fell behind, and the drift alone sets the bound. A chip that ran ahead ends such a claim sooner by as much. Two limits hold in every case: a claim that was made later than the clock now reads is released, and none gets more time than it was first given. Where a time server answers, the kernel keeps the chip right, and only a claim from before its first answer of the boot can be held longer (“One more way to a longer hold”). A synchronisation that comes after a claim was judged does not change its end. A person's release never waits for any of it.

**One more way to a longer hold** (known limit, 2026-12-24, AIO-83). A claim is made while the trusted clock runs ahead, as a chip can, and the clock is put right later: in the same boot, or only after the reboot, when a time server answers before the claim is judged. The end that was stored in time of day is too late by as much, and it decides if the box reboots before the claim has ended. What is left after the reboot is still never more than the claim was first given. Within the boot nothing changes, because the boot clock ends the claim. To close the first case, the step back that the watch finds would have to move the stored ends of the open claims, but never an end date that an operator chose, which is right as it stands. In the second no step is seen, so that would not reach it.

**The details.**

- The battery has to be on the chip that Linux reads at boot, `rtc0` as a rule. A carrier may bring a second chip; its battery does nothing here.
- The chip keeps UTC. The install guide sets that, and `kelva setup` checks it.
- A read of the chip that fails is tried again during the wait after the boot. After the wait the chip does not count for this boot.
- The first look of a boot always writes `node.clock.trust_changed`, also when the answer is no. A restart of the process takes that answer and does not look again, so a clock set by hand does not become trusted by a restart. Only where the store could not take the entry does the next process look again. An entry of this boot that is there and cannot be read means that the chip gives no trust for this boot.
- Three faults of a chip stay hidden: one that runs ahead, by any amount, because Linux takes its time at each boot and there is no upper limit; one that starts at a random time in the future, for the same reason; and one that stands still while the power is off and then goes on from there. The last two are not known of the edge reference box.

**The build date** is the time of the commit. The release build passes it in as `SOURCE_DATE_EPOCH` ([releases-and-channels.md](releases-and-channels.md)), so two builds of one commit are the same. A build without it has no build date and trusts no battery-backed clock.

**What follows for a site without a time server.** A box with a battery-backed clock that never synchronises stays trusted, because its schedules would otherwise stop after a week. A box that loses its server is untrusted after 7 days, and a reboot makes it trusted again if it has a battery-backed clock. A clock that somebody sets by hand by more than 2 s is untrusted until it synchronises or the box reboots.

**A restart of the process alone** does not begin again. `node.clock.trust_changed` is also written when only the reason changes, and holds the last synchronisation on the boot clock. So the newest one of this boot says what held. Both kinds of entry also hold the two clocks of the look that found the change, not those of the moment at which the entry was made. The next process compares its own clocks with those of the newest entry of either kind, so a step in between shows, and one that is stored already is not found a second time. So that this change is not older than the clock's last synchronisation, an orderly stop of a synchronised node writes one more, also when nothing has changed, with the clocks of the stop’s own look. After a kill the last synchronisation is that of the change before, which can end the trust early and never extends it (design lead, 2026-12-24, AIO-83). One case is left as it is: when the process is killed before the entry of the boot’s first synchronisation is stored, a battery-backed clock stays trusted without the limit of 7 days, as one that never synchronised does.

**For lost time** the gate keeps the newest pair of readings taken while the clock was synchronised, not merely trusted ([runtime-host.md](runtime-host.md), “Lost time”).

A system that cannot say whether its clock is synchronised, such as a developer’s Mac, is untrusted at once, with no wait. chrony needs `rtcsync` in its settings: without it the kernel never hears that the clock is synchronised.

**The wait after a boot** lasts until the first trusted clock, at most 2 minutes by default ([command-authority.md](command-authority.md), “Leases across a restart”). Command authority also stops waiting by itself after 10 minutes, so no claim stays because the part that watches the clock hangs.

**What is written.** `node.clock.stepped` has the amount, the direction and a reason; `node.clock.trust_changed` has both states and the reason. There is at most one entry of each a minute, but for the trust entry of an orderly stop, and the next one says how many were held back and, for steps, their sum. A change of trust that is held back, or that the store did not take, is written a minute later with the state of then.

### A paused virtual machine (AIO-361)

The runtime host note said a suspended virtual machine is seen as a gap. That holds when the guest’s own operating system suspends, because the boot clock counts it. It does not hold when the hypervisor pauses the guest: no guest clock runs. In the build lead’s test a virtual machine’s boot clock counted 3 seconds while 23 passed on the host. After an hour’s pause, old values would read as fresh, leases would not have lapsed and no frame would be missed.

The design settles it in three parts.

1. **Lost time is found by the wall clock.** The clock port compares each sample’s wall and boot clock advance. When wall time moves forward by more than a limit (default 2 seconds, a site setting; the node checks it against the bound in runtime-host.md, below half a frame period less twice the frame jitter, for the shortest period of any hosted instance, and refuses a setting or a deployment that breaks it) that the boot clock did not see, the port reports *time lost* with the amount. A person setting the clock forward triggers it too, which errs on the safe side. This is the build lead’s suggested answer, taken as is.
2. **What lost time does** is in [runtime-host.md](runtime-host.md) (“Lost time”, its two degrees) and [command-authority.md](command-authority.md). In short: after any lost time every value is stale until read again, and frame trackers are told; only a confirmed loss shortens a lease, by the confirmed amount; a possible loss, such as a cold boot’s first time sync, ends none. This note does not restate those rules.
3. **A virtual machine must be able to tell.** The wall clock is corrected after a pause only if something corrects it at once. The install guide’s profile for a virtual machine adds a host time reference (the hypervisor’s PTP clock as a chrony reference clock, or its guest time service) and chrony’s `makestep 1 -1`, which steps any offset over a second at any time instead of slewing it for hours. Without the profile, new automation claims and renewals are refused and a High node alarm is raised; a release or an expiry always goes ahead; reading and a person’s writes go on, and a site setting may relax the refusal with a named approver (decided, owner question 5). When and how often the profile is checked is in runtime-host.md (at start, every 60 s and after any loss).

Two facts from the review go to AIO-361 itself: the release check must inspect the artefact that is shipped, because a test build links the simulated clock into the binaries; and a test in a Linux time namespace, where boot and ordinary monotonic clocks can differ, must guard the choice of clock.

## Gaps and conflicts

Fifteen findings, checked when the note was written against the accepted notes in `kelva/docs/design` at `02154b4`, the engine at `377524cf`, the library at `37b6f1f`, rusty-bacnet at `f7b6df9` and the theme at version `1797705099-7f08`. Three are conflicts with accepted work; the rest are gaps no note owns. When it was written the most urgent were U11 (AIO-244, since built with the fix) and T6, which must be settled before the node first writes to real equipment, from v0.12 First release on.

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
| AIO-244 (merged) | Boot clock, not `std::time::Instant`; the port gives UTC only; reword the daylight saving test | Done in the build of AIO-244 |
| AIO-361 | Lost-time detection and handling as decided above; shipped-artefact check; time namespace test | v0.2 Core; lost time and the VM refusal (AIO-405, AIO-406, AIO-478) v0.12 (moved 2026-12-20) |
| AIO-7 note amendment | Runtime host note: replace the suspended virtual machine sentence and add a paused row to the failure table | With AIO-361 |
| AIO-67 (merged) | The point’s unit field holds a register identity and a difference flag | v0.1 |
| AIO-179, AIO-201 | The unit register, engine goldens, percent to fraction, difference flag from the point’s meaning | v0.3 (AIO-179), v0.3.1 (AIO-201) |
| AIO-81, AIO-117 | Deadbands, deviations and rates stored as differences | v0.5, v0.10 |
| AIO-139, AIO-224, AIO-228 | API units (question 1); site locale settings; zone offsets from the node; locale number parsing; pseudo-locale test | v0.4, v0.5 |
| AIO-87, AIO-84 | Zone rule source and version (question 3); device daylight saving status check; UTC time sync where supported | v0.8 |
| AIO-98, AIO-122, AIO-225 | Messages per recipient; fixed export format with zone and version | v0.4, v0.5, v0.9 |
| AIO-128, AIO-133, AIO-134 | Local-time imports, Trend Log timestamps, Haystack zone names | v0.8.1, v0.12 |
| AIO-339 | Energy units, currency (question 4) | v0.11.1 |
| New: time profile for the install | chrony leap slew, the virtual machine profile, parser tests for a second of 60 | v0.2, Node platform |
| New: guide locale groundwork | English root locale in Starlight; both unit systems in examples | v0.3, Low |

Relayed, not written by Kelva: the library’s mixed `unit` spellings (U3) go to the library lead; the clock default and the personal units choice (L2) go to the theme’s next pass.

## Sources

- [IANA Time Zone Database releases](https://www.iana.org/time-zones/releases) and [release 2026f](https://www.iana.org/time-zones/releases/2026f)
- [IERS Bulletin C 72, forwarded on the tz list](https://lists.iana.org/hyperkitty/list/tz@iana.org/thread/QXCI2R2IOCR6XHSWBBTYXXE4WT2LEY3R/) and [leap-seconds.list](https://ftp.iana.org/tz/code/leap-seconds.list)
- [chrony.conf manual](https://man.archlinux.org/man/chrony.conf.5): `leapsecmode`, `smoothtime`
- [QUDT 3.3.0 unit vocabulary](https://github.com/qudt/qudt-public-repo/tree/v3.3.0), read for temperature difference units
- Repositories read on 19 December 2026: engine `docs/host-responsibilities.md` and `oce-verify` `units/v1`; library point dictionaries and `SCHEMA.md`; rusty-bacnet `bacnet-types` units and `bacnet-device-core` clock; Kelva’s accepted design notes
- crates.io and npm, 19 December 2026: `jiff` 1.1.1, `jiff-tzdb` 1.0.0, `@lingui/core` 6.13.0, `@astrojs/starlight` 0.43.3, `react-aria-components` 1.23.0

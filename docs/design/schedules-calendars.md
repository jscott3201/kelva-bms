# Kelva design note: schedules and calendars (AIO-56)

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

**Since acceptance.** Amended on 2026-12-20 by the scheduling-across-the-system design pass, with three owner decisions taken that day (questions 7 to 9 below): following schedules (a site, building and zone layer, flattened at save), one time vocabulary for the whole node (state schedules, windows and jobs), and one shipped occupancy mode set. The pass also states BACnet's date and schedule types at full fidelity and how a value is encoded at each kind of target. New sections: “Following schedules”, “BACnet types and value encoding”, “Time across the node” and “Brick, Haystack and 223P”. Words: the 1 to 16 on an exception is its *exception priority* (BACnet's eventPriority); the Schedule level's slot in the priority array is a different thing. Amended on 2026-12-21 after the build lead's cross-note pass (AIO-818, AIO-823): a field schedule's slot is never an orphan, an outside override or a manual override, and the slot survey refuses it per point. Amended the same day with “After-hours use records” (owner decision, AIO-926).

## Summary

Accepted by the owner on 2026-12-19 as the baseline for the schedule service. Design only: nothing is built or measured. All six owner decisions were answered on 2026-12-19; see “Owner decisions needed”.

A Kelva schedule is a state, not a list of events. It answers one question: what value does this schedule give at this instant? The answer is a pure function of the schedule revision, the calendars it names, the site time zone and the instant. The node never replays a missed transition; after an outage it works out the current value and carries on.

The note proposes:

- **One model, equal to BACnet’s.** Effective period, exceptions with an exception priority 1 to 16, a weekly table, a default, and shared calendars. A BACnet Schedule or Calendar object maps to it and back without loss.
- **Two homes for a schedule.** A *field schedule* lives in a controller’s own Schedule object; the node reads it, edits it and watches it for drift. A *node schedule* is evaluated on the node. The owner decided on 2026-12-19 that there is no fixed default: the home is chosen per site. The usual choice is the node schedule writing the occupied point the controller provides, because controller Schedule objects are rarely used in practice. Field schedules are supported where a site has them, observed first.
- **Two products of a node schedule.** A schedule point in the latest-value table (current value, next value, time of next change), which sequences and fault rules bind to as an ordinary input. And commands to target points, through command authority at the Schedule level.
- **Targets by site model query.** A schedule names a filter and a point class. The node resolves the filter into a concrete list when a schedule revision or a site revision that changes the model section is published, and shows the difference before it takes effect.
- **Nothing but a person or a bounded request edits a schedule.** Demand response and optimal start never change one. They read the schedule point and command at their own, higher levels.
- **Operators run it without an integrator.** Each schedule carries limits. An edit inside the limits takes effect at once as a new numbered revision with a preview and an audit record. Schedule and calendar content is an operated field in the configuration note’s terms (AIO-17): its own revisions never move the site revision.
- **The schedule service is host code, not an engine program.** The engine’s `CalendarTime` class reads model time with no zone or daylight saving rules, so the node evaluates schedules itself and feeds the result to engine instances as inputs.

## What was read

| Source | At | What it showed |
| --- | --- | --- |
| rusty-bacnet | `f7b6df9` | `bacnet-objects` serves Schedule and Calendar objects. The Schedule evaluates Clause 12.24.4 once a minute against the Device clock and writes its references at Priority\_For\_Writing. `bacnet-encoding` has codecs for Weekly\_Schedule, Exception\_Schedule and calendar entries. `bacnet-types` has date patterns, date ranges and week-and-day entries with matching. The Device clock models UTC\_Offset and Daylight\_Savings\_Status. |
| open-control-engine | `a6f44d6f` | `CDL.Reals.Sources.CalendarTime` splits model time into year, month, day, hour, minute and weekday from a fixed table, with time zone 0. Its own comment says it reads no wall clock, locale, daylight saving rule or host zone. `CivilTime` emits model time. `docs/host-responsibilities.md` says the host owns the mapping between model seconds and UNIX time. |
| Engine issue OCE-1224 (GitHub #1244) | 2026-12-19 | Owner decision: each class gets a catalog field with three kinds of time dependence: calendar origin, anchored to a parameter, differences only. Design note first, built after #1232. |
| open-control-library | `15707e3`, engine pin `2fc2487` | Fault rule AHU-0018 requires the host to evaluate the schedule “(time zone, calendar, holidays) into the boolean occ\_schedule point” and to report NO\_EVAL when schedule provenance is unknown or stale. The points dictionaries map that input to Brick `Occupancy_Command` and note that neither ontology has a schedule concept. The G36 cooling-only airflow routine takes `group_mode` (occupied, cooldown, setup, warmup, setback, unoccupied) as an input. |
| Accepted Kelva notes | 2026-12-19 | Command authority (AIO-15), runtime host (AIO-7), driver binding (AIO-8), site model (AIO-9), and the owner’s decisions. |

Not checked: the text of ASHRAE 135 (clause numbers are taken from rusty-bacnet’s comments); whether `bacnet-ops` has a typed call to read or write a remote Schedule; how many time values and exceptions real controllers accept; how a building management system (BMS) exports its schedules to BACnet; Haystack schedule conventions; the `jiff` crate’s behaviour at zone transitions.

## Principles

1. **A schedule is a state.** It gives a value for every instant. There are no one-shot actions such as “pulse the start command at 06:00”. A late or restarted node computes the value for now and never replays what it missed.
2. **Evaluation is pure.** The same revision, calendars, zone and instant always give the same value, the layer it came from and the instant of the next change. Preview, audit, tests and history replay all use that one function.
3. **A schedule states intent, not equipment action.** An occupancy schedule says when people need the space. When a fan starts to meet that is the job of a sequence or of the controller.
4. **Only people and bounded requests change a schedule.** Automation above it acts at its own command level and leaves the schedule as written.
5. **The model is no richer than BACnet’s.** Anything the node lets a person express must fit a field controller’s Schedule object, so a schedule can move between the node and a controller.
6. **Time is the site’s local time.** A schedule is written in local wall time and means what a person standing in the building reads on a clock.
7. **A schedule with an untrusted clock does not run.** A wrong clock is the most common cause of a wrong schedule, so the node checks its own clock and each controller’s.

## The schedule model

A schedule has one value type, fixed when it is created:

| Type | Use | Example values |
| --- | --- | --- |
| Boolean | Occupancy, enable | occupied, unoccupied |
| Enumerated | Modes, with a named value set | occupied, standby, unoccupied |
| Number with a unit | Setpoints, limits | 21.5 °C |

A time value may also be *no value*. No value means “this layer has nothing to say now” and hands the question to the next layer. It is BACnet’s NULL.

The value at an instant comes from the first of these layers that has one:

1. **Effective period.** A date range. Outside it the schedule gives no value at all.
2. **Exceptions.** Each has a period (a date, a date range, a week-and-day pattern, or a named calendar), a list of time values for that day, and an exception priority 1 to 16. Among the exceptions in effect today, the best exception priority whose current value is not “no value” wins; earlier in the list breaks a tie.
3. **Weekly table.** Seven days, Monday first, each a list of time values. The current value is the latest entry at or before the current local time.
4. **Default.** One value, which may be “no value”.

This is the order rusty-bacnet implements for Clause 12.24.4, so the node and a controller agree on the same schedule.

One deliberate difference: a BACnet Schedule outside its effective period keeps its last value and writes nothing. A node schedule outside its period gives no value and releases its commands. A schedule that silently holds a stale value is harder to explain than one that lets go.

### Calendars

A calendar is a named list of date entries, shared by any number of schedules: “Public holidays”, “Term dates”, “Plant shutdown”. An entry is one of BACnet’s three forms: a date pattern (with any field unspecified, such as every 25 December, and the special values for odd or even months and for the last, odd or even day of a month), a date range, or a week-and-day pattern (such as the last Monday of May, or any day in the last seven days of a month). Every form a controller can hold is accepted; see “BACnet types and value encoding”. A calendar is true on a day that matches any entry.

Holidays are just a calendar that exceptions point at. The node ships no holiday data. A person enters dates, or imports an iCalendar file that the node expands into plain date entries at import.

The model has no recurrence rules beyond those three forms (no “every second Tuesday”). They cannot be written to a field Schedule object. This drops the `rrule` crate that the platform outline listed.

### Exceptions people add

Two kinds of exception get first-class handling in the workspace and API, though both are ordinary exceptions in the model:

- **Holiday and event days**, usually by calendar reference, entered ahead of time.
- **One-off changes**: “stay open until 21:00 tonight”, “closed on Friday”. Each has an end, is created in one step, and is removed from the schedule a set time after it has passed (kept in the revision history).

Exception priorities 1 to 16 are grouped into named bands so operators do not pick numbers. Candidate default: 1 to 4 one-off changes, 5 to 10 events, 11 to 16 holidays.

### What is left out

Schedules that reference other schedules at run time (a schedule may follow a parent when it is written; see “Following schedules”), per-schedule time zones, sunrise and sunset offsets, and one-shot actions. Sunrise and sunset belong with lighting (FS-31), which is after the first release.

## Time

**Zone.** The site has one IANA time zone, kept in the `settings` section only, not on the site row ([units-locale-time.md](units-locale-time.md); DF5 of the site model note), for example `America/Chicago`. Every schedule on the node is read in it. A site spanning two zones is two sites. The zone rules come from the newer of two sources: the operating system’s zone files and the copy bundled with the node release (the `jiff` crate is the candidate). The version in use is shown in the workspace and recorded in each evaluation record. New zone rules arrive with an operating system update or a node update, whichever comes first (decided 2026-12-19, the units, locale and time note).

**Daylight saving.** The value is looked up by local date and local time, with no memory of earlier lookups. Two cases follow:

- Clocks go forward and skip an hour: an entry inside the skipped hour takes effect at the first instant after it.
- Clocks go back and repeat an hour: an entry inside the repeated hour takes effect twice, and the value before it returns for the second pass through the hour.

The second case is the same thing a field controller does, which is why it is chosen over “first occurrence only”. The editor warns when an entry falls inside a transition hour on a coming date.

**Clock trust.** The node has one clock trust gate (AIO-83), which every service asks. [units-locale-time.md](units-locale-time.md), “Clock trust and steps”, says when the clock is trusted: synchronised, synchronised in this boot not long ago, or set from a battery-backed clock. While the clock is not trusted, node schedules do not evaluate; see “Failure” under command authority. The schedule point’s quality says why.

**Steps and outages.** The evaluator sleeps until the next change and also re-checks every 60 s. It compares wall time with the monotonic clock; a step of more than 2 s triggers a fresh evaluation and an event. After a restart it evaluates for now. Transitions that fell inside the outage are listed in the event log as “not applied at the time”, so a person can see what the building missed.

**Resolution.** Entries are stored to the second; the editor works in minutes. A value takes effect within one second of its instant on the node, and within the controller’s own evaluation period for a field schedule (rusty-bacnet’s server evaluates once a minute).

## What a schedule produces

### Schedule points

Every schedule, node or field, has points in the latest-value table (`kelva-points`), with the same sample shape as a driver point (value, quality, source time, age):

| Point | Type | Meaning |
| --- | --- | --- |
| value | the schedule’s type | The value in effect now |
| source layer | enumerated | exception, weekly, default, or none |
| next value | the schedule’s type | The value after the next change |
| time to next change | an instant | Published as the instant of the next change, or a “beyond horizon” value with quality ok if there is none within 8 days. The runtime host turns the instant into seconds at frame time, so the point does not change every second |
| time to next occupied | an instant | Boolean and mode schedules only: the instant the next occupied period starts, or “beyond horizon”. While occupied it points to the following start, so it stays positive; it is never “now” or zero (owner decision, engine review point 7). The host converts it to seconds at frame time |

For a node schedule these come from the evaluator. For a field schedule, *value* is the controller’s Present\_Value read through the driver, and the rest are computed by the node from its copy of the schedule, marked as computed.

Sequences and fault rules bind to these like any other point. This is what fault rule AHU-0018’s `occ_schedule` input and the G36 routines’ mode inputs need. History records them like any other point, so a replay or a shadow run sees the schedule exactly as it was.

Quality carries schedule provenance: `ok`; `stale` when the node’s copy of a field schedule could not be refreshed; `bad, with its cause,` when the clock is not trusted or the schedule failed validation. A fault rule that asks for known provenance then reports NO\_EVAL through the runtime host’s existing input gate.

The 8 day horizon bounds the search for the next change. A schedule with no change inside it reports the “beyond horizon” value with quality ok, so a sequence bound to it keeps running and reads it as “not soon” instead of holding on a missing input.

### Commands

A node schedule may also command target points directly, through command authority. A schedule with no targets is valid: it exists only to feed sequences, fault rules and the workspace.

## Assignment by site model query

A schedule’s targets are written as rules, not as a point list. Each rule has:

- a **filter** in the site’s one filter language (the Haystack-style filter with a class test from the site model note), selecting equipment, spaces or groups: for example, all VAV boxes that feed spaces on floor 3;
- a **point class** on each match: for example its `Occupancy_Command`;
- optional **pinned** points to add and **excluded** points to remove by id.

**Resolution happens at publish, never at run time.** When a schedule revision is saved, or a site revision that changes the model section is published, the node resolves each rule against accepted facts in the published model and stores the concrete list. The evaluator only ever reads that stored list.

- Saving a schedule shows the resolved list and what changed since the last revision.
- Publishing a site revision that changes the model section lists, in its impact report, every schedule whose targets would change: points gained, points lost. The publisher sees it before publishing. The schedules service answers this question again at the commit; no answer refuses the publish, and another answer sends the change back to be planned again ([site-model.md](site-model.md), “What a label may move”). Lost points are released; gained points are commanded from the publish.
- A match with no point of the named class is listed as “no target”, not skipped silently.

**One schedule per point.** The Schedule level has one slot per point. A save or publish that would put two schedules on one point is refused, naming both. An operator override is not a second schedule and is unaffected.

**Equipment to schedule.** The same resolution answers the opposite question, “which schedule governs this zone?”, for the workspace, for occupant requests and for the binder. The site model stores no schedule link of its own in this design; see the ontology request below.

A point still has to pass command authority’s own gates: on the allow list, enabled, and with its recorded on-site test write, since a schedule is automation.

## Command authority

This section follows the command authority design, including its priority array model (“One priority array for every point”, AIO-780): every target, device array or virtual array, is commanded through the one path and resolved by its sixteen slots and relinquish default. It adds nothing to that design except the one request noted at the end, and where a rule below differs by array kind, command authority’s rule is the one that holds.

**Level.** Node schedules command at the Schedule level, the lowest of the seven named levels (slot 15 in the shipped default table). Everything else outranks a schedule: Sequence, Request, Agent, Demand, Operator, Emergency.

**Claims.** The schedule service is one writer. It holds one claim per target point, owned by the schedule; the revision is an attribute of the claim, so a new revision takes over without a gap. This is the same shape the sequence deployment note agreed for sequences.

- A change of value updates the claim, and command authority writes the device on change only.
- “No value” releases the claim, as command authority releases any claim. On a device array the slot is relinquished only if it is still the node’s, then read back. On a virtual array the point falls to the next node claim or the relinquish default; with no relinquish default nothing is written and the point shows “left at” the schedule’s last value.
- The claim has a short lease that the evaluator renews in memory at each 60 s re-check. Proposed lease: 5 minutes. When it is not renewed, the claim does not end there: it is held for the schedule's limit (“Failure”).
- The evaluator is a service with a thread of its own, so a frozen API does not stop it. Each start of it gets its own handle to command authority, and one that was given up can write nothing more ([supervision-recovery.md](supervision-recovery.md), “The supervisor”; design lead, 2026-12-23, AIO-1111).
- A change by something else follows command authority’s rule for a standing claim, as decided for sequences. On a device array an emptied slot is written again, paced, after a start of the node only once the schedule has spoken (command authority, “What a start does with each claim”), and another writer’s value in the slot is never fought. On a virtual array there is no empty slot: a value that is not one of the node’s is an outside value, the point is marked contested, the schedule’s claim stays in shadow, and the node writes again only where the device restarted into the point’s declared power-up value. The evaluator that is back after a start speaks for each of its claims: a value, or that it lets go.
- **Paced points.** On a binary or multistate virtual point every write waits the point’s minimum interval since the last. Entries closer together than that interval collapse: when the interval ends the node writes the value in effect then. The repeated hour when clocks go back is paced the same way.
- **No relinquish default.** A schedule is automation, so it claims a point with no relinquish default only where the point’s behaviour on loss is Hold or Safe value. A query match that fails this is listed in the resolved list as “no relinquish default”, as a match with no point is listed as “no target”, and is not commanded.

**Overrides.** An operator override is a claim at the Operator level on one point, with the end date the owner already decided on. While it stands, the schedule’s claim stays in the ledger as shadowed and keeps tracking the schedule. When the override ends, the point takes the schedule’s value for that moment, with no catch-up. The workspace shows scheduled value and effective value side by side for every target, and which level is winning.

A person who wants to change what the schedule does for everything it governs adds a one-off change to the schedule. A person who wants one point held adds an override. The workspace offers both from the same place and says which it is.

**Stop switch.** The all-automation switch stops node schedule commands as it stops any automation. Field schedules keep running, because they are in the controllers. The switch says so where it is shown. The agent stop switch removes the one-off changes agents made, at once, and lists them (decided 2026-12-19).

### Failure

Three things stop a node schedule from evaluating: the evaluator has failed, the clock is not trusted, or the stored revision fails its digest check.

Decided by the owner on 2026-12-19, following the decision already made for a failed active sequence: hold the last commanded values for a per-schedule limit (proposed default 60 minutes), raise an alarm at once, then release. The limit stands with the claim and counts from its last renewal, so command authority holds the claim and lets it go by itself, also when the evaluator is down or parked (design lead, 2026-12-23, AIO-756). Then each point follows its one behaviour-on-loss field (AIO-15); for the usual setting, release, a device array falls to whatever the controller does without the node, and a virtual array falls to its next node claim or its relinquish default, as command authority’s “Fixed or following” rule says for the end of the last claim, on a fixed or a shared point. A person can release sooner or extend the hold. The schedule points go to quality `bad` at once, not after the limit; when the evaluator is down, the node sets that in its place.

The case that cannot be held is a restart with an untrusted clock: the node does not know whether the values in the slots are right. It keeps what is in the devices for the same limit, then releases. Where the start finds nothing of the claim on the device, there is nothing to keep, and the start-up grace counts instead. Schedule claims are therefore exempt from command authority’s release of leased claims after a reboot; a sequence whose gap spans the reboot starts fresh, and demand response treats the untrusted clock as cannot tell (AIO-83).

A hard stop of the node leaves schedule values in BACnet slots, as command authority already records as its residual risk. The node schedule is still the usual choice (owner, 2026-12-19), so the measures command authority lists for a hard stop carry this risk: fast restart with the boot sweep, and a controller-side fallback where the controller offers one.

### One request to command authority

Editing a field schedule means writing Weekly\_Schedule, Exception\_Schedule, Effective\_Period or a Calendar’s Date\_List in a controller. These are configuration properties with no priority array. The repository rule is that nothing writes to equipment except through the command path, so the ledger needs a second kind of entry: a **property write**, recording writer, device, object, property, a digest of the value before and after, and the outcome, with a read-back. It needs its own right, separate from Write on a point. This is an implementation issue for `kelva-points`, listed at the end. Command authority now defines it as the device action entry, one kind shared with time synchronisation, reinitialise and acknowledge on the controller: off by default, sent only by command authority, and off at a site with a BMS unless enabled for the device (AIO-15).

## BACnet Schedule and Calendar objects

### Field schedules

Field schedules are the less common case. The usual arrangement is a node schedule commanding the occupied point a controller exposes; BACnet Schedule objects in controllers exist but are rarely used. The node supports them so that a site that does use them is visible and editable in one place. A field schedule is a Schedule object in a controller. The driver’s inventory already lists object types, so Schedule and Calendar objects are found at import like points. Each one is in one of two modes:

| Mode | The node | Source of truth |
| --- | --- | --- |
| Observed | Reads it, shows it in the same editor (read only), publishes its schedule points, and reports when it changes | The controller |
| Managed | Holds the schedule as a node revision, writes it to the controller, reads it back, and checks it on a slow cycle | The node |

**The slot a field schedule writes.** A field schedule writes each of its references at its Priority\_For\_Writing. On a point it references, that slot of the point’s priority array is shown as held by the field schedule, observed or managed, as command authority’s slot table says. Three rules follow:

- A node schedule on a point that a field schedule references is a second schedule on the point, refused at save or publish and naming the field schedule (“One schedule per point”). A field copy of the node schedule is the way to serve that point.
- The node never writes a slot a field schedule holds, at any level, and command authority’s takeover does not apply to it: the field schedule would write its slot again at its next transition, so a takeover would be a fight. A person edits a managed schedule instead, or for an observed one claims at another level or asks the owner of the system that wrote it. Where the Priority\_For\_Writing is the slot of one of the site’s levels (15, the Schedule level, by default), claims at that level on that point are refused as held by the field schedule, and the point is listed for a person, as the slot survey lists a slot used by another writer (bms-coexistence.md, “Rule 2”). Such a slot is not an orphan at start-up, raises no orphan alarm on the slow read, is not offered for takeover in the register, and does not count as a manual override (command-authority.md; fault-detection.md, AHU-0027).
- A field schedule with references the node does not know is shown with them unmapped; its slots are not read as the node’s.

Every imported field schedule starts as observed. A person with the manage right switches it to managed; the node’s first revision is then the controller’s content as read, so nothing changes in the building at the switch.

**Drift.** The node keeps a digest of what it last read or wrote. A check read (proposed: every 6 hours, and on demand) that finds different content raises an event. For an observed schedule the node takes the new content as a new observed revision. For a managed one it marks the schedule “diverged” and writes nothing; a person chooses to adopt the controller’s content or push the node’s. The node never fights another writer.

**One node schedule, many controllers.** A managed field schedule can be a *copy* of a node schedule. “Floor 3 occupancy” on the node can then be delivered two ways at once: as copies in the controllers that have a Schedule object for it, and as node commands to the points of controllers that do not. The target list shows which way each target is served, and why. A Schedule object writes one value to every reference, so a copy, and any managed field schedule, is allowed only where all its references take the same encoding: for an enumerated schedule one state map shared by every Multi-state reference, and for a Boolean schedule aimed at Binary objects time values held as Enumerated BACnetBinaryPV, not Boolean, with one active value for all. A target that does not share the encoding is served by node commands, and the target list names the difference. Copies are an option for sites that want a schedule to survive a node outage, not the default.

### Property mapping

| Model | BACnet property | Notes |
| --- | --- | --- |
| Effective period | Effective\_Period | Wildcard dates mean open ended |
| Exceptions | Exception\_Schedule | Period, time values and priority 1 to 16 map one to one |
| Calendar reference | Calendar object in the same device | The node writes a copy of the calendar’s entries to a Calendar object in each device that needs it and keeps the copies in step |
| Weekly table | Weekly\_Schedule | Monday first in both |
| Default | Schedule\_Default |  |
| No value | NULL |  |
| Value type | One primitive datatype | Recorded per field schedule: Boolean, Enumerated, Unsigned or Real; for an enumerated schedule, the one state map its Multi-state references share, and for Binary references the BACnetBinaryPV encoding and active value (“BACnet types and value encoding”) |
| Targets | List\_Of\_Object\_Property\_References, Priority\_For\_Writing | Read and shown; mapped to node points where the node knows them, and each mapped point’s slot at Priority\_For\_Writing shown as held by the field schedule (“Field schedules”). Not edited by the node in the first release |
| Health | Reliability, Out\_Of\_Service, Status\_Flags | Shown, and kept as the schedule point’s device flags, which the input gate reads. They do not change its quality |

### What does not map

- **Time zone.** A controller runs on its own local clock. The node reads the device’s local date and time, UTC\_Offset and Daylight\_Savings\_Status at each check, and raises an alarm when the device’s clock is more than 2 minutes from site time. The node sends BACnet time synchronisation only to devices a person has opted in (owner decision, 2026-12-19); the send is recorded in the command ledger.
- **Units.** Schedule values carry no unit in BACnet. A managed numeric schedule records the unit the device expects, and the node converts on write. A node schedule stores numeric values in its target points’ own unit, with the unit recorded; display units convert only in the workspace, or at the API when the caller asks ([units-locale-time.md](units-locale-time.md), owner question 1).
- **Device limits.** The number of time values per day and of exceptions a controller accepts is not readable. The node learns a limit only when a write is refused, reports it against the device profile, and makes no trial writes.
- **Wildcard times.** A schedule read with unspecified time fields is observed only.
- **Expired one-off changes.** The node removes them from the controller a set time after they pass, so the exception list does not fill up.

### Not in the first release

- **Serving Schedule objects from the node’s own BACnet device.** The owner decided the first release serves a minimal device only. rusty-bacnet’s server already has both objects with the full calculation, so this is cheap to add with the point mirror later.
- **Schedules of an existing BMS.** A BMS can push its schedules into controllers. Where it does, a field schedule the node manages would diverge at every push. Those stay observed until a person turns the BMS’s push off for that schedule. How the BMS does this was not checked and goes to the coexistence note (AIO-19).
- **Haystack and Modbus.** Schedule values held as points are read like any point. No schedule editing over either protocol.

## Following schedules

Added on 2026-12-20 (owner decision, question 7). People think about schedules by place: the site's holidays, a building's hours, a tenant floor that opens earlier. Without layers, a building with three tenant floors needs three full copies of the building's week and holidays, which drift apart. A schedule may therefore **follow** a parent schedule of the same value type, and store only what differs:

- **Offsets**, for Boolean and enumerated schedules: start earlier or later and end earlier or later, in minutes. A start offset moves each change from unoccupied (false) to any other value; an end offset moves each change back to unoccupied. Changes between occupied and standby do not move. Offsets apply to the parent's weekly periods and to the periods of its exceptions alike. They are wall-clock minutes applied before the local lookup, so on the day clocks go forward a period moved into the skipped hour starts at the first instant after it, as the parent's own entry would.
- **Days of its own**: any weekday may replace the parent's day outright.
- **Exceptions of its own**, in the site's named bands like any schedule. In the flattened Exception\_Schedule the follower's own exceptions come first and the parent's after, so at equal exception priority the follower wins the tie.
- **Targets of its own.** The parent's resolved target list drops every point a follower names, and the preview shows the move. Each point still has one schedule. A point that moves between a parent and a follower moves its claim in one ledger transaction, as a new revision does: nothing is released in between, so the point never drops to the slot beneath or its default.

Number schedules may follow with no offsets: a copy of the parent plus their own exceptions.

**Flattened at save.** When a parent or a follower is saved, the node computes each follower's full document (effective period, weekly table, exceptions, default) in this note's model and stores it as a new revision of the follower, citing the parent's revision. A parent revision with a future start gives each follower a revision with the same future start. A site model publish that changes a follower's own targets changes its parent's resolved list too, so the two are resolved together. The evaluator, the schedule points, the preview and field copies read only flattened documents, so nothing that evaluates or delivers a schedule knows about parents, and principle 5 holds for every document a controller sees. Calendar references stay references. A follower's field copy runs its old content until the node's property write lands, and the target list shows it as pending. A refused push (a device limit on exceptions is likelier once exceptions are inherited) leaves the copy diverged, shown as such, with the node's revision kept.

**One save.** Saving a parent is one action across the parent and every follower it changes: all get their new revision, or none does. The preview covers each of them, with the points that change now in each.

**Refused at save, with the cause named:**

- more than three levels (site, building, zone), or a cycle;
- a start offset that would pass the shifted end of its period;
- an offset that would carry a period across midnight (a shifted exception falls on a date pattern, and the day after a pattern cannot always be written as a BACnet date);
- a parent's change that puts a follower outside the follower's own limits (never clipped);
- a missing right on any follower that would get a new revision.

These refusals apply only to raising or adding content. A removal re-flattens the followers and is never refused for a follower's rights or limits: the agent stop switch removing agent-made one-offs, a one-off reaching its end, or a person removing a one-off. Lowering authority is never blocked (command authority). A follower that a removal leaves outside its own limits is saved as flattened and marked “outside limits” for a person with the manage right; it is never clipped.

| Scope | Holds | Edited on |
| --- | --- | --- |
| Site | Calendars; site hours if the site keeps one; working hours for alarms and notifications | The site's schedules list |
| Building | Its hours, following site hours or standing alone; it may name calendars of its own | The same list, filtered to the building |
| Zone, tenant or group | A follower of its building, or a schedule of its own, with targets by query | The same list, indented under its parent |
| Device | No schedule logic. How each schedule reaches the device (node commands, or a field copy of the flattened content), the device's own Schedule and Calendar objects, and its clock | The device's page |

## BACnet types and value encoding

Added on 2026-12-20. Kelva uses BACnet's date, time and schedule types as its own, by name, in the store, the API and the editor, so a schedule read from any controller can be shown, edited and written back without loss. Brick, Haystack and 223P define no schedule model, so BACnet is the one complete vocabulary. Clause numbers come from rusty-bacnet's sources at `f7b6df9`; the text of the standard was not read.

| BACnet type | Clause | Kelva JSON | Note |
| --- | --- | --- | --- |
| Date, as a pattern | 20.2.12 | `year`: a year or `any`; `month`: 1 to 12, `odd`, `even` or `any`; `day`: 1 to 31, `last`, `odd`, `even` or `any`; `weekday`: `mon` to `sun` or `any` | Month 13 and 14 on the wire are odd and even; day 32, 33 and 34 are last, odd and even |
| Time | 20.2.13 | `"07:30:00"`; hundredths only in a field schedule's copy, kept as read so a write back is exact | Node schedules store whole seconds and the editor works in minutes; a time with unspecified fields is observed only |
| DateRange | 21 | `start` and `end`, each a date or null | null is an unspecified date: that side is open |
| WeekNDay | 21 | `month` as above; `week`: 1 to 5, `last`, `second_last`, `third_last`, `fourth_last` or `any`; `weekday` | Weeks 6 to 9 on the wire are the last seven days of the month and the three seven-day blocks before them |
| CalendarEntry | 21 | one of `date`, `range`, `week_n_day` | A Calendar's Date_List |
| TimeValue, DailySchedule | 21 | `time` and `value` (null is no value); a day is a list of them | |
| SpecialEvent | 21 | `period` (an `entry` or a `calendar` id), `time_values`, `priority` 1 to 16 | The label, band, author and end Kelva keeps beside it stay in the node |
| Device clock | 21, Device object | DateTime, UTC_Offset, Daylight_Savings_Status | UTC_Offset counts minutes west of UTC, the opposite sign to ISO 8601; the driver converts it at the edge |
| Timer states | 12.57 | `idle`, `running`, `expired` | The state names of every window (“Time across the node”) |

The API names document fields as the BACnet object does (`effective_period`, `weekly_schedule`, `exception_schedule`, `schedule_default`, `date_list`, `priority_for_writing`). A Kelva-only field (limits, bands, target rules, the parent and its offsets) uses a name BACnet does not, so a reader can tell what would reach a controller.

**Values at the target.** A value is encoded as the primitive the target's Present_Value takes:

| Kelva value type | Binary Value or Output | Multi-state Value or Output | Analog Value or Output |
| --- | --- | --- | --- |
| Boolean | Enumerated BACnetBinaryPV, inactive 0 or active 1, by the target's active value | Refused | Refused |
| Enumerated | Refused unless the set has two values and the target records which is active | Unsigned state number 1 to N, from the target's state map | Refused |
| Number with a unit | Refused | Refused | Real, in the target's unit |

**Active value.** A Binary target records which schedule value is written as active: for an occupied command, true or occupied; for an unoccupied command, false or unoccupied. This is Kelva's own field, accepted by a person with the target. BACnet's Polarity property is applied inside the device, between the physical state and Present\_Value, so the node writes the logical Present\_Value and never reads Polarity for this; applying it as well would invert a reversed point twice.

**State maps.** An enumerated schedule records, for each Multi-state target, which state number each value takes. The map is proposed from the object's State_Text at commissioning and accepted by a person. A target with no map is not commanded and is listed as “no state map”, as a match with no point is listed as “no target”. A map can go stale when firmware or configuration reorders State\_Text or changes Number\_Of\_States, and the node would then write a number that means something else. The node reads both with the point’s check read and at every inspect, and keeps the values the map was accepted against. Any change voids the map: the schedule’s claim on the target is released through command authority, an event is raised, and the target shows “no state map” until a person accepts a map again, as command authority treats a changed write model.

**Occupancy modes** (owner decision, question 9). Kelva ships one mode set with fixed names: occupied, standby, unoccupied. Haystack's `occ`, `standby` and `unocc` markers and Brick's `Occupied_Mode_Status` and `Unoccupied_Mode_Status` map onto it; Brick's point names already use Occupied, Standby and Unoccupied. A site may add values but cannot rename the three, so library content and sequences can rely on them.

- **Where a mode applies.** A mode states the scheduled use of a place: a space, a zone or a group of them (principle 3). Written to equipment, it is that equipment's commanded occupancy mode for the places it serves. The terms therefore apply to both spaces and equipment, and a schedule point carries the mode of the places its targets serve.
- **Guideline 36 group modes.** The library's routines take one of six group modes (occupied, cool-down, setup, warm-up, setback, unoccupied; library #211), and none of them is standby. A schedule never writes a group mode. Occupied maps to occupied. Unoccupied leaves the sequence to choose among unoccupied, setback, setup, warm-up and cool-down from the zone conditions and the time to next occupied. Standby has no group mode, so the routine that derives the group mode decides how a zone in standby is served. That mapping is library content, and Kelva adds none (standing rule 7).
- **223P** describes sensed occupancy, not a scheduled mode. Unoccupied can be written there as Occupied false, and standby has no match, so 223P links only as a close match in the ontology's optional alignment graph.

## Time across the node

Added on 2026-12-20 (owner decision, question 8). Every timed feature in the node takes one of three shapes, with one type each and one evaluator.

| Shape | What it is | Used by |
| --- | --- | --- |
| State schedule | This note's schedule: a value at every instant, never replayed | Equipment schedules, working hours, class quiet hours, tariff windows and the demand target, the optimal start daily sample, and personal quiet hours, which become the person's Boolean schedule with no targets, edited in the same week editor. Only the person and the notification service read and change their own quiet hours; they need none of the schedule rights, are not rows on the site timeline and are not returned by reads by place |
| Window | A start and an end, shown in site time, in state idle, running or expired. A window that ends a claim keeps the claim's clock (below); every other window stores UTC instants | Overrides with an end, occupant requests, shelves, maintenance marks, out-of-use reviews, remote access windows, demand events, one-off changes |
| Job | Housekeeping at set local times, with its next run from the schedule evaluator | Backups, field schedule check reads, digests and the morning brief, monthly reports, removal of expired one-offs from controllers, certificate renewal checks |

- **A window is absolute.** A 4 hour maintenance mark set just before clocks go back lasts 4 real hours. Every window has an end, as a UTC instant or as a duration on the boot clock.
- **A window that ends a claim is a view of the claim.** Several after-hours requests can stand behind one Request claim: each is its own window, and the claim ends with the latest of them ([command-authority.md](command-authority.md), “Two writers at one level”). For overrides with an end, occupant requests and demand events, command authority's clock rules decide: the end runs on the boot clock, a wall-clock end exists only if the clock was trusted when the claim was made, and an end set while the clock was untrusted is a duration that does not outlive its boot. The window shows that duration counting down, with no UTC end.
- **Outside the window shape.** An until-released override has no end and is not a window; it stays in the override register with its review date, and the review date is a reminder in the register, not an entry in Ending soon.
- **One list of what ends soon.** The “Ending soon” view of the alarm handling note reads every window kind through one query.
- **A one-off change stays a special event.** It must reach a controller, so it is stored in local wall time inside its schedule, and shown as a window with its end and time left.
- **A job catches up once.** A job missed during an outage runs once at the next start and is recorded as late. A job due at a local time in a skipped or repeated hour runs once for that local date, at the first instant after a skipped hour. Jobs wait for a trusted clock. A missed schedule change is still never replayed: a job is housekeeping, not equipment intent. The close of a month for the site summary is one job per month, so each missed month is closed ([operator-workspace.md](operator-workspace.md), “The month as a record”).
- **A job never writes by itself.** Removing expired one-offs from a controller is a job that asks command authority for a property write, after it checks the field schedule's drift digest; a diverged schedule gets no write. The job timer lives in `kelva-node` and reads next-run instants from `kelva-schedules`.

## Brick, Haystack and 223P

Added on 2026-12-20. None of the three models a schedule or a calendar; they name what a schedule writes. Kelva maps its outputs to them and keeps the schedule itself as node data.

| Kelva concept | Brick 1.5.0 | Haystack 4.0 | 223P |
| --- | --- | --- | --- |
| A schedule, a calendar | none | none: a schedule is an `sp` point | none |
| Commanded occupancy | `Occupancy_Command` | `occ` or `unocc` | Occupancy enumeration, sensed rather than scheduled (Occupied true or false); close match only |
| Occupancy mode | `Occupied_Mode_Status`, `Unoccupied_Mode_Status`, `Occupancy_Status` | `occ`, `standby`, `unocc` (readiness modes of a space) | no standby; close match only |
| A one-off occupied period | `Temporary_Occupancy_Status` | none | none |
| A scheduled setpoint | `Schedule_Temperature_Setpoint`, the `Occupied_` and `Unoccupied_` setpoint classes | `effective sp` | none |
| Time to next occupied; scheduled against effective occupancy | none (asked in ontology #36) | `effective` marks the value in effect | none |

Ontology #36 is to gain the three occupancy mode terms in its core module, in Brick's wording, applying to spaces and equipment, with their relation to the library's six group modes stated in their definitions. 223P links only as a close match in the optional alignment graph (the Open Control lead's note on #36, 2026-12-20).

## Engine, sequences and fault rules

**Schedules are evaluated by the node, not by an engine program.** Three reasons:

1. The engine reads no wall clock. `CalendarTime` derives calendar fields from model time with time zone 0 and no daylight saving rules (read in the source at `a6f44d6f`). It cannot say what the local time is in the building.
2. A schedule written as a program would make every holiday a new program revision. The owner decided a changed sequence is a new revision warmed in shadow. An operator adding a late opening cannot wait for that.
3. Schedules must reach field controllers as BACnet objects. A block graph cannot.

**Engine instances receive schedule facts as inputs.** The runtime host samples schedule points at frame start like every other input, through the same gate for quality and age. A schedule change is therefore seen at the next frame, at most one frame period late (1 to 60 s).

**Where an input binds.** When the schedule commands a real point on the equipment, such as an AHU’s occupancy command, a rule or sequence on that equipment binds to the device point. It then sees the effective value, overrides included. When there is no such point, a person binds the input to the schedule point by hand. *Time to next occupied* has no class in Brick or in the extension today, so it is hand-bound until the ontology request below lands.

### Absolute model time (OCE-1224)

The engine owner decided each block class will carry one of three kinds of time dependence. For schedules the consequences are:

| Kind | Classes named in the engine review (unverified per class) | What it means here |
| --- | --- | --- |
| Differences only | Timers, dwell classes | A program fed by schedule points needs nothing more. This is the shape Kelva content should have. |
| Anchored to a parameter | `Sources.Pulse`, `SampleTrigger`, `TimeTable`, `Sources.Ramp`, `Sources.Sin`, sampled `Discrete` | Not a schedule. A `TimeTable` repeats from a start parameter in model seconds and knows no weekday or holiday. |
| Calendar origin | `CalendarTime`, `CivilTime` | The program works out its own date from model time: no zone, no daylight saving, none of the site’s calendars. It can disagree with the site schedule by the zone offset. |

Proposed node rules:

- The node refuses a program that contains a calendar-origin class, at admission. The one exception is eight library rules that count events with `CivilTime` and take no date from it; the runtime host note lists them (amended 2026-12-19, AIO-198). When the catalog field exists, the node reads the kind from it.
- Until the field exists, the node matches the class names above, and treats the list as incomplete.
- Kelva asks the library to keep date logic out of routines and fault rules: take occupancy, mode and time to next occupied as connectors. The two G36 routines and AHU-0018 already do.

**Engine pin advances do not touch schedules.** Schedules are node data with no engine artefact inside. A requalification pass after a pin advance replays the recorded schedule points from history and never re-evaluates a schedule.

This note asks nothing new of the engine.

## Demand response and optimal start

Neither changes a schedule. Both read it and act at their own level.

**Optimal start** is a sequence. It reads *time to next occupied* and the zone conditions, and commands at the Sequence level before occupancy begins. The schedule goes on saying “unoccupied until 07:00”; the workspace shows the sequence running the plant early and why. A controller with its own optimal start works from its own Schedule object, which is one more reason to keep that object correct through a managed field schedule.

**Demand response** acts at the Demand level, above Schedule and Sequence. The demand response note (AIO-58) owns the strategies. From schedules it needs only read access: is the space occupied, when does that change, what is scheduled during the event window. Pre-cooling before an event is a sequence reading the same points.

**Occupant after-hours requests** are bounded claims under command authority’s Invoke right, not schedule edits. The schedule service contributes two things: the answer to “which schedule governs this zone”, and the comparison of scheduled and effective occupancy, from which the node keeps its after-hours use records (next).

### After-hours use records

Added on 2026-12-21 (AIO-926). From v0.16 Tenants the node keeps one list of the air that ran outside the schedule, with the tenant it was for. Comparing scheduled with effective occupancy gives the hours, but not who asked, and that cannot be worked out later.

The owner decided that day that these records are kept from v0.8 (moved to v0.16 on 2026-12-22, owner), that they outlive the occupant request behind them, that overlapping requests are all kept, and that the statement per tenant follows the first release. The rest is the design lead’s, and the calls a site would notice are marked.

**Two facts, kept apart: what was asked, and what ran.**

- *Asked* belongs to the ask: a start and an end, as they were asked. The actual start and end stand beside them, and the asked times are never overwritten.
- *Run* belongs to the place: every span in which effective occupancy was occupied while the **base schedule** said it was not. The base schedule is the resolved schedule with its one-off changes left out; the evaluator is pure, so it gives that value from the same revision. A one-off to stay open late therefore counts as after-hours use here, while the high-use check of [metering-energy-emissions.md](metering-energy-emissions.md) counts it as occupied, because there it is expected use. Without the base schedule, “stay open until 21:00 tonight” would count as no use at all, because the schedule itself then says occupied.

| A record holds | From |
| --- | --- |
| Spaces | The space asked for, or the spaces the occupied point serves |
| Tenant | One tenant or *unassigned*, and where it came from: named on the ask, the space’s tenancy, a confirmed correction, or assigned by a person |
| Source | Occupant request, one-off change, operator override, the controller itself (a button or its own schedule), or not known |
| Asked | Start and end; empty when nobody asked through the node |
| Actual start and end | When the ask really began, an early start to be ready included, and really ended, with the cause of an early end. For a request both are the request’s own ([after-hours-requests.md](after-hours-requests.md), “What a request keeps”); for a one-off or an override they are when it took effect and when it ended |
| Ran inside the ask | The part of the place’s run that falls between the actual start and the actual end; *not known* for any part that could not be read |
| Overlap | Whether another record covers part of the same time and place. It is a yes or no and never says whose |
| Links | The request, exception or claim behind it, and the schedule revision and tenant change used |

- **One record per ask and tenant.** Overlapping after-hours requests on shared equipment are all kept and the air runs until the latest end (owner, 2026-12-21, AIO-159). If A asks for 18:00 to 22:00 and B for 18:00 to 20:00, the place ran from 18:00 to 22:00, A’s record shows four hours and B’s shows two, each with the overlap mark. B is never shown the hours A added. The node does not divide shared hours.
- **Several tenants behind one ask.** An override or a one-off on an air handler can reach suites of several tenants. It makes one record for each tenant and one unassigned for the rest, each with its own spaces.
- **A space’s run is read at the space.** It comes from the zone’s own occupied point, never from the air handler’s where a zone has one. Otherwise tenant B would show hours each time A books air on the same air handler. Where no point below the air handler exists, its point is used and the record says “read at the air handler”, because those hours may be somebody else’s.
- **No hour is left out because of how it started.** A run, or a part of one, that no ask covers gets a record of its own with nothing asked. A part shorter than 5 minutes (proposed) stays on the place’s run and gets no record.
- **Where the tenant comes from.** A tenant named on the ask wins. Otherwise it is the tenancy of the space on that site day ([site-model.md](site-model.md), “Tenants”), and this is always so for a request from a tenant app, a wall button, the controller’s own schedule and an override, which name nobody. A vacant space, or one with none recorded, gives *unassigned*: a state, not a guess.
- **A one-off change, or a request staff send for somebody, may name a tenant;** a one-off may also carry a ticket number, for a request taken by phone. The right to make the change is enough to pick “the tenant of this space”, shown without a name to a person who does not hold Read tenant records; naming any other needs Tenant work. An agent’s one-off names nobody. The ticket number is at most 20 digits, `-`, `/` and `.`, with no letters, because it stays in the schedule’s revisions, where a caller’s name could not be erased. The record does not copy it.
- **Midnight, tenancies and clock changes.** Times are instants, so a record that crosses midnight is one record and a night when clocks change counts the hours that passed. A tenancy ends at midnight on the site’s clock; a record still running then ends there and a new one opens for whoever holds the space next. A read for a period returns every record that touches it, with the hours inside the period.
- **What cannot be read is not known.** Time when effective occupancy was stale or bad, its device was lost, the node was off or its clock was not trusted is *not known* and shown as such. A last value is never held over it. A place with no effective occupancy to read has every hour not known, and its records still hold what was asked.
- **Asks that never began.** A refused request, and one with no actual start (cancelled while waiting or starting, missed, or could not start), makes no record.
- **Field schedules.** For a managed field schedule the base schedule is the node’s own revision. For one the node only observes, it is the copy last read, whole: a one-off made at the controller cannot be told from an event, so it counts as schedule and its hours are not after-hours use. While that copy is stale the run is *not known*, and so it is where no schedule governs the space.
- **A point that flaps.** Runs less than 1 minute apart are one run. A point keeps at most 100 runs per site day; past that the rest of the day is one span marked “flapping” and *not known* (both proposed).
- **Units only.** Rates, minimum hours, free hours and charges are commercial and not in the node.

**What a request does is not settled here.** What it commands, booking ahead, restarts, and the closed lists of statuses and causes that a record reads belong to [after-hours-requests.md](after-hours-requests.md) (AIO-159). The node keeps no repeats (owner, 2026-12-21, AIO-159), so a weekly booking is separate requests, and each gets its own record, opened at its actual start.

| Table | Kind | Key |
| --- | --- | --- |
| After-hours use | Ledger record: opened, ended, closed; written only by the node | `ah_…` |
| Its spaces | Rows of the record | `ah_…/n` |
| Tenant assignment | Append-only log: tenant, where it came from, the tenant change, who and why. The newest is the record’s tenant, and earlier ones stay | `ah_…` and ordinal |
| Waiting correction | Append-only log: the tenant a tenant change gives, then its outcome as a further row: accepted, declined or replaced by a later one | `ah_…` and ordinal |
| Run | Append-only log of spans per occupied point, with quality and the base schedule’s revision | Point and ordinal |

All are in the node store and belong to `kelva-schedules`. The person-assigned tenant is therefore never written into the row the node writes.

**Reading.** Reading needs the Read tenant records right, and assigning a tenant or confirming a correction needs Tenant work ([settings-and-rights.md](settings-and-rights.md)). A tenant app does not read these records; it reads the status of its own requests. A billing system reads them by period, place and tenant through one paged API read, as JSON or CSV. The read also answers “changed since this cursor”, so an assignment made after a month was read is not missed. The records are in the bundle, not in the site export.

**How long.** They are kept for the node’s life (design lead), because a billing dispute can come later than the 13 months a request keeps its occupant’s reference. An administrator may prune records older than a chosen date after exporting them, as for the audit trail, and the pruning is an audit record. A record never holds the occupant’s reference. It links to the request, whose row stays when the reference on it is blanked ([node-lifecycle-security.md](node-lifecycle-security.md), “Occupant data and privacy”).

**Tests the build owes.** A one-off that extends the evening gives its hours; A and B as above; the overlap mark holds nothing that names or counts the other tenant; a run with no ask; B’s zone stays dry while A’s air runs on the shared air handler; a request missed or cancelled while waiting; a point that flaps all night; an override across two tenants; a record across midnight, across the end of a tenancy and across both clock changes; a stale point, a lost device and a restart part way each give *not known*; an ask ended early keeps its asked end; a one-off by an Operator that names a tenant who does not hold the space is refused; a ticket number with a letter is refused; a tenant app and an agent are refused the read; an assignment after a cursor is returned by the next read.

**The equipment timeline.** For any equipment, the workspace draws one timeline of the schedule, overrides, demand events and sequence activity, built from the schedule revision and the claim ledger. A person asking “why is the fan on at 05:30?” reads the answer off it. It is the “why” panel’s Timeline tab; the site timeline, every site schedule as a row, is what the Schedules page opens on (“In the workspace” below; [operator-workspace.md](operator-workspace.md), “Where each page lives”).

## Other services that read schedules

**Alarms and events (AIO-10).** An alarm route step and an alarm class’s quiet hours ask whether it is working hours now. A calendar is dates only, so “working hours” is a Boolean schedule with no targets, and the alarm service reads its schedule point like any other reader. A rule that depends only on the day (“not on public holidays”) names a calendar and asks whether it is active today. The schedules service offers both questions through one small read interface.

The schedules service raises its own conditions (cannot evaluate, field schedule diverged, device clock drift, write refused; clock not trusted is posted once, by the clock trust gate) through an interface it declares and `kelva-node` wires to the alarm service. The two crates do not depend on each other.

**Histories (AIO-55).** Schedule points are recorded like any other point.

## Operator edits, limits and audit

### Rights

| Right | Allows |
| --- | --- |
| View | See schedules, calendars, previews and history |
| Edit one-off changes | Add, shorten or remove a one-off change, inside the schedule’s limits |
| Edit events and calendars | Exceptions by date or calendar, and calendar entries |
| Edit weekly | The weekly table and default |
| Manage | Create and delete, value type, targets, limits, observed or managed mode, edits outside the limits |

These become cases for the permission check (AIO-113).

### Limits

Each schedule carries limits set by a person with the manage right:

- allowed values: a numeric range, or a subset of the enumerated values;
- a time window, for example “occupied no earlier than 05:00 and no later than 23:00”;
- the longest one-off change (proposed default 24 hours);
- how far ahead an edit may reach (proposed default 13 months).

An edit outside a limit is refused with the limit named. It is never clipped to fit.

### In the workspace

Decided by the owner on 2026-12-20 (AIO-107): the Schedules section opens on a site timeline. Every site schedule is a row on one day or week axis, with followers nested under their parents, field schedules marked as observed or managed, and now marked. A row opens the week editor. Calendars have a month view. The rows come from the reads of schedules by place with their source and the preview across a parent and its followers (AIO-105).

### Revisions

Every save creates a new numbered, immutable revision of the schedule or calendar: a canonical document with a digest, its author, the time, a reason, and the revision it replaced. Before saving, the editor shows a preview of the next 14 days, old against new, and how many points change value right now.

An edit inside the limits takes effect on save (owner decision, 2026-12-19). A revision may instead carry a future start. Going back is saving an earlier revision as a new one. Checks at save: one value type throughout, times in order, limits, entries inside a daylight saving transition (warning), target conflicts, and for a managed field schedule a read-back after the write.

### What is recorded

| Record | Holds |
| --- | --- |
| Revision saved | Who, when, reason, the difference from the previous revision, digest |
| Value change | Instant, from, to, layer, schedule revision, calendar revisions, zone data version |
| Transition not applied at the time | Changes that fell inside an outage or an untrusted-clock period |
| Command | Already in the claim ledger |
| Field write | Property write entry: device, object, property, digests before and after, outcome |
| Drift | What changed in the controller, and whether a person adopted or pushed |
| Clock | Node clock trust changes, steps, device clock drift |
| Target change | Points gained and lost at a schedule save or a site model publish |

Immutable revisions with digests are the shape the audit and signing design (AIO-17) needs for regulated sites later. No claim is made now.

## AI off and AI on

**AI off.** Everything in this note works. No part of evaluation, editing, delivery or audit calls a model.

**AI on.** An agent reaches schedules only through the API, with the same rights checks as a person.

- It can read schedules, calendars, the preview, the timeline and drift reports. The preview is the same pure function the node runs, so an agent can test an idea before proposing it.
- It can propose any edit. A proposal is a draft revision with the agent’s reasons; it does nothing until a person saves it.
- Decided by the owner on 2026-12-19: an agent with the right may add a one-off change directly, inside tighter limits set per schedule for agents (proposed default: at most 4 hours long, starting within 24 hours). The change is marked as agent-made in the schedule and in the audit record. It is refused as a whole when a target of the schedule, or of one that follows it, is closed to agents, and taken out when a target closes later ([command-authority.md](command-authority.md), “Points that agents keep off”; owner, 2026-12-24).
- It may never change the weekly table, calendars, targets, limits or a field schedule’s mode.
- The agent stop switch blocks new agent changes and lists the agent-made one-off changes still in effect, with one action to remove them.

Every refusal names the limit or right that caused it, so an agent can correct its request without guessing.

## Storage, evaluation and tests

**Crate.** `kelva-schedules`, a site service. It uses the site model for target resolution and `kelva-points` for the latest-value table and the command path. It never calls a driver to write.

**Ids.** `sc_` plus a ULID for a schedule and `ca_` for a calendar, never reused, in the site model’s id style.

**Tables (SQLite).** Schedule and calendar heads; immutable revisions holding the canonical document and digest; resolved targets per schedule revision and site model revision; field schedule records (device, object, mode, datatype, last digest, the node schedule it copies); the event records listed above. Formats stay at revision 1 and change in place.

**Bounds.** A schedule document is refused past fixed sizes, checked before parsing work is done. Proposed: 96 time values per day, 500 exceptions per schedule, 1,000 entries per calendar, 5,000 targets per schedule. The same bounds apply to content read from a controller, which is untrusted input.

**Evaluator.** One task. It keeps each node schedule’s next change instant, sleeps to the earliest, and re-checks all of them every 60 s. A revision save, a site model publish and a clock event each trigger a fresh evaluation.

**Driver contract.** Reading a field schedule is not a point read. The BACnet driver gains one typed capability, “schedules”: read a Schedule or Calendar object whole, with the device clock, into the node’s model. Writing goes through the command path as a property write. Other drivers do not offer it. This is a small addition to the accepted driver binding design.

**Tests the first build owes**

- The evaluator against rusty-bacnet’s Schedule calculation as an independent oracle, on generated schedules, in UTC where the two must agree exactly.
- Zone tables: forward and backward transitions, a half-hour daylight saving zone, a southern hemisphere zone, a zone with no daylight saving, 29 February, wildcard dates, week-and-day patterns at month ends.
- Clock: untrusted at start, step forward, step back, restart on a transition instant.
- Delivery: release on “no value”, shadowed under an override and return, another writer’s value in the slot, lease expiry with the evaluator stopped.
- Delivery to a virtual array: release falls to the next claim, the relinquish default or “left at”; an outside value marks the point contested and nothing is written; entries closer than the minimum interval collapse on a binary point; a target with no relinquish default and behaviour on loss Release is not commanded.
- Encoding: a reordered State\_Text voids the map and stops commands; a field copy over two differently numbered Multi-state targets is refused; a reversed Binary point is written its logical value; a field schedule's Priority\_For\_Writing at slot 15 refuses the Schedule level on its points, and that slot is not listed as an orphan at boot, raises no alarm on the slow read and offers no takeover.
- Following: a tie at equal exception priority goes to the follower; an agent stop removal re-flattens a follower that lacks the right; a target moved from parent to follower never drops to its default.
- Field: round trip of every mapped property, refused write, drift in both modes, a calendar copy out of step, a device clock an hour off.
- Targets: resolution change at a site model publish, two schedules on one point, a match with no point.

The simulation bench needs a simulated controller with Schedule and Calendar objects and an adjustable clock. rusty-bacnet’s server has the objects.

## Owner decisions needed

Asked one at a time as decision cards, in this order.

| # | Question | Recommendation | Status |
| --- | --- | --- | --- |
| 1 | Where does a schedule live by default? | Recommended controller first. Decided otherwise: chosen per site at commissioning, with no fixed default. The owner’s note: the usual arrangement is the node schedule writing the occupied point the controller provides; controller Schedule objects are rarely used. The workspace lists the node schedule first, and field schedules are observed first, managed by choice. | Decided 2026-12-19: chosen per site |
| 2 | When does an operator’s edit inside the limits take effect? | On save, with preview and audit. The alternative is a second person’s approval for every edit. | Decided 2026-12-19: on save |
| 3 | What does a node schedule do when it cannot evaluate (evaluator failed, clock not trusted)? | Hold the last values for a per-schedule limit (default 60 minutes) with an alarm, then release. The alternatives are hold until a person acts, or release at once. | Decided 2026-12-19: hold, then release |
| 4 | May the node correct controller clocks? | It always checks and alarms on drift. It sends time synchronisation only to devices a person has opted in. The alternatives are never, or always. | Decided 2026-12-19: opt-in per device |
| 5 | What may an agent do to a schedule? | Add bounded one-off changes directly, inside agent limits; propose everything else for a person to save. The alternative is propose only. | Decided 2026-12-19: bounded one-off changes |
| 6 | File the requests in the next section publicly now? | Yes: two in RB, two in OCL. Technical content only. | Decided 2026-12-19: the two OCL requests only |
| 7 | Build following schedules (site, building, zone), flattened at save? | Yes, in v0.8 Schedules | Decided 2026-12-20: yes, in v0.8 Schedules |
| 8 | One time vocabulary: personal quiet hours as a schedule, every time limit a window with one Ending soon list? | Yes | Decided 2026-12-20: one vocabulary |
| 9 | Ship one occupancy mode set (occupied, standby, unoccupied) with fixed names, state numbers mapped per target? | Yes | Decided 2026-12-20: ship the three modes |

Settled without a card, because each follows a decision already made: a diverged field schedule is never overwritten without a person (never fight); a schedule’s claim is rewritten only into an empty slot; the first release serves no Schedule objects from the node’s own device.

## Requests to other repositories

Nothing is asked of the engine. The owner decided on 2026-12-19 to file the ontology and library requests now: [open-control-ontology #36](https://github.com/jscott3201/open-control-ontology/issues/36) and [open-control-library #294](https://github.com/jscott3201/open-control-library/issues/294). The two rusty-bacnet requests wait until a site needs controller schedules.

| Where | Request | Why |
| --- | --- | --- |
| rusty-bacnet (RB) | In `bacnet-ops`, a typed read of a remote Schedule or Calendar object whole, with the device’s clock properties, and a write of Weekly\_Schedule, Exception\_Schedule, Effective\_Period and Date\_List with read-back under the existing write policy. First step: confirm what already exists. | Field schedules, observed and managed |
| rusty-bacnet (RB) | Offer the Schedule calculation as a function of the schedule content and a local date and time, usable without a served object. | Independent oracle for the node’s evaluator; one reading of the clause across the stack |
| open-control-ontology (OCL) | Terms for schedule-derived points with no class today (time to next occupancy, scheduled against effective occupancy), and a relation from a space or equipment to the schedule that governs it. The library’s dictionaries note that neither ontology has a schedule concept. | Binding schedule inputs without hand work; “which schedule governs this zone” in the graph |
| open-control-library (OCL) | State as a convention that routines and fault rules take occupancy, mode and time to next occupancy as connectors and contain no calendar-origin class. | Keeps Kelva content on a differences-only time base and on the site’s real calendar |

Inside Kelva: a property write entry in the command ledger (`kelva-points`), and a “schedules” capability on the BACnet driver (`kelva-drivers`). Both are in the list below.

## Amendments after the cross-feature reviews

Made on 2026-12-19, in place in the text above, by owner decision (fold the review corrections into the accepted notes). Sources: the command and safety review (C, G) and the data flow review (DF). No owner decision of this note was changed; item 7 is flagged for the owner.

1. Targets are resolved when a site revision changes the model section, cited by revision number and section digest (DF3).
2. Time to next change and time to next occupied are published as instants, with a “beyond horizon” value at quality ok; the host converts to seconds at frame time, so a sequence does not hold over a long holiday and the point does not change every second (DF8; AIO-91).
3. The quality state is “bad” with its cause, not “fault” (DF9).
4. Numeric schedule values are stored in the target points’ own unit (DF11).
5. Schedule and calendar content is an operated field; its revisions never move the site revision (DF14; AIO-17).
6. One clock trust gate (AIO-83) answers for every service; schedule claims keep the decided 60 minute hold and are exempt from the boot release; “clock not trusted” is posted once, by the gate (C2).
7. Flagged: after the decided hold, the schedule releases by letting its leases lapse, so each point follows its one behaviour-on-loss field (G12; AIO-104). For points set to release, which is the usual setting, this is the decided behaviour; for a point a person set to Hold, the point now stays held instead of being released. The owner may confirm or reverse this.
8. The agent stop switch removes agent-made one-off changes at once and lists them (G6, decided).
9. Field schedule writes and time synchronisation are device actions in the command ledger: off by default, sent only by command authority, off at a site with a BMS unless enabled per device (C3; AIO-15).
10. The level list gains Request (13), which also outranks a schedule (G1; AIO-181).

**Calendar-origin classes (2026-12-19, design lead).** The node refuses them at admission, where this note first proposed a label. Every engine instance counts its own time from zero, so such a class would give a wrong date.

### Amendments after the engine team’s review

Made on 2026-12-19 from the engine lead’s review of fifteen OCE, OCL and ontology issues, checked against the three repositories.

- **Time to next occupied** counts to the start of the next occupied period and stays positive while occupied, paired with the occupied Boolean. This is the engine’s OptimalStart convention (`utilities_optimal_start_lbnl` feeds seconds to the next occupied start); a zero while occupied would hold optimal start’s output on all day. Owner decision on AIO-56; ontology #36 and library #294 are to adopt it (AIO-91).
- **Library #294** cannot match `CivilTime` as a calendar class: eight shipped bundles use it only as the in-graph guard that library #285 removes, and no bundle contains `CalendarTime`. Nine rules, not two, take a scheduled occupancy input (AHU-0018, AHU-0026, RTU-0006, SYS-0003, SYS-0004, SYS-0008, VAV-0007, VAV-0008, VAV-0009). AHU-0018’s graph input is `Occupancy_Command`; `occ_schedule` is card prose.
- **Ontology #36** cannot leave the pinned digest unchanged: any added class changes `brick-extension.nt`, so terms ship in the next ontology release and the library advances its pin. Whether schedule inputs get named classes or stay `oco:SoftwareSignal` rows with a role was settled by the owner on 2026-12-19 (library #298): named classes, extending the ontology in Brick’s wording where Brick falls short; the ontology is the central place for them. Until those terms ship in an ontology release and the library advances its pin, time to next occupied stays hand-bound.

## Implementation issues to cut

Cut in Linear on 2026-12-19 after acceptance, in table order: AIO-82, AIO-87, AIO-83, AIO-91, AIO-84, AIO-94, AIO-96, AIO-104, AIO-85, AIO-106, AIO-105, AIO-107, AIO-88, AIO-89, AIO-108, AIO-86. Milestones are proposals against the accepted release plan; Linear places the clock trust state (AIO-83) in v0.2 Core, the property write entry (AIO-85) in v0.6 Command, calendar-origin refusal (AIO-89) in v0.5.1 Faults, agent proposals (AIO-108) in v0.11 Agents and every other row in v0.8 Schedules, but for the tenant and after-hours records at v0.16 Tenants; the issue's milestone wins.

| # | Issue | Project | Milestone |
| --- | --- | --- | --- |
| 1 | Schedule and calendar model, canonical document, validation and bounds | Site services | v0.8 |
| 2 | Pure evaluator with zone handling, next-change search and the oracle and zone tests | Site services | v0.8 |
| 3 | Clock trust state and clock events on the node | Node platform | v0.2 |
| 4 | Schedule points in the latest-value table and in history | Site services | v0.8 |
| 5 | BACnet driver “schedules” capability: read Schedule, Calendar and device clock | Kelva drivers | v0.8 |
| 6 | Observed field schedules: import, check read, drift events, device clock alarm | Site services | v0.8 |
| 7 | Target rules: resolution at save and at site model publish, impact report entry, conflict refusal | Site services, Site model | v0.8 |
| 8 | Schedule writer: claims at the Schedule level, lease, hold and release on failure | Site services | v0.8 |
| 9 | Property write entry and right in the command ledger | Points and commands | v0.6 |
| 10 | Managed field schedules: push, read-back, copies of a node schedule, calendar copies, removal of expired one-off changes | Site services | v0.8 |
| 11 | Rights, limits and revisions; API for schedules, calendars, preview and timeline | API and agents | v0.8 |
| 12 | Workspace: site timeline, schedule editor, 14 day preview, equipment timeline | Web workspace | v0.8 |
| 13 | iCalendar import into a calendar | Site services | v0.8 |
| 14 | Refusal of programs with calendar-origin classes at admission (AIO-89, with the time-origin confirmation; moved 2026-12-21 because fault rules are admitted from v0.5.1) | Runtime and sequences | v0.5.1 |
| 15 | Agent proposals and bounded agent one-off changes | API and agents | v0.11 |
| 16 | Bench: simulated controller with Schedule and Calendar objects and an adjustable clock | Simulation bench | v0.8 |
| 17 | AIO-782 Following schedules: flattening at save, one save for a parent and its followers, refusals | Site services | v0.8 |
| 18 | AIO-783 One window record and the Ending soon query across window kinds | Site services | v0.8 |
| 19 | AIO-784 One job timer: next run from the evaluator, catch up once, recorded | Node platform | v0.8 |
| 20 | AIO-925 Tenant records: tenancies, meter shares, names, corrections and import ([site-model.md](site-model.md), “Tenants”) | Site model | v0.16 |
| 21 | AIO-926 After-hours use records: asks, runs, tenant assignment and the read by period; after AIO-925 and AIO-159 | Site services | v0.16 |

Rows 20 and 21 were added on 2026-12-21. Rows 17 to 19 were added on 2026-12-20. The same pass changes AIO-82 (full date forms, BACnet field names, state maps, follower fields), AIO-87 (pattern tests at month ends, job next-run), AIO-84 (decode every form, State_Text, UTC_Offset sign), AIO-94 (no state map means observed only), AIO-96 (followers take points from their parent), AIO-105 (reads of schedules by place with their source, and a preview across a parent and its followers), AIO-107 and AIO-522 (followers in the editor, Ending soon), AIO-86 (patterns and differently numbered Multi-state Values on the bench) and AIO-430 (personal quiet hours stored as a schedule).

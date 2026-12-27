# Kelva design note: demand response and the demand state (AIO-58)

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

Status: accepted by the owner on 2026-12-19, with all nine questions decided. Design only; nothing here is built or measured. Amended on 2026-12-19 with the corrections of the cross-feature reviews; the section “Amendments after the cross-feature reviews” lists each change and its source. Amended on 2026-12-20 by the priority array pass (AIO-780: demand targets on virtual arrays) and on 2026-12-21 in its wording sweep (AIO-823). Amended on 2026-12-24: the first four steps of the build order are v0.15 Peak (owner).

Every demand signal the node receives resolves to one demand state per demand group: a mode and a level from 0 to 3. Verified library sequences turn that state into setpoint shifts, written at the Demand command level with a lease. A new host crate, `kelva-demand`, owns the state, the OpenADR 3 client, the served BACnet Load Control objects, demand monitoring, the baseline and the event report. It contains no control logic and never writes to equipment.

This note works inside the owner decisions on AIO-33 and does not reopen them. Demand response stays after the first release; only four small hooks land before it.

Three findings since the deep dive change the plan:

- **`OptimalStart` is already proven in the engine.** Four specializations are imported and three are replayed in closed loop against the Buildings reference results, inside the library’s engine pin. The engine request in the issue is met; what remains is a library bundle.
- **The OpenLEADR client crate is a poor fit for the node, its wire crate a good one.** The client pulls in a C MQTT library and has no webhook support; the wire crate is plain serde types.
- **The Load Control hook cannot wait.** rusty-bacnet calls it once a second under the object database lock, so the node answers from a cached copy of the state.

## At a glance

*Diagram: Every signal becomes one demand state, and only sequences act on it (demand path · six sources, one state, three steps to the equipment)*

Remove the dashed box and the feature is whole. The site meter source is itself a sequence, the demand limiter, whose level returns to the resolver through a node-held point.

## The demand state

The demand state is a small record per demand group, computed by a pure function from the active signals, the published demand policy and the time. The same inputs always give the same state, so a restart or a replay reproduces it.

| Field | Values | Meaning |
| --- | --- | --- |
| Mode | normal, limit, shed, shift | Why the group is asked to act. Normal means no request |
| Cooling level | 0 to 3 | The Guideline 36 cooling demand limit level for the group |
| Heating level | 0 to 3 | The Guideline 36 heating demand limit level for the group |
| Shift phase | none, prepare, coast | In shift mode: pre-cool or pre-heat first, then coast |
| Source | one signal id | The signal that set the level, for the operator and the audit |
| Since, until | times | When the state began and when it ends. Every state other than normal has an end |
| Next change | time and state | The next known change, from stored events and schedules |
| Opted out | yes or no. Who and why are in the journal entry the point cites, which the workspace joins to it | An operator opt out is in force for this group |

**The four modes.** Limit holds the site meter under a target; its level moves up and down as the meter does. Shed holds a level for an event window, set by the signal. Shift moves load ahead of a known window: it prepares, then coasts through the window at a level. Normal is level 0 with no writes.

**Demand groups.** A demand group is an equipment group in the site model (the `equip_group` table of the site model note) of the kind demand group. Its members are zone groups and equipment. A new site has one group that holds everything. Groups let a site shed offices before classrooms, and let one BACnet Load Control object or one OpenADR resource address one part of the building.

**Exempt members.** A zone or a piece of equipment is marked exempt in the site model, as an accepted fact a person publishes. The exemption is handed to the strategy as an input, and the strategy holds an exempt member at level 0 whatever the group level is. Guideline 36 and Title 24 both allow this for critical zones.

**Where it shows.** The state is published as demand state points in the latest-value table, per group: mode, cooling level, heating level, shift phase, the instant of the next change (the host turns it into seconds at frame time), event active, opted out. Sequences and fault rules bind to them like any input, the history service records them, and the workspace shows them. They follow the pattern the schedule service set for schedule points, and are published points (AIO-194).

**What the state is not.** It is a request, not a command. No device is written because the state changed. A group with no deployed strategy shows its level and does nothing, and the workspace says so.

## Signal sources and precedence

Six kinds of source feed the state. Each produces the same small thing, a signal: a group or the whole site, a mode, a level or a kW target, a start, an end and an id.

| Source | What it sends | How it reaches the node |
| --- | --- | --- |
| Operator | Start or end a shed by hand, at a level, for a time | The workspace or the API, with the Shed demand right ([settings-and-rights.md](settings-and-rights.md)) |
| OpenADR program | An event level, a price, a capacity limit, an alert | The OpenADR 3 client, outbound from the node |
| BACnet Load Control | A requested shed level, start and duration | A write to a Load Control object the node serves |
| Site meter | A limit level that follows projected demand against the target | The demand limiter, a deployed sequence, through a node-held point |
| Tariff schedule | A shift or a shed on fixed days and hours | A node schedule (the schedules note) that holds a level |
| Price thresholds | A level from a price or carbon value | A threshold table a person set, applied to OpenADR price events |

Precedence is a fixed list, evaluated per group, top first:

1. **The all-automation stop switch.** When it is tripped the state is normal and every demand write is released. This is the decided behaviour of that switch.
2. **An operator opt out.** The group, or the whole site, is normal until the opt out ends. It beats every automatic source, a utility event included.
3. **An operator’s own shed.** A person may start a shed at a level, with an end time.
4. **Automatic sources: the highest level wins.** Each of the other sources asks for a level; the group takes the highest, for cooling and heating separately. The mode shown is that of the winning source, and on a tie shed beats limit beats shift.
5. **Nothing active.** Normal.

Three rules bound the automatic sources:

- **A cap per source.** The demand policy gives each source a highest level it may ask for. A proposed default: OpenADR events 3, Load Control 2, meter limit 2, schedule 2, price 1. A request above the cap is applied at the cap and recorded as capped.
- **Preparing never fights a shed.** The prepare phase of a shift adds load on purpose. It is dropped for a group while any source asks that group for a level above 0, and while the site meter is within a set margin of its target.
- **Daily limits.** The policy sets the most hours a group may spend above level 0 in a day and the least rest between two events. Proposed defaults: 6 hours and 60 minutes. A signal past the limit is refused with that reason; the operator may still start a shed by hand.

The alternative to rule 4 is a fixed ranking of sources, for example utility first, then meter, then schedule. It is simpler to explain but makes a low-ranked source invisible while a higher one is active, even when it asks for more. Highest level wins is the conservative reading of several requests to use less, and the caps keep a weak source such as a price from asking for a deep shed.

### Operator opt out

An opt out is one action from one place, as Title 24 asks. It has a scope (one event, one group, or the site), a reason, and an end time. Opting out of an event ends with the event. A standing opt out for a group or the site defaults to 24 hours and is capped at 7 days, the same ceiling as an operator override. The node shows the program’s stated consequence before the person confirms, where the enrollment recorded one.

The opt out is recorded in the journal and in the event report, and it is reported to the program where the program asks for it. Both this and ending an opt out early need the right Opt out of demand response ([settings-and-rights.md](settings-and-rights.md)). Opting out is separate from the two stop switches: it stops demand response for a scope and touches nothing else.

### The demand policy

The caps, daily limits, threshold tables, source enrollments and group membership together form the demand policy. It is part of site configuration and changes through the draft and publish path of the configuration note, in the services section. A change to it is a control change, so a person publishes it.

## The OpenADR 3 client

The recommendation is to take the message types from the `openleadr-wire` crate and write the node’s own small polling client around them. The client is one supervised task in `kelva-demand` that makes outbound HTTPS calls only, so it works behind a site firewall with no inbound port.

| Option | For | Against |
| --- | --- | --- |
| A. Use `openleadr-client` whole | Least code; follows the specification as OpenLEADR tracks it | Depends on `paho-mqtt`, a C library, with no feature to leave it out. Enables all of tokio with its test utilities. Its tests need a VTN backed by Postgres. Pre-1.0, and its readme commits to maintenance only “at least during 2026” |
| B. `openleadr-wire` types, own client (recommended) | The wire crate is serde types with light dependencies; its database feature is optional. The client we need is small: a token, paged reads, report posts | We own the HTTP layer and the event timeline logic and must test them |
| C. Write types and client | No outside dependency | Repeats the 3.1 schema work for no gain, and drifts from the one open Rust implementation |

Option B keeps a C dependency out of a binary that must cross-compile to ARM Linux and pass `cargo deny`. The wire types stay behind the crate’s own signal type, so the rest of the node never sees them and a later move to option A or C touches one module. The version is pinned exactly, as the node pins everything else.

### How it works

- **Enrollment.** One record per program: the VTN address, a reference to the client credentials in the node’s secret store, the program ids, the demand groups each OpenADR resource maps to, the mapping table below, and what may be reported. A person publishes it as part of the demand policy.
- **Sign-in.** OAuth2 client credentials, as OpenADR 3 specifies. The token is refreshed before it expires and never written to the journal.
- **Polling.** The client reads programs and events on a period, 60 seconds by default, with paging and a size bound on every response. MQTT notifications are a later option for a VTN that needs them; webhooks need an inbound address and are not planned.
- **Storage.** Every event received is stored with its raw body and a digest before it is used. An event already received runs to its end even if the VTN becomes unreachable.
- **Timeline.** Stored events become one timeline per program: overlapping events are ordered by their priority, an interval without a period takes the event’s, and a randomized start is drawn once per event and stored. The timeline gives the signal now and the next known change.
- **Hostile input.** Event names and descriptions are untrusted text and go through the API note’s untrusted text envelope. A payload the mapping table does not name is recorded as unsupported and never guessed at.

### From events and prices to signals

| OpenADR payload | Becomes | Note |
| --- | --- | --- |
| `SIMPLE` (0 to 3) | A shed signal at that level | The OpenADR levels and the Guideline 36 levels both run 0 to 3 |
| `PRICE`, `GHG` | A level through a threshold table a person set | Price response; capped by the price source cap |
| `IMPORT_CAPACITY_LIMIT` | A kW target for the demand limiter, when lower than the site’s own | The limiter acts; the client only supplies the number |
| `ALERT_*` | A posted alarm for the operator; a level only if the table says so | A grid emergency is information first |
| Dispatch, charge state, export and CTA-2045 payloads | Nothing; recorded as unsupported | Storage, generation and appliances are outside this note |

A day-ahead event gives the node its start time in advance. A shift strategy uses that to prepare, with the lead time and depth a person set.

### What is reported back

A program states the reports it wants in the event. The node sends a report only where the enrollment allows that report type. The candidates are interval usage and demand from the main meter, read from history; the level in force; and an opt out. Reports go through a durable outbox, as alarm deliveries do, so a short outage delays a report and does not lose it. Meter data leaving the building is a decision for the site, so the default for every report type is off.

### Failure

- **VTN unreachable.** Stored events continue. No new event starts. An alarm is posted after 5 minutes without a successful poll.
- **Node clock not trusted.** Events are timed in UTC. While the node’s one clock trust gate (AIO-83) is closed the node cannot tell where an event stands, so the decided rule for when the node cannot tell applies: no stored event starts, an active one is released, and an alarm is posted. Stored events still run to their end when only the VTN is unreachable, as decided.
- **Event changed or cancelled.** The timeline is rebuilt. A cancelled active event ends through the normal recovery ramp, not at once.
- **Credentials refused.** The enrollment is marked failed and an alarm is posted. The client does not retry faster than its poll period.

### Conformance tests

1. **Decode fixtures.** A recorded message for every payload type the mapping names, and malformed and oversized ones that must be refused with a typed error.
2. **Timeline properties.** Generated sets of events checked for the timeline rules: one winner at every instant, a stable randomized start, a cancel that removes exactly its own intervals.
3. **A real VTN on the simulation bench.** The OpenLEADR VTN run with scripted programs and events, driving the node end to end. It needs Postgres, so it runs on the bench and not in the per pull request gate.
4. **Faults.** Token expiry, rate limiting, paging that never ends, a clock an hour off, a VTN that vanishes during an event.
5. **The Alliance test suite**, when certification is pursued. OpenLEADR’s readme reports its own results against that suite, so the suite can be run against a VEN.

Documents say the node implements OpenADR 3, as decided. A Title 24 site pairs the node with a certified third party VEN, which reaches the node through a Load Control object. OpenADR 2.0b, when a site needs it, is a second adapter that produces the same signal.

## The served BACnet Load Control object

The node serves one Load Control object per demand group that a person enables for it. An existing building management system (BMS), a utility gateway or a certified third party VEN writes a requested level, a start time and a duration; the node treats the request as one more signal and reports honestly whether the loads comply. The object is off for every group until a person turns it on, since the first release serves only a Device object.

**What rusty-bacnet already does.** The object, its shed state machine, and a `LoadShedder` hook with two calls, `shed` and `stop`. The object keeps a pending or active request across a restart when given storage, and offers it again at start. The request it hands the hook carries the requested level, the matching entry of `Shed_Levels`, the start time, the duration, the duty window and the baseline. It does not carry who wrote it.

**The adapter.** The stack calls `shed` once a second while a request is pending or active, with the object database locked, and requires an answer at once. The node’s adapter therefore does two things and nothing else: it copies a changed request into a bounded queue for the demand service, and it answers from a copy of the group’s status that the service swaps in whenever the state changes. It never waits on the service, a driver or the store. `stop` clears the signal and is safe to call twice, as the stack requires.

**Levels.** `Shed_Levels` is set to 1, 2 and 3 with descriptions taken from the group’s strategies. A level request maps straight to the demand level, subject to the Load Control source cap.

**Percent and amount requests.** The standard also lets a client ask for a percent of a baseline or an amount in kW. A setpoint shift cannot promise a number of kilowatts. The recommendation is to honour these only for a group that has its own meter and a baseline, by handing the limiter a kW target for that group. For any other group the adapter answers that nothing is shed, and the object reports non-compliance. Refusing to pretend is the point of the compliance properties.

**What compliance means.** The answer to `shed` has three parts, and the node fills them from facts:

| Reported | Source |
| --- | --- |
| Expected shed level | The level the resolver will apply to the group after caps, limits and any opt out |
| Actual shed level | The level in force, averaged over the duty window, counted only for members whose strategy has applied its writes |
| Compliant, or shedding without compliance | Compliant when the level in force meets the request and at least a set share of non-exempt members have applied writes. Proposed share: 80% |

An operator opt out leaves the object enabled and makes it report non-compliance, with the state description saying an operator opted out. The requester then sees the truth, which a silently disabled object would hide.

**Who may ask.** Plain BACnet has no sign-in, so any device on the network could write the object. Three limits apply: the object is off by default; the Load Control source cap bounds what it can ask for, and an operator opt out beats it; and every request is journaled. A fourth is wanted and needs the stack: accept writes to the object only from listed devices. I found no way to do that in rusty-bacnet today, and the hook is not told the writer. That is a request to the BACnet stack below.

**Devices that have their own Load Control object.** Writing a shed request to a controller’s Load Control object is a possible strategy output for later. It needs a typed client call in the stack’s operations layer, which does not exist, and it is not needed for the first build.

## Demand monitoring

Demand monitoring needs no writes and gives every site a number, so it is built first. It turns the main meter into four values: demand now, demand for the interval so far, the projected demand at the end of the interval, and the peak for the billing period.

**The billing meter.** One meter in the site model is marked as the billing meter, with the tariff facts a person enters from the bill: the demand interval (15, 30 or 60 minutes), whether the utility bills on fixed blocks or a rolling window, the day the billing period turns over, and the peak windows as a schedule. These are facts about the site, published with the model.

**Energy first.** Interval demand is energy over the interval divided by its length. Where the meter gives an energy accumulator, the node uses differences of it, which lose nothing between samples. Where it gives only power, the node integrates the samples and marks the result as estimated.

**Aligning with the utility’s interval.** A node that measures the right power over the wrong fifteen minutes computes a different peak from the bill. Three sources of alignment, best first:

1. An end of interval signal from the meter, where the site exposes one as a point.
2. The meter’s own interval demand register and clock, read beside the raw values.
3. The node’s clock on the wall-clock boundaries, with an offset a person can set.

The node records which source it used. Where the meter also reports its own last interval demand, the node compares the two each interval and alarms when they differ by more than a set percentage. A rolling window tariff is computed as a window that always ends now, re-evaluated each minute.

**Projection.** With energy so far in the interval and a recent mean power, the projected interval demand is:

```latex
P_{proj} = \frac{E_{so\,far} + \bar{P}_{recent}\,(T - t)}{T}
```

T is the interval length, t the time elapsed in it, and the recent mean is taken over the last few minutes (3 by default). The node also publishes the headroom: the power the site may draw for the rest of the interval and still end at the target. Early in an interval the projection is mostly the recent mean and moves quickly, so the limiter has a blanking time at the start of each interval.

**Billing period peak.** The highest interval demand since the period turned over, overall and per peak window, with the time it happened. It is recomputed from recorded intervals after a restart, so it cannot be lost or drift.

**The target.** The demand target is a value a node schedule holds, so it can differ by season and by peak window, and an operator can change it inside the schedule’s limits.

**What is published.** Demand now, interval energy, last interval demand, projected interval demand, target, headroom, period peak and its time, the instant the interval ends, and the alignment source. Every stored figure is in the meter point’s own unit, with the unit recorded. All are points with quality and age. A stale meter makes them bad, the limiter’s input gate holds, and its level lapses. The interval demand series is kept in history as its own series and is the input to the baseline.

**Freshness.** The projection needs the meter read every few seconds. If the sample stream overflows, demand monitoring re-reads the latest-value table and records the gap, so it never judges the interval from a stream it fell behind on. Many billing meters speak Modbus; the first release reads Modbus over TCP (owner, 2026-12-21), so those meters are already collected when this feature set arrives.

## Strategies and their parameters

Every strategy is a Kelva program built from engine blocks (or, for the Guideline 36 demand limit, a library routine), deployed like any other sequence: admitted, bound, run in shadow with a divergence report, and promoted by a named person. `kelva-demand` holds none of this logic. The ten strategies are those of the deep dive’s catalog; this note adds where each runs and what it reads and writes.

| Strategy | Scope | Reads | Produces |
| --- | --- | --- | --- |
| Demand limiter | Site | Projected demand, target, headroom, interval time | A limit level, to a node-held point the resolver reads as the site meter source |
| Event shed and recovery | Demand group | Group level, exemptions | The level each member sees, stepped down one level at a time on recovery |
| Zone setpoint adjustment | Zone | Member level, exemption, zone temperature | Adjusted cooling and heating setpoints, per Guideline 36 |
| Equipment rotation | Demand group | Group level, unit status, run times | Enable or stage limits in a fixed, readable order |
| Plant demand limit | Plant | Group level | A capacity or stage cap |
| Scheduled shift | Demand group | Shift phase, time to window | Prepare and coast setpoints |
| Setpoint reset, optimal start | Unit | Their own inputs; not driven by the demand state | As today |

Price response and demand monitoring are not sequences. Price response is the threshold table in the resolver, and demand monitoring is the arithmetic above; both are fixed and published.

### One level in, never the protocol

A strategy sees a level, a phase and an exemption. It never sees an OpenADR event, a Load Control request or a price. That is what lets one routine with one set of vectors serve every source, and what keeps the replay record of an event small.

### The demand limiter and node-held points

The limiter is a sequence, as decided, so its output must reach the resolver without becoming host logic. The proposal is a node-held point: a point whose value lives on the node, with the command ledger as its only writer. The limiter claims it at its level; the resolver reads it as the site meter source. While the limiter runs in shadow its output goes only to the divergence recorder, so the shadow period shows what it would have asked for.

Node-held points are also what operator setpoints and tuning inputs are. The cross-feature reviews gave them one home: writable node-held points in command authority (AIO-15) and the points design (AIO-165), and published points, such as the demand state points, in AIO-194.

### How strategies are tuned

The sequence deployment note decided that a parameter change makes a new revision warmed in shadow, and that operator setpoints are points and stay live. Tuning therefore goes through inputs, not parameters:

- **A strategy declares its tuning inputs** in its interface: name, unit, default, lowest and highest value, and the fastest allowed change. Examples: the offset per level, the limiter’s dwell and step times, the recovery step time, the prepare lead and depth, the demand target.
- **Each tuning input is bound to a node-held point** created with the deployment and set to the default.
- **A bounded write is a claim on that point** through the command ledger, with a reason and an expiry. When it expires the value returns to the next live claim or the relinquish default of the point’s priority array.
- **Bounds are enforced twice.** The ledger refuses a value outside the declared range or faster than the declared rate. The routine clamps the input itself, and its vectors and mutants prove the clamp. A site may narrow a range and can never widen it.
- **Everything else is a proposal.** Caps, limits, threshold tables, group membership, exemptions and the strategy revision change through draft and publish, by a person.

This is the seam between the open core and a commercial optimizer. The optimizer is an API client with a grant to write named tuning inputs. It can move a target or a pre-cool depth inside the declared range for a limited time. It cannot create a signal, write equipment, or reach past the routine.

### What the routines need from below

- **`OptimalStart`** needs the time to next occupancy, which the schedule service already publishes as a schedule point. It samples its history on a daily trigger, and engine time cannot tell it the time of day, because every instance counts from zero. So Kelva’s optimal start takes a once-a-day pulse as an input (see the amendments; engine issue #1244).
- **Zone setpoint adjustment** needs the setpoint beneath its own write, not the value it wrote. See the next section.

## Writes: the Demand level, leases and recovery

Demand writes use the command authority design unchanged. This section says how a demand strategy uses it.

- **The level.** A deployment whose program belongs to the demand family claims at the Demand level, which sits below Operator and above Agent, Request, Sequence and Schedule (slot 10 in the shipped default table). A person assigns that level at promotion. A person’s override therefore always wins, and a shed wins over normal control.
- **What is written, in order of preference.** A demand limit level or offset point in a controller that applies it itself. Then a zone setpoint. Then an equipment enable or stage limit. Never a valve, damper or speed, which the decided rule on direct outputs already restricts.
- **Leases.** Each claim is a short lease the running deployment renews every frame, as for any sequence. The demand state’s own end is a second, longer limit: when the state returns to normal the strategy ramps to zero and lets go of the claim in words. It never just stops renewing: that is silence, and a point set to Safe value would get its safe value at the Demand level, above a live schedule (AIO-1284).
- **Recovery.** A shed ends by stepping down one level at a time, with a dwell at each step, and groups recover at staggered offsets. The rate of change is a tuning input, as Title 24 asks. This is what prevents a rebound peak larger than the peak avoided.
- **Comfort bounds.** Each zone has a ceiling and a floor temperature. A zone beyond its bound leaves the shed and returns to its normal setpoint until it recovers. Minimum ventilation is never reduced by a demand strategy.
- **The untested and the contested.** A point with no recorded test write cannot be claimed by a strategy, and a slot changed by something else is not fought. Both are decided rules; a shed simply reaches fewer members, and the event report counts them.

### The setpoint beneath

A strategy that writes an adjusted setpoint to the point it also reads would add its offset to its own output. The clean targets avoid this: a level or offset point in the controller. Where the only target is the setpoint itself, the strategy needs the value from the levels beneath its own claim. The command ledger knows the lower claims, and RB-3123 asks the BACnet stack for per-slot values of the priority array. The points design needs a binding that reads the value beneath a named level, settled with the cross-feature reviews (AIO-166): the binding carries its own age limit, the input gate holds when the slots cannot be read, the binding records the slot its level resolved to, and history records the value beneath as its own series so replay does not feed the present value. It can come after the first release.

### When things stop

| Event | What happens to demand writes |
| --- | --- |
| The state returns to normal | The strategy ramps down and releases |
| An operator opts out | The same ramp, for that scope |
| The all-automation stop is tripped | Released at once, with no ramp |
| The agent stop is tripped | Demand writes stay; agent claims on tuning inputs are released and each returns to the next claim or its default |
| The strategy fails or is held | Its claims lapse and each point falls to its own policy, as decided for every sequence |
| The meter goes stale | The limiter holds, its level lapses, limit mode ends, and an alarm is posted. Events continue, and so does a shed that staff started: neither uses the meter, and each has an end of its own. |
| The node stops hard | BACnet slots do not expire, and a virtual-array point keeps the last value the node wrote. The boot sweep of the command authority note finds and reports them. The worst case is a bounded setpoint shift left in place until restart. Where the controller offers one, a device-side fallback (a heartbeat point or the controller’s own timer) is set for demand targets, and every demand target without one is listed on the site’s risk page |

The design fails toward comfort: when the node cannot tell, it releases and alarms. The cost is a possible demand peak or a missed event. The last row is the one place this is not automatic, and it is the residual risk the command authority note already carries.

### Beside an existing BMS

A strategy reaches only units whose automation owner is the node. At a site with a BMS before handover, the node can monitor demand, receive events and report, and the BMS can request a shed from the node through a Load Control object. Shedding BMS-owned units means writing through the BMS, which the first release does not do.

## The baseline and the event result report

The recommended baseline is the 10 of 10 day-matching method with a capped day-of adjustment. It is the common form for non-residential customers, and a site can check it by hand from its interval data.

**The method, as the node computes it:**

1. Take the 10 most recent eligible days of the same type as the event day, looking back at most 45 days. Weekdays use 10 days; weekends and holidays use 4.
2. A day is not eligible if it had a shed event or an operator-started shed, if it is a holiday on the site calendar when the event day is not, or if its meter data covers less than a set share of the day.
3. The raw baseline for each interval is the mean of that interval over the eligible days.
4. Adjust by the ratio of actual to raw baseline over a two-hour window that ends two hours before the event starts. The ratio is capped between 0.8 and 1.2.
5. With fewer than 5 eligible weekdays the node reports no baseline, with the reason, in place of a number.

Days of ordinary demand limiting stay eligible, since limiting is the building’s normal operation. The method has a name and a version, a written definition, and test vectors, so two nodes given the same history produce the same baseline.

It is the node’s own figure. A program settles on its own baseline, which may use other days or another cap, and the report says so in its first line. The two sources read for this note differ on the look-back, and one is a proposal from 2017, so a site in a program should compare against that program’s current rules.

| Alternative | Why not the default |
| --- | --- |
| Highest 5 of 10, or 3 of 10 | Biased upward by design; favours the participant. Useful where a program uses it |
| Weather matching | Needs a weather record for every site and day |
| A control group | A portfolio method. Reserved with portfolio measurement |

### The event result report

One report per event, built from recorded data two hours after recovery ends, then sealed with a digest.

| Part | Content |
| --- | --- |
| Identity | The event, its source and program, the demand policy revision and strategy revisions in force |
| Timeline | Received, started, each level change, ended, recovery complete |
| Request and response | Level asked for and level applied, per group, with caps, refusals and opt outs and their reasons |
| Reach | Members shed, exempt, dropped by a comfort bound, unreachable, untested or contested |
| Demand | Baseline and actual per interval; mean and least reduction in kW; energy; the peak in the event; the rebound peak in the two hours after, against baseline |
| Comfort | Zone-hours beyond a bound, and the highest and lowest zone temperatures |
| Readiness | Fault cases open at the start that undermine a shed |
| Data quality | Meter coverage, alignment source, any estimated interval |
| Replay | The recorded inputs and program revisions that reproduce every decision |

The report is read in the workspace and exported as JSON and CSV. It covers one site. Comparing reports across sites is portfolio measurement and verification, which is reserved.

## The four first-release hooks

Four small pieces land before the first release so that demand response is added later without changing an existing format or table.

| Hook | What lands | Where | Milestone |
| --- | --- | --- | --- |
| Demand state points | The demand group kind of equipment group, the exempt fact, and the reserved point classes. One site group that reads normal and level 0 | Site model; Points and commands | v0.10 |
| Demand command level | Already in the decided level table. The hook is a test that a claim at the Demand level orders correctly and is refused from any deployment not assigned it | Points and commands | v0.6 |
| Interval demand | The billing meter mark and its tariff facts in the site model, and an interval demand series in history | Site model; Site services | v0.6 |
| Journal event kinds | Reserved record kinds: signal received, state changed, opt out, event report sealed | Site services | v0.2, with the journal |

A strategy written before `kelva-demand` exists can bind to the demand state points and will read level 0. Nothing else from this note is built before the first release.

## With AI off and with AI on

**With AI off the feature is complete.** Signals arrive, the resolver computes the state, sequences act, operators opt out, and the report is produced. Every step is deterministic and none calls a model.

**With AI on, an agent is one more API client.**

| An agent may | An agent may not |
| --- | --- |
| Read the state, stored events, demand values and event reports | Create a demand signal, or start or end a shed |
| Explain an event: what was asked, what was applied, what limited the result | Opt out, or end an opt out |
| Propose an opt out, a policy change or a new strategy revision, for a person to act on | Publish a demand policy change or promote a strategy |
| Write a tuning input inside its declared bounds, with an expiry, under a grant | Write equipment for demand purposes by any other path |

The agent stop switch releases every agent claim on a tuning input, and the defaults return. A commercial optimizer uses the same grant and the same writes, and is stopped by the same switch.

The reason for the two refusals in the first rows is the same as for alarms: starting a shed and opting out are the two acts with consequences outside the building, a comfort cost for occupants and a program consequence for the owner. A person takes them.

## Fault rules, alarms and restart

- **Fault rules know about events.** A shed makes zones run warm on purpose. A rule that would misread a shed must answer “not evaluated” during it. The fault note’s gates test one point each, on the unit or the air handler serving it, so a gate cannot name a group’s demand level. Whether the shed marks its equipment as excluded for its window or sets a point per unit that a gate can test is open, for the demand response build to settle. Its answer during a shed is then “not evaluated”, which is never shown as healthy.
- **Readiness.** Before a site enrolls, and at the start of each event, the node lists open fault cases from a named set of rules that undermine a shed, such as a failed economizer or simultaneous heating and cooling. Slipstream’s field work found these had to be fixed before a shed worked. The list is advice; it blocks nothing.
- **Alarms.** The demand service posts conditions through the alarm note’s posted intake: VTN unreachable, meter stale or misaligned, a shed that reached too few members, projected demand over target with the limiter at its cap, a billing period peak set. It defines no alarm logic of its own.
- **Restart during an event.** Stored events, the Load Control request and operator actions are all on disk, so the resolver computes the same state after a restart. Each strategy continues from its snapshot inside its continuation limit, or starts fresh and ramps in again. The event report records the gap.
- **Daylight saving.** Events and intervals are timed in UTC. Schedules and the billing period turn over in site local time, through the schedule service’s evaluator.

## Requests to the engine, library and drivers

Filed 2026-12-19 on the owner’s word: library #299 to #303, ontology #37, BACnet stack #3145 and #3146, and a comment on engine #1244. The table keeps the asks in the order they were filed.

| Draft issue | For | Asks |
| --- | --- | --- |
| A demand strategy routine family | Library | A site demand limiter, event shed and recovery, equipment rotation, plant demand limit and scheduled shift. Authored independently, since no Guideline 36 text defines site level logic. Inputs are a level, a phase and an exemption. Status reference, with vectors and mutants |
| Guideline 36 zone setpoint adjustment | Library | The demand limit part of zone setpoints as a routine. The source inventory already lists `ThermalZones/Setpoints.mo` and `Types/DemandLimitLevels`. The library’s supplied standard is the 2018 edition, so the issue names the edition it follows |
| `OptimalStart` as a routine bundle | Library | A bundle for the class the engine already replays, with its source, its licence and its time base |
| Tuning inputs declared in the interface | Library | An input role for tuning, with unit, default, range and fastest change, so a host can create and bound the point. Likely a comment on the open host contract issue (OCL-272) |
| A demand readiness set | Library | A named set of fault rules that undermine a shed, and a mark on rules that need a demand gate |
| Terms for demand | Ontology | Classes for the demand state points and demand values, the demand group, the exempt fact and the billing meter facts. Brick’s own demand classes were not checked for this note; the issue starts there |
| Who wrote a Load Control request | BACnet stack | Tell the application which device wrote a request, or let the application list the devices allowed to write the object. Neither was found in the stack |
| Typed Load Control read and write for a client | BACnet stack | Low priority, for commanding a controller’s own object later |

**Engine.** No new issue. The request named in the issue, a load test of `OptimalStart`, is already met: `oce-cxf` imports four specializations, and `oce-conformance` replays three validation models in closed loop against the Buildings reference results, at the engine commit the library pins. The one dependency is the time base field of engine issue #1244, where a comment can name `OptimalStart` as a calendar-anchored user.

**OpenLEADR.** An optional MQTT feature in `openleadr-client` would make option A viable later. That is a request to a project outside this one and is only noted here.

**Inside Kelva,** to be cut as issues after this note is accepted: the `kelva-demand` crate; node-held points; a binding that reads the value beneath a level; the four hooks.

## Owner decisions needed

Nine questions, asked one at a time in this order, each with a recommendation. A tenth asks whether to file the public requests.

| # | Question | Recommendation | Status |
| --- | --- | --- | --- |
| 1 | When several automatic sources ask at once, which wins | The highest level wins, with a cap per source. Not a fixed ranking of sources | Decided 2026-12-19, as recommended |
| 2 | Who may opt out of an event, a utility event included | Any operator, with a reason and an end time; the node shows the program’s consequence first | Decided 2026-12-19, as recommended |
| 3 | What happens when the node cannot tell: a stale meter, a failed strategy, an unreachable VTN | Release and alarm. Stored events still run to their end | Decided 2026-12-19, as recommended |
| 4 | How the OpenADR 3 client is built | OpenLEADR’s wire types with the node’s own polling client | Decided 2026-12-19, as recommended |
| 5 | Who may request a shed over BACnet | Off until enabled per group, capped at level 2, and limited to listed devices once the stack allows it | Decided 2026-12-19, as recommended |
| 6 | Percent and amount requests on a Load Control object | Honoured only for a group with its own meter and baseline; otherwise reported as not complied with | Decided 2026-12-19, as recommended |
| 7 | What the node reports to a utility or aggregator | Nothing by default. A person enables each report type per program | Decided 2026-12-19, as recommended |
| 8 | Which baseline method is the published one | 10 of 10 day matching with a day-of adjustment capped at 0.8 to 1.2 | Decided 2026-12-19, as recommended |
| 9 | What an agent or optimizer may do | Tune declared inputs inside bounds. Never start or end a shed, never opt out | Decided 2026-12-19, as recommended |

Positions this note takes without a question, because earlier decisions settle them: the demand service is a host crate with no control logic; strategies are Kelva programs built from engine blocks, deployed through the sequence deployment path; demand writes use the Demand level and the ledger; the policy changes through draft and publish.

## Build order

The feature set is built after the first release, in steps that each leave something a site can use.

**Steps 1 to 4 are v0.15 Peak, right after v0.14 Savings** (owner, 2026-12-24). They need no utility program and no signal from outside the building. The release has a number of its own because its tables change the store layout, which only a minor version may do. It comes after Savings because Savings imports the utility's meter files and bills, and the peak the node works out can then be checked against them ([energy-baselines.md](energy-baselines.md)). Steps 5 to 7 have no release yet. Before v0.15 opens, the design lead cuts its screens and API operations and sizes its issues (AIO-1259).

1. **Demand monitoring.** The billing meter, alignment, projection and period peak. No writes. Needs a meter the node can read, which for many sites means the Modbus driver.
2. **The demand state and operator shed.** The resolver, demand groups, opt out, and one strategy: zone setpoint adjustment. This proves the write path end to end. Needs the sequence deployment path of v0.10 and the library routine.
3. **The baseline and the event report.** Built with step 2, so the first shed already has a result.
4. **The demand limiter.** Limit mode from the meter. Needs node-held points.
5. **The OpenADR 3 client.** Enrollment, polling, mapping, reports, and the bench VTN.
6. **Served Load Control objects.**
7. **Shift, price response, rotation and plant limits,** as Kelva programs built from engine blocks.

Each step is proven on the simulation bench first: a simulated building with a meter, driven by scripted events, with the baseline and report checked against known inputs. No real building is needed until a site wants to enroll in a program.

## Amendments after the cross-feature reviews

Made on 2026-12-19, in place in the text above, by owner decision (fold the review corrections into the accepted notes). Sources: the command and safety review (C, G), the data flow review (DF), their agreed boundary items, and the loose ends doc. No owner decision of this note was changed.

1. A tuning input returns to the next live claim or the relinquish default of its priority array, not to an operator value beneath, which the level order does not allow (C7; AIO-165).
2. An untrusted clock is a case where the node cannot tell, so the decided rule applies: release and alarm, with no stored event started. Stored events still run to their end when only the VTN is lost (C2; AIO-83, AIO-169).
3. Countdown points are published as instants, which the host turns into seconds at frame time (DF8).
4. Every stored demand figure is in the meter point’s own unit (DF11).
5. Demand monitoring re-reads the latest-value table after a stream overflow and records the gap (DF15).
6. Opted out is a Boolean point; who and why live in the journal entry it cites (DF18).
7. Demand state points are published points (AIO-194); node-held points have their home in AIO-15 and AIO-165; the value beneath a level follows the AIO-166 rules.
8. Demand targets get a device-side fallback where the controller offers one, and every target without one is listed on the site’s risk page (G13).

### Amendments after the engine team’s review

Made on 2026-12-19 from the engine lead’s review of the filed requests, with two owner decisions taken that day.

- **Strategies are Kelva programs built from engine blocks** (owner, 2026-12-19, on AIO-58; replaces the earlier entry that kept them as library content). The site demand limiter, shift, price response, rotation and plant limit are written in the oce-author text form from engine blocks, with vectors that replay green at the node’s engine pin, and deploy like any sequence: shadow, divergence report, promotion by a named person, requalification on pin advances (AIO-171, AIO-174). `kelva-demand` still holds no control logic; the programs run in the engine. The library admits only routines a named public source defines: library #299 is closed, the Guideline 36 demand limit routine (#300) and its tuning inputs (#302) proceed, and `OptimalStart` (#301) may come from the Modelica Buildings Library. The kelva repository’s rule on control content is reworded to allow these programs (AIO-280). Sites may also build their own strategies from engine blocks (owner, on AIO-176).
- **Levels.** The review found one “requested level 0 to 3” in #299 does not match the cooling and heating level pair #300 consumes; this note’s demand state already carries both. “Rotation” also names plant lead/lag sequences (#216), so the shed rotation strategy needs another name.
- **Optimal start.** Time to next occupied stays positive while occupied (owner, on AIO-56), the convention the engine’s OptimalStart replay uses. An OptimalStart bundle needs at least four days of vectors per scenario, and its daily sample instant is anchored to absolute model time (engine #1244). Since the evening of 2026-12-19 every engine instance counts its own time from zero, so such a bundle cannot learn the time of day from engine time. So optimal start is a site strategy built from engine blocks that uses a variant of the block: its daily sample is triggered by an input, a once-a-day pulse from the schedule service, as the two daily fault rules receive their local day (design lead, 2026-12-19). The published block is refused at admission for its time source. The engine lead confirmed on 2026-12-19 that the variant matches the published block in every frame of all three reference runs and meets all 303 reference points (AIO-198). Three rules hold for the pulse: it is true for one frame, once per local day, since two in a day gave wrong start times; a missed frame moves it to the next frame that runs and never drops it; and it fires at a quiet hour, never inside optimal start’s longest start-up time (`tOptMax`) before an occupied period. The default is 30 minutes after the day’s last occupied period ends, or 20:00 local on a day with none, a setting of the deployment (design lead, 2026-12-20).
- **Brick already covers measured demand** (ontology #37 review): `Demand_Sensor`, `Peak_Demand_Sensor`, `Demand_Setpoint`, the `Load_Shed` classes, `Curtailment_Override_Command` and the electrical meter classes. Tariff, billing period, demand window and interval alignment stay site model data, as this note has them. Demand groups, the exempt fact, level, shift phase, target and projected demand stay Kelva facts and node-held points until the ontology ships named classes for them (owner, 2026-12-19, library #298: extend the ontology in Brick’s wording where Brick falls short; it is the central place for these terms), rather than `oco:SoftwareSignal` rows with a role (AIO-164).
- **Readiness set** (#303): the gate mark folds into the library’s frame gate work (#290) and the read-differently case into suppression (#212); refusing an event and reporting a site not ready stays the node’s decision.

## What was checked and what was not

**Read in code for this note:**

- rusty-bacnet at `f7b6df9`: the Load Control object, the `LoadShedder` trait and its calling rules, the request and status types, persistence across restart, and the server’s local setters for shed levels and baseline.
- open-control-engine at `7dc66d0a` (0.13.0 in development): the `OptimalStart` fixtures and the closed-loop replay test, and that both are ancestors of the library’s engine pin `2fc24871`. `DemandLimitLevels` is a constant package the importer grounds. `ThermalZones/Setpoints` is not in the vendored subset.
- open-control-library at `acf734e`: two reference routines (thermal zone state, cooling-only airflow setpoint), no demand routine, and the source inventory entries for zone setpoints and demand limit levels.
- `openleadr-wire` and `openleadr-client` 0.2.9 from crates.io, published 2026-11-27: licences, dependencies and public surface.
- The accepted design notes through their project records.

**Read on the web:**

- [OpenLEADR readme](https://raw.githubusercontent.com/OpenLEADR/openleadr-rs/main/README.md): 3.1 only, not backwards compatible with 3.0, no webhook support, MQTT supported, Postgres the only VTN store.
- [OpenADR 3 certification page](https://www.openadr.org/openadr-3-0): certification profiles for a baseline VEN and a continuous pricing VEN.
- [CAISO baseline accuracy work group proposal, 2017](https://www.caiso.com/Documents/2017BaselineAccuracyWorkGroupFinalProposalNexant.pdf) and [ACEEE, an evaluation of demand response baseline performance](https://www.aceee.org/wp-content/uploads/2026/10/an-evaluation-of-demand-response-baseline-performance.pdf): the 10 of 10 definition, the adjustment window and the 0.8 to 1.2 cap.
- [Johnson Controls, Metasys demand limiting technical bulletin](https://docs.johnsoncontrols.com/bas/r/Metasys/en-US/DLLR-Technical-Bulletin/6/Concepts/DLLR-Equations/Fixed-Window-Algorithm): fixed and sliding window methods and the end of interval pulse.
- The deep dive carries the sources for programs, Title 24 and Guideline 36 behaviour.

**Not checked:**

- The OpenADR 3.1 specification text. How a VEN reports an opt out, and which reports a baseline VEN must support, are taken from the wire types and not from the specification.
- The text of Guideline 36 and of ASHRAE 135 clause 12.28. Load Control behaviour is taken from rusty-bacnet’s implementation and its comments.
- Whether any controller at a likely first site exposes a demand limit level or offset point.
- Which Brick classes fit demand values.
- The projection formula is standard arithmetic written for this note; the equations in the demand limiting bulletin did not come through in the page read.
- Every default in this note (caps, 6 hours, 60 minutes, 80%, 3 minutes, 5 minutes) is a proposal with no measurement behind it.
- Nothing was built, compiled or replayed.

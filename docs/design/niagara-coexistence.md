# Design note: running beside a Niagara station (AIO-19)

Exported on 2026-12-19 from the accepted note (https://claude.ai/artifact/5NuN1Hp2LaeEKVmqXMX2fn). This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

Accepted by the owner on 2026-12-19 as the baseline for running beside a station, with all five owner decisions answered. Design only: nothing here is built or measured. Amended on 2026-12-19 with the corrections of the cross-feature reviews; the section “Amendments after the cross-feature reviews” lists each change and its source.

## Recommendation

The node stays outside the station and treats it as three things at once: another BACnet client on the same controllers, a second source for points that exist only in the station, and the best available evidence for names, tags and structure. It never becomes a module inside the station, and it never depends on the station being up.

1. **Read controllers directly, read the station for the rest.** This is already decided (AIO-8). The station’s BACnet export works on day one because it is an ordinary BACnet device. The Haystack path through nHaystack is added for what the export cannot give: the whole station without export engineering, tags, site and equipment references, and history.
2. **One automation owner per piece of equipment.** Each unit carries a recorded owner: the station, the node, or nobody. The node refuses to activate a sequence on equipment the station still owns. Ownership moves by a named person, one unit at a time.
3. **Survey before the level table is confirmed.** At a Niagara site the node reads the priority arrays of commandable points before any write is allowed, shows which slots other writers already use, and refuses a level table that shares a slot with one of them.
4. **The station is evidence, never authority, for the site model.** Station names, tags and references arrive as proposed facts with the station as their source. People accept them, as the site model note requires.
5. **Histories are copied once, alarms are not copied.** The node backfills history from the station at import and then collects directly. Each system keeps its own alarms and the site chooses which one notifies people.
6. **BACnet is the durable path.** Niagara 5 requires signed modules and nHaystack is a community module, so the Haystack path may be missing on a Niagara 5 station for a while. Nothing the node needs for control may depend on it.

The overlap runs in five stages, from a passive survey to equipment handed over unit by unit. Retiring the station is a later feature (FS-20 migration) and is outside this note.

## What is already decided

This note adds to the accepted notes and does not reopen them.

| Decision | Where |
| --- | --- |
| The first release is a site node above existing controllers that coexists with a Niagara station | Decision log, 2026-12-18 |
| BACnet first, then Haystack. oBIX is not supported | Decision log, 2026-12-18 |
| At a Niagara site the node talks to controllers directly; the station is used only for what the node cannot reach directly | [Driver binding](driver-binding.md) (AIO-8) |
| MS/TP is reached only through BACnet routers; the node does not join trunks | Driver binding |
| The node collects only enabled points, and serves only a minimal BACnet Device object | Driver binding |
| Polite second client: paced requests, a subscription budget per device, scoped scans, no configuration writes, foreign device and not BBMD | Driver binding |
| Seven named command levels mirror to their own BACnet slots; the shipped table (7, 8, 10, 12, 13, 14, 15) must be confirmed on site before any write | [Command authority](command-authority.md) (AIO-15) |
| A slot changed by something else is rewritten only if it is empty; the node never fights | Command authority |
| Every point needs a recorded on-site test write before automation or agents may command it | Command authority |
| Automation commands a valve or damper directly only where it has a fallback or is flagged | Command authority |
| A sequence commands equipment only after a shadow run with a divergence report and promotion by a named person | [Sequence deployment](sequence-deployment.md) (AIO-31) |
| Site model facts are proposed, then accepted by people; changes go through drafts and published revisions | [Site model](site-model.md) (AIO-9) |
| The Haystack driver uses rusty-haystack core and client | Decision log, 2026-12-19 |
| The pilot building is needed only for the final run; earlier milestones run on simulators and bench gear | [First release](https://claude.ai/artifact/VNmEEA71MEEstzf9t1aaF9) (AIO-20) |

## How the two systems connect

*Diagram: The node reads controllers directly and uses the station as a second source (node, station and controllers · three paths)*

Both systems are BACnet clients of the same controllers. The node’s direct path is the authority for every point it can reach. The path from the station carries names, tags, history and the points that exist only there, and the node never writes along it in the first release.

## Reading the station

The station is reachable two ways. Both give the station’s copy of a value, which carries the station’s own polling delay, so neither is the authority for a point the node can read on its controller.

|  | BACnet export | Haystack (nHaystack) |
| --- | --- | --- |
| What the station must have | Points added to its Export Table by the integrator | The nHaystack module and a service user |
| What the node sees | Only exported objects, as one large BACnet device | Every control point and history, tagged or not |
| Identity of a point | Object type and instance, set by hand in the export dialog | An id built from the slot path, such as `C.Drivers.BacnetNetwork.<device>.points.<name>` |
| Names and structure | Object name and description | Display name, slot path, tags, site and equipment references where someone added them |
| History | Only if histories were exported as trend logs | `hisRead` on the point |
| Current values | Polling or COV, as for any device | Polling or a watch |
| Sign-in | The station’s BACnet user and its permissions | HTTP Basic over TLS, usually with a self-signed certificate |
| Node driver | The BACnet driver, nothing new | The Haystack driver (first release, after BACnet) |

### Through the BACnet export

The export needs nothing new on the node, which is why it comes first. Three properties of it shape the design.

- **It shows only what someone exported.** Each exported point is added by hand with its object type and instance number. A station that was never set up to serve BACnet shows only its Device object.
- **Identity can move.** Instance numbers are chosen in the export dialog, so a re-export can renumber. The node keeps the driver binding rule: when identifiers move and names match it proposes a rematch and never applies one itself.
- **Writes are closed unless the station opens them.** A write to an exported point is refused unless the point’s BACnet Writable setting opens that priority and the station’s BACnet user has permission on the point. The node treats the refusal as the normal case.

### Through Haystack

The Haystack path gives the whole station without export work, and it is the only path that carries tags and the slot path. The bench record in rusty-haystack (Niagara 4.15.3.28 with nHaystack 3.3.0.0) fixes four facts the driver must fit.

- **HTTP Basic only.** The station answered a Haystack SCRAM hello with a plain 401. The node signs in with HTTP Basic as a dedicated read-only station user.
- **Self-signed certificate.** The bench needed certificate checks turned off. The node should pin the station’s certificate instead: a person confirms the fingerprint once, and the driver refuses any other certificate. Turning checks off is not offered.
- **Ids follow the slot path.** Renaming or moving a component in the station changes its id. The node stores the id and the display name, and a missing id with a matching name becomes a proposed rematch.
- **An untagged station still answers.** nHaystack serves every control point and history as a point record with current value and history tags. Site and equipment references exist only where the integrator added them.

The slot path is the most useful thing the station offers. A proxy point’s path names the station’s network, device and point, so the node can match a station point to the controller point it already reads directly. That match is how names and tags from the station land on the direct point, and how the node spots the same physical point enabled twice.

### Rules for both paths

- A station point that matches a direct point is never enabled for collection. It stays as an import record that carries the station’s name, tags and history id.
- A point that exists only in the station (a setpoint, a schedule output, a calculated value, a point on a network the node cannot reach) may be enabled, with the station recorded as its source and its extra delay shown.
- Station sources follow the same pacing as devices. A watch or poll set is sized from the enabled points, never from everything the station lists.
- If the station is down, direct points are unaffected. Station-only points go stale and their bindings react as the binding says.

## Who owns each write

A controller point that both systems can command has one priority array and two writers that do not know about each other. The command authority note settles how the node behaves inside its own slots. This section settles how the node’s slots sit beside the station’s.

### What the station does to a controller point

This paragraph is from field knowledge of Niagara, not from a source read for this note, and is not confirmed. A bench station is a stretch goal (owner, 2026-12-19), so the rules below are built to be safe whether or not it holds, and it is proven per site before handover. A Niagara writable point resolves its sixteen inputs inside the station and its BACnet proxy then writes the one resulting value to the controller at a single configured priority. An operator override in Workbench and the station’s own logic therefore arrive in the same controller slot, and a BACnet client cannot tell them apart by reading the controller.

If that holds, two things follow. The station occupies one slot per point, and it can be found by reading the priority array. And a node level placed above that slot silently defeats a Niagara operator override, which is the hazard this section is built around.

### Rule 1: one automation owner per piece of equipment

Each piece of equipment in the site model carries an automation owner: **station**, **node** or **none**. Imported equipment at a Niagara site starts as **station**.

- The node refuses to activate a sequence, a schedule or an agent command on equipment owned by the station. Shadow runs and fault rules are unaffected, because they write nothing.
- People’s commands from the node (the Operator and Emergency levels) are allowed on any point that passed its test write, whoever owns the automation.
- Ownership moves by a named person with the command right, one unit at a time, and the change is recorded with its reason. An agent may propose a handover and cannot make one.
- The owner is a fact in the command ledger’s allow list, so the check sits on the write path and cannot be skipped by a caller.

### Rule 2: survey the slots before confirming the level table

The level table already has to be confirmed on site before any write. At a site with another writer the node makes that confirmation informed.

1. With writes still off, the node reads the priority array of every enabled commandable point, paced like any other read.
2. It shows, per network and per device, which slots hold a value, and where the device supports it, who wrote them (the per-slot source that RB-3123 adds).
3. It lays the proposed level table over that picture and marks each conflict.
4. A table that places a node level on a slot another writer uses on the same point is refused. Sharing a slot would make “release only if still ours” impossible to decide. Niagara’s default priority table likely uses priority 8, where the node’s default table may also sit; the survey refuses that table, so the site’s own table is set before option A. The clash is not verified and is checked on the station stand-in (AIO-144, AIO-150).

The survey is repeated on request and after a station upgrade, and its result is kept with the confirmed table.

### Rule 3: handing equipment from the station to the node

The sequence deployment note requires a shadow run with a divergence report before promotion. Beside a station the shadow run has something better to compare against than nothing: what the station actually commanded. The divergence report for station-owned equipment compares the node’s would-be output with the value observed in the station’s slot, frame by frame.

Promotion then needs one more recorded step, which is the first owner question: what happens to the station’s logic for that equipment.

| Option | What happens at handover | Strength | Weakness |
| --- | --- | --- | --- |
| A. Node above, station stays beneath | The node writes above the station’s slot. The station keeps writing underneath | If the node releases or stops, the controller falls back to the station’s value at once. This meets the fallback rule for direct valve and damper commands | Station loops that see no effect can wind up, so the fallback value may be poor. A Niagara override is defeated unless rule 4 holds |
| B. Station logic switched off | The integrator unlinks or disables the station’s logic for the unit, leaving the station point for overrides only. The node checks the station’s slot is empty before promotion | One controlling logic, no wind-up, a Niagara override still works if the station’s slot sits above the node’s Sequence level | Work inside the station for every unit, and no station fallback |
| C. No handover in the first release | Node automation runs only on equipment the station never commanded | Simplest and safest | Little to show at a Niagara site beyond monitoring and fault detection |

The owner chose A on 2026-12-19, with B available per unit: A keeps a working fallback during the months when trust is being earned, and B is where a unit ends up once the node’s sequence is trusted. The wind-up risk in A is handled by checking the station’s value in the divergence report before every release, not by assuming it.

### Rule 4: a Niagara operator override is honoured

During the overlap operators will keep overriding points in the station’s graphics. With option A that override would sit under the node’s slot and do nothing, with no sign to the operator.

The owner decided on 2026-12-19 that the override is honoured: the node watches the station’s copy of each handed-over point, through the export or Haystack, for the station’s overridden status. When it appears the node treats it as an Operator claim from the station: the node’s automation yields on that point, the claim is shown in the node with the station as its writer, and automation resumes when the status clears. The node reads the override first from the device’s own priority array over the direct path wherever the station’s override lands in a slot, and uses the station’s copy only where it does not. When neither can be read with good quality it counts the point as overridden: it withholds new automation writes on that equipment and lets its leases lapse, so the station’s own control runs, and raises an alarm once the status has been unreadable for two of the station’s read periods. People’s commands are not affected (AIO-147). Whether the station exposes that status reliably on both paths is not verified. It is proven per point, by a recorded override test on site before that point is handed over, and the rule is tested against a scripted station stand-in (AIO-150) with the status both shown and hidden. Until a point has its recorded test and the per-point slot survey has shipped, a node automation write to station-owned equipment, at any automation level (Demand, Agent, Request, Sequence or Schedule), needs the site’s written acceptance for that point that overrides are made in the node. The first wording tied this to the station’s slot sitting above the node’s Sequence and Schedule levels, which can never hold under option A, where the node sits above the station.

### Writing through the station

For a point that exists only in the station, a write would go to the export (if its BACnet Writable setting allows the priority) or through a Haystack point write. Either lands on an input of the station’s point, and the station then decides what reaches the equipment. The node cannot read back the device slot, cannot tell whether its value won, and cannot release with certainty.

The owner decided on 2026-12-19 that the first release does not write through the station at all. Station-only points are read-only to the node, and the allow list cannot be opened for them. The case that will be asked for first is a setpoint held in the station; it is better served by reaching the controller point directly or by moving the setpoint’s ownership to the node.

### What the node never does at a station site

- It does not write priorities 1, 2 or 6, as everywhere.
- It does not relinquish, overwrite or clean up a slot it did not write, including stale station slots. It lists them.
- It does not write through the station’s export or Haystack server in the first release.
- It does not add itself to notification recipient lists, change COV increments, or send time synchronisation. The station stays the time master. Every device action (time synchronisation, reinitialise, acknowledge on the controller, a field schedule write) is off at a station site unless a person enables it for one device, and then goes through command authority as its own ledger entry (AIO-15).

## Importing points, tags and hierarchy

The station is one more proposer in the site model. Everything it supplies arrives as a proposed fact with the station as its source and a reason in words, and reaches the binder, the graph or automation only after a person accepts it.

| The station offers | It becomes | Notes |
| --- | --- | --- |
| Display name and slot path of a point | A proposed label on the matched direct point, and input to naming rules | The slot path’s folders often encode building, floor and unit |
| Slot path naming network, device and point | A proposed match between the station point and a direct controller point | Matched on device name and object name; the path carries no object identifier |
| Haystack tags on a point | Evidence for a proposed point class, through the Haystack tag mapping proposer | Site tags never drive binding, as the site model note says |
| `site` and `equip` records with `siteRef` and `equipRef` | Proposed building and equipment rows, and proposed point ownership | Present only where the integrator tagged the station |
| Units and enumerations | Checked against the direct point’s own units | A disagreement is flagged, not resolved silently |
| History id on a point | The source for a one-time backfill (next section) |  |
| Station hierarchies | Not imported | They are query-defined views over tags, not stored structure |
| Station logic, links, graphics and users | Not imported | Out of scope for coexistence; logic conversion belongs to migration |

Three rules keep the import safe.

- **Station text is untrusted input.** Names, tags and paths are bounded in length and count at read, stored as data, and never interpreted as filters or commands.
- **Import is repeatable.** A second import compares against the first and proposes only differences. Facts a person already accepted or rejected are not proposed again unless the station’s evidence changed.
- **Bulk acceptance is by pattern.** A person accepts “every point under this folder belongs to this unit” as one reviewed rule, as the site model note allows for templates, and the rule is recorded as the basis of each fact.

### What Niagara’s own tagging adds

Niagara 4 stations carry tag dictionaries beside nHaystack’s own tags: the Niagara dictionary, the Haystack dictionary with implied `hs:equipRef` and `hs:siteRef` relations, and a Brick dictionary since 4.14. Tridium’s tagging paper says current nHaystack serves native tags for the namespaces listed in its service’s prioritized namespaces. Whether Brick tags come through that way was not checked. Where they do, they are stronger evidence than Haystack tags because the site model’s vocabulary is Brick.

### A station backup file as a source

A station’s configuration file holds what neither live path gives: each proxy point’s exact device address and object identifier, the links between logic blocks, the schedules, and every tag. Reading it offline puts no load on the station and needs no network account. It would make the station-to-controller match exact where the slot path only suggests it.

It is also an undocumented vendor format that changes between releases, and parsing it is hostile-input work. The owner decided on 2026-12-19 to leave it out of the first release and to build it later as an offline import tool that produces the same proposed facts as the live paths. It is the natural base for the migration feature.

## Histories, alarms and schedules during the overlap

### Histories

A site that has run a station for years has trend data the node’s fault rules and baselines would otherwise wait months to collect. The owner decided on 2026-12-19 on a one-time backfill at import.

- The source is `hisRead` through Haystack, or `ReadRange` on trend logs where the station exports them. The BACnet operations layer already reads trend logs.
- The backfill is bounded and paced: a window chosen by a person, read in slices, at a rate that leaves the station’s own work alone, and it can be paused.
- Backfilled samples land on the matched direct point and are marked as imported from the station, with the station’s interval and the station’s history id. They are never presented as the node’s own readings.
- After the backfill the node collects directly. It does not keep copying the station’s history, because two copies of one trend drift apart and nobody can say which is right.

The [histories note](histories.md) (AIO-55) provides one import door with three routes and leaves the choice of route and the name matching to this note. The order of preference at a station site is the Haystack history read, then exported trend logs, then a CSV file with a mapping. Haystack comes first because it reaches every history without export work and its record carries the slot path. CSV is the route that always works, including on a Niagara 5 station with no Haystack module. On every route a history is attached to a node point only through an accepted match between the station point and the direct point; a history with no accepted match is listed and not imported.

### Alarms

Each system keeps its own alarms. The node does not read, acknowledge or clear the station’s alarms, and the station does not see the node’s.

- Controller alarms are read by the node with a paced event query. The node does not add itself as a notification recipient, because that is a configuration write. This matches the [alarms and events note](alarms-events.md) (AIO-10).
- Acknowledging on the node is local by default. Sending the acknowledgement to the controller is a per-network setting in the alarms note, and at a station site it stays off, because the station is the console of record and two systems acknowledging one alarm put both audit trails in doubt.
- Alarms that exist only in the station, such as alarm extensions on proxy points, are not reachable over BACnet. The first release does not read them. Tridium’s tagging paper mentions alarm operations in nHaystack; they were not examined, and reading station alarms is left for after the first release.
- To keep people from being paged twice, the site picks one system as the notifier for each kind of event. That routing is for the alarms note.

### Schedules

Schedules follow the automation owner. While the station owns a unit, its schedule is the station’s, and the node may read a BACnet Schedule object or the station’s schedule output for display only. When the unit is handed to the node, the schedule moves with it as a person’s deliberate step, and the station’s schedule for that unit is retired in the station. Two live schedules for one unit are never allowed, which is rule 1 applied to time.

## Stages of the overlap

A site moves through five stages. Each one is useful if the site stops there, and the station keeps working unchanged through the first three.

| Stage | The node | The integrator | The operator | Station changes | Release |
| --- | --- | --- | --- | --- | --- |
| 1. Survey | Listens passively, then runs scoped scans. Reads priority arrays. Writes nothing | Gives the node a checked device instance and a read-only station user. Reviews the survey | Nothing changes | A service user; nHaystack if wanted | v0.2 |
| 2. Watch | Collects enabled points directly, imports names and tags, backfills history, runs fault rules | Reviews and accepts proposed matches, classes and equipment. Picks which system notifies | Works in the station as before. Reads faults and trends in the node | None | v0.2 |
| 3. Command by people | Accepts operator commands on tested points at the confirmed levels | Confirms the level table against the survey. Records a test write per point | May override from either system. Sees both systems’ overrides in the node | None | v0.3 |
| 4. Shadow | Runs sequences in shadow against station-owned equipment and reports divergence from what the station commanded | Binds sequence inputs, reads divergence reports, tunes by new revision | Nothing changes | None | v0.4 |
| 5. Handover, unit by unit | Commands handed-over units. Yields to a station override it can see | Moves the automation owner per unit. With option B, disables the station’s logic for it | Overrides in the node, or in the station where rule 4 holds | Per unit, only with option B | v0.4 |

Two things hold at every stage.

- **Either system can be switched off without stopping the other.** The node’s stop switch releases its writes and the station carries on. A stopped station leaves the node’s direct points untouched.
- **Every stage can be reversed.** Handing a unit back to the station is the same recorded step in the other direction: the node releases its slots, confirms they read empty, and the owner returns to the station.

After stage 5 the station may remain for its graphics and its operators for as long as the site wants. Replacing it is a separate feature.

## Niagara 4.15 and Niagara 5

Niagara 4.15 is the last Niagara 4 release and the long-term support line. Niagara 5 was announced for general availability in the fourth quarter of 2026; none of the pages read for this note confirms that it has shipped.

| Fact | Effect on coexistence |
| --- | --- |
| 4.15 is the final N4 release, with updates through late 2028 (the same reseller FAQ gives both Q3 and Q4 2028) | 4.15 is the station the node meets for the next two years. It is the bench target |
| N5 runs on the JACE-9000 and the Supervisor. The JACE-8000 does not move to N5 | Sites on JACE-8000 hardware stay on 4.15 until they replace hardware. They are the sites with the strongest reason to add a node beside the station |
| An N5 station cannot join a system whose Supervisor is still N4; the Supervisor must run the highest version | Sites will be mixed for years. The node must not assume one station version per site |
| Every module must be signed to load in N5, and the N4 security manager is removed | nHaystack is a community module. An N5 station has Haystack only once a signed N5 build of it exists, which was not found |
| N5 moves off Java 8 (sources disagree between Java 21 and Java 25) | Third-party modules must be rebuilt. No effect on a node outside the station |
| A station must be on 4.15 before the N5 migrator runs, and third-party modules need N5 versions | A station upgrade is a likely moment for export tables and slot paths to change. The node reruns the survey and the import comparison after one |
| No source read says BACnet or Haystack behaviour changes in N5 | Not evidence that it is unchanged. The export and the proxy write behaviour need a bench check on N5 when a licence is available |

Three design consequences follow.

1. **BACnet carries everything control needs.** Values, commands, the slot survey and the override check must all work with no Haystack path, because on an N5 station there may be none.
2. **No Kelva module inside the station.** A module would give exact proxy addresses and a clean override signal, and it would also bind the project to Java builds, signing, licences and two station generations. The node stays outside. This is a position of the note, not an owner question, and it can be reopened if a site test or a bench station shows the override check cannot work from outside.
3. **The station version is a recorded fact.** The node records the station’s product version from the Device object or the Haystack `about` record, and shows a warning when it meets a version it has not been tested against.

## With AI off and with AI on

**With AI off** every step above works. The survey, the match between station points and direct points, the tag mapping and the divergence report are rules and tables. People accept facts, confirm the level table, record test writes and move the automation owner.

**With AI on** an agent may speed up the review work and nothing else.

- It may propose matches where names disagree, propose classes from station names and tags, and summarise a divergence report. Each proposal carries its reason and waits for a person.
- It may propose a handover and point at the evidence. It cannot change an automation owner, accept a fact or confirm a level table.
- It commands only node-owned equipment, at the Agent level, inside the bounds the command authority note sets. On station-owned equipment its command is refused on the write path like any other automation.
- The agent stop switch has no effect on the station, and the station has no way to reach the agent.

## What this asks of the engine, library and drivers

Nothing is asked of the engine or the library. The automation owner, the slot survey, the station import and the divergence report against observed commands are all node work. The engine positions of 2026-12-19 apply unchanged: the node takes its engine commit from the library’s pin, and shadow runs at a station site use the same frame timing as anywhere else.

The asks are of the protocol stacks and of the bench. They were filed on 2026-12-19 with the owner’s go-ahead: RB-3129 (priority array survey), RB-3130 (Niagara export interoperability run), AIO-76 (bench station), and the two Haystack client asks as a comment on AIO-60. The owner has since made the bench station a stretch goal: AIO-76 is low priority and blocks nothing, and AIO-150 builds a scripted station stand-in on the simulator in its place, at v0.2.

| Ask | Of | Why |
| --- | --- | --- |
| Certificate pinning in the client configuration, beside the current verify on or off switch | rusty-haystack client | Stations ship self-signed certificates; the node must not turn checks off |
| A paged, bounded history read with a pause point | rusty-haystack client | The one-time backfill must be paced and resumable |
| A recorded interoperability run against a Niagara 4.15 export: object list size, segmentation, multiple-property read limits, status flags including overridden | rusty-bacnet | The export is one device with thousands of objects, which is unlike a field controller |
| A priority array survey call that reads many points under one pacing budget and returns occupied slots per point | rusty-bacnet operations layer | Rule 2. It builds on the existing priority array read and on RB-3123 |
| A Niagara 4.15 station on the bench, with a BACnet controller behind it | Simulation bench project (AIO) | Six claims in this note rest on field knowledge or old sources and need a station to confirm |

The Haystack asks are inputs to the planned refresh of that stack, not blockers. The first release can ship the Haystack path with certificate pinning done in the node’s own TLS setup if the client change is late.

## Owner decisions needed

All five were answered on decision cards on 2026-12-19, each as recommended.

| # | Question | Recommendation | Status |
| --- | --- | --- | --- |
| 1 | When a unit is handed from the station to the node, what happens to the station’s logic for it? | Node writes above the station, which stays beneath as fallback (option A); switching the station’s logic off (option B) is available per unit | Decided 2026-12-19: option A, with B available per unit |
| 2 | During the overlap, is an operator override made in the station honoured by the node? | Yes. The node yields where it can see the override, and option A is limited to points where that is proven or the site accepted otherwise | Decided 2026-12-19: honoured, the node yields |
| 3 | May the node write through the station (export or Haystack) to points that exist only there? | Not in the first release. Station-only points are read-only | Decided 2026-12-19: not in the first release |
| 4 | Does the node copy history out of the station? | Once, at import, bounded and marked as imported. No continuing copy | Decided 2026-12-19: once, at import |
| 5 | Is a station backup file read as an import source? | Not in the first release. Later, as an offline tool that also serves migration | Decided 2026-12-19: later, as an offline tool |

## Amendments after the cross-feature reviews

Made on 2026-12-19, in place in the text above, by owner decision (fold the review corrections into the accepted notes). Sources: the [command and safety review](https://claude.ai/artifact/FvJxtCsisKcMEqiJDaK5fC) (C, G), the [data flow review](https://claude.ai/artifact/T1Fi9yyf3fPgiWT9SpSQTp) (finding 19) and the [plan check](https://claude.ai/artifact/MpVamF7BKWDSVHUAdg79jz). No owner decision of this note was changed; the override rule and option A stand as decided.

1. The interim rule for option A is restated so it can hold: until a point has its override test and the slot survey ships, node automation on station-owned equipment needs a site acceptance per point, at every automation level, not only Sequence and Schedule (C4; AIO-147). Request is included with Demand, Agent, Sequence and Schedule, since it also writes from the node.
2. A station override status that cannot be read: read the device’s priority array first, else count the point as overridden, withhold automation, and alarm after two station read periods (G15, data flow 19; AIO-147).
3. The likely priority 8 clash with Niagara’s default table is refused by the survey and checked on the stand-in (G14; AIO-144, AIO-150).
4. Device actions, time synchronisation included, are off at a station site unless enabled per device, through command authority (C3; AIO-15).
5. The scripted station stand-in (AIO-150) is the v0.2 replacement for the bench station (AIO-76). AIO-148 is folded into AIO-134 as a duplicate (plan check).

## What was checked and what was not

**Read for this note**

- The accepted notes for driver binding, command authority, sequence deployment, the site model and the first release, and the Niagara study.
- The bench record in rusty-haystack at `bda6630` (`demo/niagara_sample`): Niagara 4.15.3.28 with nHaystack 3.3.0.0, validated 2026-07-01. Nine live points were read. Point writes were not exercised there.
- rusty-haystack client at the same commit: `read`, `nav`, `watch_sub`, `watch_poll`, `his_read`, `point_write` and a single on or off switch for certificate checks.
- rusty-bacnet at `f7b6df9`: the operations layer has trend reads, an alarm query and an alarm summary beside the priority array read.
- Tridium’s tagging and relations guides and histories guide from the owner’s research folder: tag dictionaries including Brick since 4.14, implied `hs:equipRef` and `hs:siteRef` relations, history export and import between stations.
- Public pages listed under Sources.

**Not verified: handled by the stand-in, per-site tests and captures until a station is available**

- That a Niagara BACnet proxy writes one resolved value at one configured priority, and what the default priority is.
- That the station’s overridden status is visible through the export’s status flags and through nHaystack’s current status.
- How the Export Table assigns and keeps instance numbers across edits and upgrades.
- How nHaystack maps a point write’s level onto a station point’s inputs, and what permissions it needs.
- Whether Brick and Niagara dictionary tags come through nHaystack.
- Request size and time to inventory a large export.

**Not found**

- Confirmation that Niagara 5 has reached general availability, and its exact version.
- A signed Niagara 5 build of nHaystack.
- Any statement of BACnet or Haystack behaviour changes in Niagara 5.
- Licence limits on the BACnet export.

## Sources

- [Forest Rock: Niagara 5 frequently asked questions](https://docs.forestrock.co.uk/niagara-5-frequently-asked-questions) (reseller page, modified 2026-09-01)
- [Forest Rock: Niagara 5 customer questions](https://docs.forestrock.co.uk/niagara-5-customer-help-q-a)
- [Forest Rock: Niagara 4.15u5 and 4.14u6 release notice](https://docs.forestrock.co.uk/niagara-framework-4-15u5-4-14u6-now-available)
- [Tridium: Niagara 5 product page](https://www.tridium.com/us/en/Products/niagara/niagara5)
- [Tridium: Niagara Summit 2026 session NW1](https://www.tridium.com/content/dam/tridium/en/documents/niagara-summit-2026/application/tri-niagara-summit-2026-session-nw1.pdf)
- [Innon: using the BACnet export table](https://know.innon.com/would-you-like-to-know-how-to-use-the-bacnet-export-table-here-is-a-good-insight-into-how)
- [Schneider Electric community: third-party BACnet writes to a station](https://community.se.com/t5/Building-Automation-Knowledge/Allowing-external-third-party-writes-from-BACnet-to-properties/ta-p/1083)
- [Project Haystack: NHaystack whitepaper](https://www.project-haystack.org/file/7/NHaystack-Whitepaper.pdf) (2013, Niagara AX era)
- [Tridium: Niagara tagging whitepaper, May 2021](https://www.tridium.com/content/dam/tridium/en/documents/document-lists/2021-0020%20Niagara%20Tagging%20Whitepaper%20May%202021.pdf)
- [Tridium: nHaystack upgraded, Haystack Connections issue 5](https://www.tridium.com/content/dam/tridium/en/documents/niagara-4/nHaystack%20Upgraded%20-%20Project%20Haystack%20Connections%20Magazine%20Issue%205.pdf)

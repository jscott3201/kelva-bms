# Design note: running beside an existing building management system (AIO-19)

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

Accepted by the owner on 2026-12-19 as the baseline for running beside a building management system (BMS), with all five owner decisions answered. Design only: nothing here is built or measured. Amended on 2026-12-19 with the corrections of the cross-feature reviews; the section “Amendments after the cross-feature reviews” lists each change and its source. Amended on 2026-12-21 after the priority array cross-note pass (Rule 2, steps 5 and 6).

“The BMS” in this note is the building management system of the site, whatever the product, as long as it is compatible with BACnet or Haystack. “The studied BMS” is the one product whose documents and bench record this note draws on; “The studied BMS and its versions” names it. What the note says of the studied BMS is not known to hold for another product.

## Recommendation

The site already runs a BMS. The node stays outside it and treats it as three things at once: another BACnet client on the same controllers, a second source for points that exist only in the BMS, and the best available evidence for names, tags and structure. It never becomes a module inside the BMS, and it never depends on the BMS being up.

1. **Read controllers directly, read the BMS for the rest.** This is already decided (AIO-8). The BMS’s BACnet export works on day one because it is an ordinary BACnet device. The Haystack path is added for what the export cannot give: the whole BMS without export engineering, tags, site and equipment references, and history.
2. **One automation owner per piece of equipment.** Each unit carries a recorded owner: the BMS, the node, or nobody. The node refuses to activate a sequence on equipment the BMS still owns. Ownership moves by a named person, one unit at a time.
3. **Survey before the level table is confirmed.** At a site with a BMS the node reads the priority arrays of commandable points before any write is allowed, shows which slots other writers already use, and refuses a level table that shares a slot with one of them. A slot a field schedule writes is refused per point, not for the whole table.
4. **The BMS is evidence, never authority, for the site model.** Its names, tags and references arrive as proposed facts with the BMS as their source. People accept them, as the site model note requires.
5. **Histories are copied once, alarms are not copied.** The node backfills history from the BMS at import and then collects directly. Each system keeps its own alarms and the site chooses which one notifies people.
6. **BACnet is the durable path.** The Haystack path may be missing. Not every BMS serves Haystack, and the studied BMS does it with a separate module that its next major version loads only if it is signed. Nothing the node needs for control may depend on it.

The overlap runs in five stages, from a passive survey to equipment handed over unit by unit. Retiring the BMS is a later feature (FS-20 migration) and is outside this note.

## What is already decided

This note adds to the accepted notes and does not reopen them.

| Decision | Where |
| --- | --- |
| The first release is a site node above existing controllers that coexists with the BMS a site already has | Owner, 2026-12-18 |
| BACnet first, then Haystack. oBIX is not supported | Owner, 2026-12-18 |
| At a site with a BMS the node talks to controllers directly; the BMS is used only for what the node cannot reach directly | [Driver binding](driver-binding.md) (AIO-8) |
| MS/TP is reached only through BACnet routers; the node does not join trunks | Driver binding |
| The node collects only enabled points, and serves only a minimal BACnet Device object | Driver binding |
| Polite second client: paced requests, a subscription budget per device, scoped scans, no configuration writes except by a person's device action or engineering write, each off unless enabled for that device, foreign device and not BBMD | Driver binding |
| Seven named command levels mirror to their own BACnet slots; the shipped table (7, 8, 10, 12, 13, 14, 15) must be confirmed on site before any write | [Command authority](command-authority.md) (AIO-15) |
| A slot changed by something else is rewritten only if it is empty; the node never fights | Command authority |
| Every point needs a recorded on-site test write before automation or agents may command it | Command authority |
| Automation commands a valve or damper directly only where it has a fallback or is flagged | Command authority |
| A sequence commands equipment only after a shadow run with a divergence report and promotion by a named person | [Sequence deployment](sequence-deployment.md) (AIO-31) |
| Site model facts are proposed, then accepted by people; changes go through drafts and published revisions | [Site model](site-model.md) (AIO-9) |
| The Haystack driver uses rusty-haystack core and client | Owner, 2026-12-19 |
| No real building is needed for a release, v0.12 included: every milestone runs on simulators and bench gear | First release (AIO-20), as the owner changed it on 2026-12-23 (AIO-1137) |

## How the two systems connect

*Diagram: The node reads controllers directly and uses the BMS as a second source (node, BMS and controllers · three paths)*

Both systems are BACnet clients of the same controllers. The node’s direct path is the authority for every point it can reach. The path from the BMS carries names, tags, history and the points that exist only there, and the node never writes along it in the first release.

## Reading the BMS

A BMS can be reachable two ways, and may offer only one of them. Both give the BMS’s copy of a value, which carries the BMS’s own polling delay, so neither is the authority for a point the node can read on its controller.

This section describes both paths as the studied BMS offers them. Another product may differ in any detail, so the driver learns what a BMS offers from its answers and assumes none of it. The rules for both paths, at the end of the section, hold for every BMS.

| In the studied BMS | BACnet export | Haystack |
| --- | --- | --- |
| What the BMS must have | Points added to its export by the integrator | A Haystack server, often a separate module, and a service user |
| What the node sees | Only exported objects, as one large BACnet device | Every control point and history, tagged or not |
| Identity of a point | Object type and instance, set by hand when it is exported | An id built from the point’s path, which names the network, the device and the point |
| Names and structure | Object name and description | Display name, path, tags, site and equipment references where someone added them |
| History | Only if histories were exported as trend logs | `hisRead` on the point |
| Current values | Polling or COV, as for any device | Polling or a watch |
| Sign-in | The BMS’s BACnet user and its permissions | HTTP Basic over TLS, usually with a self-signed certificate |
| Node driver | The BACnet driver, nothing new | The Haystack driver (first release, after BACnet) |

### Through the BACnet export

The export needs nothing new on the node, which is why it comes first. Three properties of it, as found in the studied BMS, shape the design.

- **It shows only what someone exported.** Each exported point is added by hand with its object type and instance number. A BMS that was never set up to serve BACnet shows only its Device object.
- **Identity can move.** Instance numbers are chosen by the person who exports, so a re-export can renumber. The node keeps the driver binding rule: when identifiers move and names match it proposes a rematch and never applies one itself.
- **Writes are closed unless the BMS opens them.** A write to an exported point is refused unless a setting of the point opens that priority and the BMS’s BACnet user has permission on the point. The node treats the refusal as the normal case.

### Through Haystack

The Haystack path gives the whole BMS without export work, and it is the only path that carries tags and the point’s path inside the BMS. The bench record in rusty-haystack, made against the studied BMS, gives four facts that the driver must be able to handle.

- **HTTP Basic only.** The studied BMS answered a Haystack SCRAM hello with a plain 401. There the node signs in with HTTP Basic as a dedicated read-only BMS user.
- **Self-signed certificate.** The bench needed certificate checks turned off. The node should trust the BMS’s certificate by its key digest instead (a `kd_` row of purpose Haystack server, [certificates-and-keys.md](certificates-and-keys.md)): a person at the box confirms the fingerprint once, and the driver refuses any other certificate. Turning checks off is not offered.
- **Ids follow the path.** Renaming or moving a component in the studied BMS changes its id. The node stores the id and the display name, and a missing id with a matching name becomes a proposed rematch.
- **A BMS without tags still answers.** The Haystack module of the studied BMS serves every control point and history as a point record with current value and history tags. Site and equipment references exist only where the integrator added them.

The path is the most useful thing the studied BMS offers. The path of a point that stands for a controller’s point names the BMS’s network, device and point. With such a path the node can match a BMS point to the controller point it already reads directly. That match is how names and tags from the BMS land on the direct point, and how the node spots the same physical point enabled twice.

### Rules for both paths

- A BMS point that matches a direct point is never enabled for collection. It stays as an import record that carries the BMS’s name, tags and history id.
- A point that exists only in the BMS (a setpoint, a schedule output, a calculated value, a point on a network the node cannot reach) may be enabled, with the BMS recorded as its source and its extra delay shown.
- BMS sources follow the same pacing as devices. A watch or poll set is sized from the enabled points, never from everything the BMS lists.
- If the BMS is down, direct points are unaffected. BMS-only points go stale and their bindings react as the binding says.

## Who owns each write

A controller point that both systems can command has one priority array and two writers that do not know about each other. The command authority note settles how the node behaves inside its own slots. This section settles how the node’s slots sit beside the BMS’s.

### What the BMS does to a controller point

This paragraph is from field knowledge of the studied BMS, not from a source read for this note, and is not confirmed. A bench BMS is a stretch goal (owner, 2026-12-19), so the rules below are built to be safe whether or not it holds, and it is proven per site before handover. In the studied BMS a writable point resolves its sixteen inputs inside the BMS, and the BMS then writes the one resulting value to the controller at a single configured priority. An operator override made in the BMS’s tool and the output of its logic therefore arrive in the same controller slot, and a BACnet client cannot tell them apart by reading the controller.

If that holds, two things follow. The BMS occupies one slot per point, and it can be found by reading the priority array. And a node level placed above that slot silently defeats an operator override made in the BMS, which is the hazard this section is built around.

### Rule 1: one automation owner per piece of equipment

Each piece of equipment in the site model carries an automation owner: **BMS**, **node** or **none**. Imported equipment at a site with a BMS starts as **BMS**.

- The node refuses to activate a sequence, a schedule or an agent command on equipment owned by the BMS. Shadow runs and fault rules are unaffected, because they write nothing.
- People’s commands from the node (the Operator and Emergency levels) are allowed on any point that passed its test write, whoever owns the automation.
- Ownership is a fact of the allow list, so moving it is an authority change: a named person with Administer access and a fresh sign-in ([settings-and-rights.md](settings-and-rights.md)), one unit at a time, with a reason that is recorded (design lead, 2026-12-22, AIO-907; it was the Publish right). An agent may propose a handover and cannot make one.
- The owner is a fact in the command ledger’s allow list, so the check sits on the write path and cannot be skipped by a caller.

### Rule 2: survey the slots before confirming the level table

The level table already has to be confirmed on site before any write. At a site with another writer the node makes that confirmation informed.

1. With writes still off, the node reads the priority array of every enabled commandable point, paced like any other read.
2. It shows, per network and per device, which slots hold a value, and where the device supports it, who wrote them (the per-slot source that RB-3123 adds).
3. It lays the proposed level table over that picture and marks each conflict.
4. A table that places a node level on a slot another writer uses on the same point is refused. Sharing a slot would make “release only if still ours” impossible to decide. The default priority table of the studied BMS likely uses priority 8, where the node’s default table may also sit; the survey refuses that table, so the site’s own table is set before option A. The clash is not verified and is checked on the BMS stand-in (AIO-144, AIO-150). A re-survey after the table is confirmed that finds another writer on a node level’s slot does not undo the confirmation: claims at that level are refused on that point alone, the point is listed for a person with the writer recorded, and the rest of the table stands, as for a field schedule in step 5.
5. A slot that a field schedule writes (its references name the point and its Priority\_For\_Writing is the slot; schedules-calendars.md, “The slot a field schedule writes”) is not a table conflict. Claims at the level that maps to it are refused on that point alone, the point is listed for a person, and the rest of the table stands. The slot is that schedule’s: never an orphan, never offered for takeover and never counted as a manual override.
6. **Proposing a shared point.** For a point on a virtual array (a BACnet property with no priority array, a Modbus register beside the BMS), the allow list proposes marking it shared when any of these holds: the survey or the watch before writes saw its value change with no node claim and no node write on its way; the BMS’s export or Haystack server offers the same source as a writable point; or a person declared the network shared with the BMS. The proposal names its evidence, and a person accepts or refuses it as a recorded configured value act (command-authority.md, “The relinquish default”). Nothing marks a point shared on its own. A point already on the allow list that shows an outside value later gets the same offer through the “outside override seen” event.

The survey is repeated on request and after a BMS upgrade, and its result is kept with the confirmed table. A point whose survey shows another writer is recorded with that writer, so its slot is not an orphan at the next start-up.

### Rule 3: handing equipment from the BMS to the node

The sequence deployment note requires a shadow run with a divergence report before promotion. Beside a BMS the shadow run has something better to compare against than nothing: what the BMS actually commanded. The divergence report for BMS-owned equipment compares the node’s would-be output with the value observed in the BMS’s slot, frame by frame.

Promotion then needs one more recorded step, which is the first owner question: what happens to the BMS’s logic for that equipment.

| Option | What happens at handover | Strength | Weakness |
| --- | --- | --- | --- |
| A. Node above, BMS stays beneath | The node writes above the BMS’s slot. The BMS keeps writing underneath | If the node releases or stops, the controller falls back to the BMS’s value at once. This meets the fallback rule for direct valve and damper commands | BMS loops that see no effect can wind up, so the fallback value may be poor. An override made in the BMS is defeated unless rule 4 holds |
| B. BMS logic switched off | The integrator unlinks or disables the BMS’s logic for the unit, leaving the BMS point for overrides only. The node checks the BMS’s slot is empty before promotion | One controlling logic, no wind-up, an override made in the BMS still works if the BMS’s slot sits above the node’s Sequence level | Work inside the BMS for every unit, and no BMS fallback |
| C. No handover in the first release | Node automation runs only on equipment the BMS never commanded | Simplest and safest | Little to show at a site with a BMS beyond monitoring and fault detection |

The owner chose A on 2026-12-19, with B available per unit: A keeps a working fallback during the months when trust is being earned, and B is where a unit ends up once the node’s sequence is trusted. The wind-up risk in A is handled by checking the BMS’s value in the divergence report before every release, not by assuming it.

### Rule 4: an operator override made in the BMS is honoured

During the overlap operators will keep overriding points in the BMS’s graphics. With option A that override would sit under the node’s slot and do nothing, with no sign to the operator.

The owner decided on 2026-12-19 that the override is honoured: the node watches the BMS’s copy of each handed-over point, through the export or Haystack, for the BMS’s overridden status. When it appears the node treats it as an Operator claim from the BMS: the node’s automation yields on that point, the claim is shown in the node with the BMS as its writer, and automation resumes when the status clears. The node reads the override first from the device’s own priority array over the direct path wherever the BMS’s override lands in a slot, and uses the BMS’s copy only where it does not. When neither can be read with good quality it counts the point as overridden: it withholds new automation writes on that equipment and lets its leases lapse, so the BMS’s own control runs, and raises an alarm once the status has been unreadable for two of the BMS’s read periods. People’s commands are not affected (AIO-147). Whether the BMS exposes that status reliably on both paths is not verified. It is proven per point, by a recorded override test on site before that point is handed over, and the rule is tested against a scripted BMS stand-in (AIO-150) with the status both shown and hidden. Until a point has its recorded test and the per-point slot survey has shipped, a node automation write to BMS-owned equipment, at any automation level (Demand, Agent, Request, Sequence or Schedule), needs the site’s written acceptance for that point that overrides are made in the node. The first wording tied this to the BMS’s slot sitting above the node’s Sequence and Schedule levels, which can never hold under option A, where the node sits above the BMS.

### Writing through the BMS

For a point that exists only in the BMS, a write would go to the export (if the BMS opens that priority for writing) or through a Haystack point write. Either lands on an input of the BMS’s point, and the BMS then decides what reaches the equipment. The node cannot read back the device slot, cannot tell whether its value won, and cannot release with certainty.

The owner decided on 2026-12-19 that the first release does not write through the BMS at all. BMS-only points are read-only to the node, and the allow list cannot be opened for them. The case that will be asked for first is a setpoint held in the BMS; it is better served by reaching the controller point directly or by moving the setpoint’s ownership to the node.

### What the node never does at a site with a BMS

- It does not write slots 1, 2, 5, 6 or 16 from the site table, as everywhere; slot 5 is used only by the per-device Emergency rule (command-authority.md).
- It does not relinquish, overwrite or clean up a slot it did not write, including stale BMS slots. It lists them.
- It does not write through the BMS’s export or Haystack server in the first release.
- It never changes a COV increment or sends time synchronisation by itself, and it adds itself to a controller's notification recipient list only through the alarm recipient entry device action. The BMS stays the time master. Every device action (time synchronisation, reinitialise, acknowledge on the controller, a field schedule write, the node's alarm recipient entry) is off at a site with a BMS unless a person enables it for one device, and then goes through command authority as its own ledger entry (AIO-15). An engineering write, which is how a person could change a COV increment, is off in the same way: an Administrator enables it for one device, and a person with the Engineering write right makes it in engineering mode ([remote-administration.md](remote-administration.md), “Toolbox engineering mode”).

## Importing points, tags and hierarchy

The BMS is one more proposer in the site model. Everything it supplies arrives as a proposed fact with the BMS as its source and a reason in words, and reaches the binder, the graph or automation only after a person accepts it.

| What the BMS may offer | It becomes | Notes |
| --- | --- | --- |
| Display name and path of a point | A proposed label on the matched direct point, and input to naming rules | In the studied BMS the path’s folders often encode building, floor and unit |
| Path naming network, device and point | A proposed match between the BMS point and a direct controller point | Matched on device name and object name; the path in the studied BMS carries no object identifier |
| Haystack tags on a point | Evidence for a proposed point class, through the Haystack tag mapping proposer | Site tags never drive binding, as the site model note says |
| `site` and `equip` records with `siteRef` and `equipRef` | Proposed building and equipment rows, and proposed point ownership | Present only where the integrator tagged the BMS |
| Units and enumerations | Checked against the direct point’s own units | A disagreement is flagged, not resolved silently |
| History id on a point | The source for a one-time backfill (next section) |  |
| BMS hierarchies | Not imported | They are query-defined views over tags, not stored structure |
| BMS logic, links, graphics and users | Not imported | Out of scope for coexistence; logic conversion belongs to migration |

Three rules keep the import safe.

- **BMS text is untrusted input.** Names, tags and paths are bounded in length and count at read, stored as data, and never interpreted as filters or commands.
- **Import is repeatable.** A second import compares against the first and proposes only differences. Facts a person already accepted or rejected are not proposed again unless the BMS’s evidence changed.
- **Bulk acceptance is by pattern.** A person accepts “every point under this folder belongs to this unit” as one reviewed rule, as the site model note allows for templates, and the rule is recorded as the basis of each fact.

### What a BMS’s own tagging adds

A BMS may carry tag dictionaries beside its Haystack module’s own tags. The studied BMS has three: its own native dictionary, a Haystack dictionary with implied `hs:equipRef` and `hs:siteRef` relations, and, since version 4.14, a Brick dictionary. The vendor’s tagging paper says that the current Haystack module serves native tags for the namespaces listed in its service’s prioritized namespaces. Whether Brick tags come through that way was not checked. Where they do, they are stronger evidence than Haystack tags because the site model’s vocabulary is Brick.

### A BMS backup file as a source

The configuration file of the studied BMS holds what neither live path gives: the exact device address and object identifier behind each point, the links between logic blocks, the schedules, and every tag. Reading it offline puts no load on the BMS and needs no network account. It would make the BMS-to-controller match exact where the path only suggests it.

It is also an undocumented vendor format that changes between releases, and parsing it is hostile-input work. The owner decided on 2026-12-19 to leave it out of the first release and to build it later as an offline import tool that produces the same proposed facts as the live paths. It is the natural base for the migration feature.

## Histories, alarms and schedules during the overlap

### Histories

A site that has run a BMS for years has trend data the node’s fault rules and baselines would otherwise wait months to collect. The owner decided on 2026-12-19 on a one-time backfill at import.

- The source is `hisRead` through Haystack, or `ReadRange` on trend logs where the BMS exports them. The BACnet operations layer already reads trend logs.
- The backfill is bounded and paced: a window chosen by a person, read in slices, at a rate that leaves the BMS’s own work alone, and it can be paused.
- Backfilled samples land on the matched direct point and are marked as imported from the BMS, with the BMS’s interval and the BMS’s history id. They are never presented as the node’s own readings.
- After the backfill the node collects directly. It does not keep copying the BMS’s history, because two copies of one trend drift apart and nobody can say which is right.

The [histories note](histories.md) (AIO-55) provides one import door with three routes and leaves the choice of route and the name matching to this note. The order of preference at a site with a BMS is the Haystack history read, then exported trend logs, then a CSV file with a mapping. Haystack comes first because, in the studied BMS, it reaches every history without export work and its record carries the point’s path. CSV is the route that always works, including on a BMS with no Haystack module. On every route a history is attached to a node point only through an accepted match between the BMS point and the direct point; a history with no accepted match is listed and not imported.

### Alarms

Each system keeps its own alarms. The node does not read, acknowledge or clear the BMS’s alarms, and the BMS does not see the node’s.

- Controller alarms are read by the node with a paced event query. The node does not add itself as a notification recipient unless a person enables the alarm recipient entry device action for that controller, which changes only the node's own entry ([remote-administration.md](remote-administration.md), engineering mode item 7). This matches the [alarms and events note](alarms-events.md) (AIO-10).
- Acknowledging on the node is local by default. Sending the acknowledgement to the controller is a per-network setting in the alarms note, and at a site with a BMS it stays off, because the BMS is the console of record and two systems acknowledging one alarm put both audit trails in doubt.
- Alarms that exist only in the BMS, such as those it raises on its own copy of a point, may not be reachable over BACnet; in the studied BMS they are not. The first release does not read them. The tagging paper of the studied BMS mentions alarm operations in its Haystack module; they were not examined, and reading BMS alarms is left for after the first release.
- To keep people from being paged twice, the site picks one system as the notifier for each kind of event. That routing is for the alarms note.

### Schedules

Schedules follow the automation owner. While the BMS owns a unit, its schedule is the BMS’s, and the node may read a BACnet Schedule object or the BMS’s schedule output for display only. When the unit is handed to the node, the schedule moves with it as a person’s deliberate step, and the BMS’s schedule for that unit is retired in the BMS. Two live schedules for one unit are never allowed, which is rule 1 applied to time.

## Stages of the overlap

A site moves through five stages. Each one is useful if the site stops there, and the BMS keeps working unchanged through the first three.

| Stage | The node | The integrator | The operator | BMS changes | Release |
| --- | --- | --- | --- | --- | --- |
| 1. Survey | Listens passively, then runs scoped scans. Writes nothing | Gives the node a checked device instance (in the node file until v0.7, with the rest of the network row; [configuration-identity.md](configuration-identity.md), “The confirm window”) and a read-only BMS user. Reviews the survey | Nothing changes | A service user; a Haystack module if wanted | v0.3 |
| 2. Watch | Collects enabled points directly, imports names and tags, backfills history, runs fault rules | Reviews and accepts proposed matches, classes and equipment. Picks which system notifies | Works in the BMS as before. Reads faults and trends in the node; as an installed package, works one list of alarms and fault cases there and logs complaints | None | v0.5.1; as an installed package v0.5.2 |
| 3. Command by people | Reads the priority arrays of commandable points (the slot survey, AIO-144), then accepts operator commands on tested points at the confirmed levels | Confirms the level table against the survey. Records a test write per point | May override from either system. Sees both systems’ overrides in the node | None | v0.6 |
| 4. Shadow | Runs sequences in shadow against BMS-owned equipment and reports divergence from what the BMS commanded | Binds sequence inputs, reads divergence reports, tunes by new revision | Nothing changes | None | v0.10 |
| 5. Handover, unit by unit | Commands handed-over units. Yields to a BMS override it can see | Moves the automation owner per unit. With option B, disables the BMS’s logic for it | Overrides in the node, or in the BMS where rule 4 holds | Per unit, only with option B | v0.10 |

Two things hold at every stage.

- **Either system can be switched off without stopping the other.** The node’s stop switch releases its writes and the BMS carries on. A stopped BMS leaves the node’s direct points untouched.
- **Every stage can be reversed.** Handing a unit back to the BMS is the same recorded step in the other direction: the node releases its slots, confirms they read empty, and the owner returns to the BMS.

After stage 5 the BMS may remain for its graphics and its operators for as long as the site wants. Replacing it is a separate feature.

## The studied BMS and its versions

This section is about one product, so it names it: Tridium’s Niagara Framework, with its community Haystack module, nHaystack. Names of products are trademarks of their owners and are used here only to describe interoperability.

Version 4.15 is the last version 4 release and the long-term support line. Version 5 was announced for general availability in the fourth quarter of 2026; none of the pages read for this note confirms that it has shipped.

| Fact | Effect on coexistence |
| --- | --- |
| 4.15 is the final version 4 release, with updates through late 2028 (the same reseller FAQ gives both Q3 and Q4 2028) | 4.15 is the version the node meets for the next two years. It is the bench target |
| Version 5 runs on the vendor’s newest front-end hardware (the BMS’s own, not a field controller) and on its supervisor software. The generation of front-end hardware before it does not move to version 5 | Sites on the older hardware stay on 4.15 until they replace it. They are the sites with the strongest reason to add a node beside the BMS |
| A version 5 front end cannot join a system whose supervisor is still on version 4; the supervisor must run the highest version | Sites will be mixed for years. The node must not assume one BMS version per site |
| Every module must be signed to load in version 5, and the version 4 security manager is removed | The Haystack module is a community module. A version 5 site has Haystack only once a signed build of it for version 5 exists, which was not found |
| Version 5 moves off Java 8 (sources disagree between Java 21 and Java 25) | Third-party modules must be rebuilt. No effect on a node outside the BMS |
| A system must be on 4.15 before the version 5 migrator runs, and third-party modules need version 5 builds | An upgrade of the BMS is a likely moment for exported points and point paths to change. The node reruns the survey and the import comparison after one |
| No source read says BACnet or Haystack behaviour changes in version 5 | Not evidence that it is unchanged. The export, and the way the BMS writes to a controller, need a bench check on version 5 when a licence is available |

Three design consequences follow.

1. **BACnet carries everything control needs.** Values, commands, the slot survey and the override check must all work with no Haystack path, because at some sites there may be none.
2. **No Kelva module inside the BMS.** A module would give the exact address behind each point and a clean override signal, and it would also bind the project to one vendor’s builds, signing, licences and product generations. The node stays outside. This is a position of the note, not an owner question, and it can be reopened if a site test or a bench BMS shows the override check cannot work from outside.
3. **The BMS’s version is a recorded fact.** The node records the product and version from the Device object or the Haystack `about` record, and shows a warning when it meets a version it has not been tested against.

## With AI off and with AI on

**With AI off** every step above works. The survey, the match between BMS points and direct points, the tag mapping and the divergence report are rules and tables. People accept facts, confirm the level table, record test writes and move the automation owner.

**With AI on** an agent may speed up the review work and nothing else.

- It may propose matches where names disagree, propose classes from BMS names and tags, and summarise a divergence report. Each proposal carries its reason and waits for a person.
- It may propose a handover and point at the evidence. It cannot change an automation owner, accept a fact or confirm a level table.
- It commands only node-owned equipment, at the Agent level, inside the bounds the command authority note sets. On BMS-owned equipment its command is refused on the write path like any other automation.
- The agent stop switch has no effect on the BMS, and the BMS has no way to reach the agent.

## What this asks of the engine, library and drivers

Nothing is asked of the engine or the library. The automation owner, the slot survey, the BMS import and the divergence report against observed commands are all node work. The engine positions of 2026-12-19 apply unchanged: the node takes its engine commit from the library’s pin, and shadow runs at a site with a BMS use the same frame timing as anywhere else.

The asks are of the protocol stacks and of the bench. They were filed on 2026-12-19 with the owner’s go-ahead: RB-3129 (priority array survey), RB-3130 (interoperability run against the BMS’s BACnet export), AIO-76 (bench BMS), and the two Haystack client asks as a comment on AIO-60. The owner has since made the bench BMS a stretch goal: AIO-76 is low priority and blocks nothing, and AIO-150 builds a scripted BMS stand-in on the simulator in its place, at v0.7.

| Ask | Of | Why |
| --- | --- | --- |
| Certificate pinning in the client configuration, beside the current verify on or off switch | rusty-haystack client | The studied BMS ships with a self-signed certificate; the node must not turn checks off. Not needed once the node supplies the HTTP client ([driver-binding.md](driver-binding.md)), because it then checks the certificate itself |
| A paged, bounded history read with a pause point | rusty-haystack client | The one-time backfill must be paced and resumable |
| A recorded interoperability run against the BACnet export of the studied BMS at version 4.15: object list size, segmentation, multiple-property read limits, status flags including overridden | rusty-bacnet | The export is one device with thousands of objects, which is unlike a field controller |
| A priority array survey call that reads many points under one pacing budget and returns occupied slots per point | rusty-bacnet operations layer | Rule 2. It builds on the existing priority array read and on RB-3123 |
| The studied BMS at version 4.15 on the bench, with a BACnet controller behind it | Simulation bench project (AIO) | Six claims in this note rest on field knowledge or old sources and need a real BMS to confirm |

The Haystack asks are inputs to the planned refresh of that stack, not blockers. The first release can ship the Haystack path with certificate pinning done in the node’s own TLS setup if the client change is late.

## Owner decisions needed

All five were answered on decision cards on 2026-12-19, each as recommended.

| # | Question | Recommendation | Status |
| --- | --- | --- | --- |
| 1 | When a unit is handed from the BMS to the node, what happens to the BMS’s logic for it? | Node writes above the BMS, which stays beneath as fallback (option A); switching the BMS’s logic off (option B) is available per unit | Decided 2026-12-19: option A, with B available per unit |
| 2 | During the overlap, is an operator override made in the BMS honoured by the node? | Yes. The node yields where it can see the override, and option A is limited to points where that is proven or the site accepted otherwise | Decided 2026-12-19: honoured, the node yields |
| 3 | May the node write through the BMS (export or Haystack) to points that exist only there? | Not in the first release. BMS-only points are read-only | Decided 2026-12-19: not in the first release |
| 4 | Does the node copy history out of the BMS? | Once, at import, bounded and marked as imported. No continuing copy | Decided 2026-12-19: once, at import |
| 5 | Is a BMS backup file read as an import source? | Not in the first release. Later, as an offline tool that also serves migration | Decided 2026-12-19: later, as an offline tool |

## Amendments after the cross-feature reviews

Made on 2026-12-19, in place in the text above, by owner decision (fold the review corrections into the accepted notes). Sources: the command and safety review (C, G), the data flow review (finding 19) and the plan check. No owner decision of this note was changed; the override rule and option A stand as decided.

1. The interim rule for option A is restated so it can hold: until a point has its override test and the slot survey ships, node automation on BMS-owned equipment needs a site acceptance per point, at every automation level, not only Sequence and Schedule (C4; AIO-147). Request is included with Demand, Agent, Sequence and Schedule, since it also writes from the node.
2. A BMS override status that cannot be read: read the device’s priority array first, else count the point as overridden, withhold automation, and alarm after two BMS read periods (G15, data flow 19; AIO-147).
3. The likely priority 8 clash with the default table of the studied BMS is refused by the survey and checked on the stand-in (G14; AIO-144, AIO-150).
4. Device actions, time synchronisation and the node's alarm recipient entry included, are off at a site with a BMS unless enabled per device, through command authority (C3; AIO-15).
5. The scripted BMS stand-in (AIO-150) is the v0.7 replacement for the bench BMS (AIO-76). AIO-148 is folded into AIO-134 as a duplicate (plan check).

### Amendment after the priority array cross-note pass

Made on 2026-12-21 by the design lead, from the build lead’s findings (AIO-818, AIO-822), to match command-authority.md, “One priority array for every point”, and schedules-calendars.md, “The slot a field schedule writes”. Rule 2 gains step 5 (a field schedule’s slot is refused per point, not as a table conflict) and step 6 (when the allow list proposes a shared point, and on what evidence). No owner decision of this note changed.

## What was checked and what was not

**Read for this note**

- The accepted notes for driver binding, command authority, sequence deployment, the site model and the first release, and the earlier study of the product named above.
- The bench record in rusty-haystack at `bda6630` (`demo/niagara_sample`): the studied BMS at 4.15.3.28 with its Haystack module at 3.3.0.0, validated 2026-07-01. Nine live points were read. Point writes were not exercised there.
- rusty-haystack client at the same commit: `read`, `nav`, `watch_sub`, `watch_poll`, `his_read`, `point_write` and a single on or off switch for certificate checks.
- rusty-bacnet at `f7b6df9`: the operations layer has trend reads, an alarm query and an alarm summary beside the priority array read.
- The vendor’s tagging and relations guides and histories guide: tag dictionaries including Brick since 4.14, implied `hs:equipRef` and `hs:siteRef` relations, history export and import between systems.
- Public pages listed under Sources.

**Not verified: handled by the stand-in, per-site tests and captures until a BMS is available**

- That the studied BMS writes one resolved value to a controller point at one configured priority, and what the default priority is.
- That the BMS’s overridden status is visible through the export’s status flags and through the current status that its Haystack module serves.
- How the export assigns and keeps instance numbers across edits and upgrades.
- How the Haystack module maps a point write’s level onto the inputs of a point in the BMS, and what permissions it needs.
- Whether tags from the Brick dictionary and the BMS’s own dictionary come through the Haystack module.
- Request size and time to inventory a large export.

**Not found**

- Confirmation that version 5 of the studied BMS has reached general availability, and its exact version.
- A signed build of the Haystack module for version 5.
- Any statement of BACnet or Haystack behaviour changes in version 5.
- Licence limits on the BACnet export.

## Sources

Titles and addresses are given as published, so they carry the names of products and companies.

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

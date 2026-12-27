# Kelva design note: a common model for drivers and every way data moves in and out

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

**Amended by [command-authority.md](command-authority.md) (AIO-780, owner, 2026-12-20).** The three write models, the virtual array and its checked write follow “One priority array for every point”. Corrected on 2026-12-21 (AIO-823): a point with no read back is commanded by nobody.

**Amended on 2026-12-21 (owner, AIO-317).** Modbus reads over TCP are in the first release, at v0.11.1 Energy (first planned for v0.12), with write model “none” until its writes are built ([driver-binding.md](driver-binding.md), “Modbus”).

**Amended on 2026-12-23 (owner, AIO-312, AIO-8).** BACnet and Modbus stay compiled in, on a base they share: the parts of the BACnet driver that are not about BACnet, and the frame gate, move there before Modbus is built (“The shared driver base”). Driver plugins run in a separate locked process with a contract of one step function ([driver-plugins.md](driver-plugins.md)), which replaces the WIT package planned under gap 12.

## Summary and recommendation

Kelva can take on new protocols and new outside systems without changing its core if every value comes in through one intake, every change to equipment goes out through command authority, and every delivery the node pushes goes through one outbox; everything else that leaves is a served read or one of the two cursor exporters ("Data out: one egress model"). The driver contract in the accepted driver binding note (AIO-8) already has the right shape. This note widens it into a model a fourth, fifth and tenth protocol can follow, maps every path data takes in and out of the node, and lists the twelve gaps the map shows.

Status: accepted by the owner on 2026-12-19 (AIO-312), with its three owner questions decided as recommended. Design only; nothing here is built, compiled or measured.

**Amended by [site-link.md](site-link.md) (AIO-51, owner, 2026-12-20).** A copy of a node's data held off site, a cloud store included, is a reader that pulls through the site link by cursor, not a destination of a push outbox. Gap 7 remains for pushing samples to a broker or data platform the site runs. *(Since then: the logging note and the owner made two scoped push exceptions, log destinations with the journal copy and the copy of sealed history files to the archive target that the site names, and gap 7 closed as a reader; see the next amendment and “Data out: one egress model”.)*

**Amended by the sample feed design (AIO-320, owner, 2026-12-21).** Gap 7 closes as a reader, not a push: the owner chose the reader over a third push exception. A sample feed to a broker or data platform, the site's own included, is a separate process, `kelva feed`, a command of the `kelva` tool: it reads the event stream by cursor under a service principal and publishes to the broker. The node adds no push path for samples and never holds a broker's address or credentials. The copy of sealed history files to the archive target that the site names stays the node's push ([histories.md](histories.md)). See “Sample feeds after the first release”.

The recommendation, in nine points:

1. **One intake.** Every value enters the point table as a sample from a network of some driver kind. A new network kind, the API-fed network, lets an outside system (a weather service, an IoT gateway, a protocol with no driver yet) push samples with the same quality, staleness and health as a field point. Today the API has no way to do this.
2. **Core calls plus declared capabilities.** Every driver answers the same core calls: the read half and write half of AIO-8, and a new diagnose half. Anything beyond points (controller alarms, trend logs, schedules, the device clock, device actions, serving) is a typed capability the driver declares. Services ask for a capability, never for a protocol by name.
3. **A manifest for every driver.** Compiled in or a plugin, a driver describes itself: address and settings schemas, capabilities, write model, collection modes, how silence is detected, request costs, how its status maps to quality, diagnostic tools and its simulator. For compiled-in drivers it is generated at build time, so the API catalog, workspace forms, device profiles and CSV import serve a new protocol with no new screens.
4. **Three write models.** Slotted (BACnet priorities, Haystack levels), virtual array (Modbus once its writes are built, KNX, OPC UA, Sparkplug: the node keeps the priority array and the driver writes the resolved value with a checked write), and none (no read back). A point with write model none is never commanded by anyone.
5. **Silence must be detectable.** Every way of collecting declares how a device that stopped talking is told apart from a steady value: a check read, a keep-alive, a death message, or a declared longest silence.
6. **Diagnostics in the contract**, agreed with the integrator toolbox thread: health with closed reason lists, an exchange log, a frame tap, typed tools on the diagnose half, and every request tagged with its cause and principal.
7. **One egress model.** What leaves the node is either pulled from a serving surface (the API, its stream, MCP, later Haystack and more BACnet objects) or pushed: through one durable outbox for events and acts (webhooks, alarm email and web push, OpenADR reports), or by one of two cursor exporters, the log destinations with the journal copy ([logging.md](logging.md)) and the archive copy ([histories.md](histories.md)). A sample feed to an MQTT broker or a data platform is a reader outside the node that publishes what it reads. A write arriving through any serving protocol becomes a claim in command authority, never a device write.
8. **One conformance kit.** Protocol-neutral scenarios run against each driver’s simulator on the node’s clock, with per-protocol goldens for quality mapping and fuzzing of every decoder. It is part of the open developer kit.
9. **Protocol order.** Modbus is the second implementation of the contract: its read half over Modbus TCP is in the first release, at v0.11.1 Energy, because most energy meters speak Modbus (owner, 2026-12-21); a serial line wired to the node, writes and the diagnostic tools follow it. MQTT with Sparkplug B is the first new protocol after the first release, then OPC UA after a licence check. KNX gets its own small codec; LonWorks is reached through gateways.

## Decisions this note respects, and scope

These are settled and are not reopened here.

| Decision | Where | What it means here |
| --- | --- | --- |
| One shape: network, device, point; read half and write half; write half held only by command authority | [Driver binding (AIO-8)](driver-binding.md) | The model widens this contract; it does not replace it |
| Drivers compiled in for v1; the contract designed so sandboxed WebAssembly plugins can follow. The loader has no date and starts on demand after the first release (owner, 2026-12-23) | AIO-8, owner decision 6; [driver-plugins.md](driver-plugins.md) | Every rule here must hold for a plugin too |
| BACnet first, Haystack in the first release, Modbus TCP reads in the first release (owner, 2026-12-21), oBIX dropped | Owner | Modbus is the second implementation. It waits for its stack refresh, and v0.11.1 takes the read half only |
| Samples carry quality (ok, stale, bad, down, disabled, never read) and device flags apart; node receive time, start counter, sequence number | AIO-8 amended, data flow review | Every protocol maps into this one set |
| Three point source kinds in one pt\_ id space: field, published, node-held | AIO-194, AIO-165 | The API-fed network adds a fourth way in, not a fourth kind |
| One HTTP API with a typed operation catalog, SSE stream, signed webhooks for events only; MCP in the node; no in-process app plugins | API and agents (AIO-18) | Diagnostic tools become catalog operations |
| Haystack served read-only on the API listener from v0.17 Integrate (owner, 2026-12-20 and 2026-12-22, AIO-531); node serves a minimal BACnet device in v1 | AIO-18, AIO-8, AIO-531 | Both are serving surfaces in the egress model |
| No listener beyond those the lifecycle note names: HTTPS on the management interface, BACnet/IP on the field interface and, off by default, the SNMP notification listener; nothing outbound required; no telemetry | Node lifecycle (AIO-177) | The node is never an MQTT broker or OPC UA server in v1 |
| One audit journal in a bottom crate, written in the change’s transaction | Data flow review, AIO-79 | Diagnose calls and egress registrations are journaled there |
| Ontology = Brick plus named extension modules; a references module for protocol references | Ontology use review, ontology #38 | A protocol’s address becomes an RDF reference through that module |

In scope: the paths data takes in and out of the node, the common driver contract and manifest, capabilities, collection and write models, the diagnostics seam, egress, conformance, how a new protocol is added, and how the three stacks fit. Out of scope: the tools of the integrator toolbox (its own note), the plugin loader build, and serving protocols in detail.

## Every way data moves in and out

The node has 12 ways in and 13 ways out once the accepted notes are built. Every way in that carries a value already lands in the point table, and every way out that changes equipment already passes command authority. Two paths are missing: outside data that has no device, and pushing samples to another system. The diagram below shows the layers; the two tables list each path.

*Diagram: One intake in, command authority to equipment, one outbox for deliveries out (data paths through the node · the two new parts highlighted)*

Values from devices and outside systems enter through one intake; services read the latest values; every change to equipment passes command authority; every change is journaled, and the journal feeds the outbox. The highlighted boxes are what this note adds.

### Ways in

| Path | What it carries | Enters through | When | State |
| --- | --- | --- | --- | --- |
| BACnet/IP driver | Samples, device facts, controller alarms by polling, trend logs, schedules | Read half to the point service; capabilities to alarms, history, schedules | v0.1 to v0.3; controller alarms v0.5.1; schedules v0.8; trend backfill v0.12 | Designed (AIO-8, AIO-92, AIO-84, AIO-133) |
| BACnet/SC driver | The same, over the site’s SC hub | The same | v0.17 | Designed (AIO-177, AIO-277) |
| Haystack client driver | Samples, server tags as evidence, histories of an existing building management system (BMS) | Read half; history pull | v0.12 | Designed (AIO-193, AIO-149, AIO-134) |
| Modbus driver | Samples from register maps | Read half | v0.11.1, over Modbus TCP, serial devices behind a TCP gateway included | Designed (AIO-8; AIO-317 with AIO-862 to 865) |
| SNMP driver | Samples from OID maps by polling; a notification only brings a poll forward | Read half; the notification listener, UDP 162 on field interfaces, off by default | After the first release, not scheduled | Designed ([snmp-driver.md](snmp-driver.md), AIO-812) |
| Read back after a write | The value the device now holds | Write half returns it as a sample | v0.6 | Designed (AIO-192) |
| Requests to the node’s own BACnet device | Who-Is, reads of its Device object, COV notifications it asked for; later Load Control requests | Minimal device; later the demand resolver | v0.6; Load Control after v1 | Designed (AIO-191, AIO-173) |
| HTTP API | Commands by plan and commit, drafts, operated fields, occupant requests | Application layer; commands become claims | v0.4 to v0.10; occupant requests v0.16 | Designed (AIO-18) |
| MCP | The same operations for agents | The same application layer | v0.11 | Designed (AIO-160) |
| Content | Library data package, device profiles, templates, integrator file packs | Schema-checked data with a digest, through the API | As services land | Designed (AIO-18, AIO-260) |
| Files | History CSV, bulk edit CSV, update file; BMS backup later | API, then the owning service | v0.7.1 to v0.12 | Designed (AIO-128, AIO-255, AIO-273) |
| OpenADR 3 | Demand events, polled from the utility’s server | Demand resolver | After v1 | Designed (AIO-58) |
| Outside data with no device | Weather, utility interval data, prices, occupancy counts, sensors behind an IoT gateway | **None** | Not planned | **Gap 1** |

### Ways out

| Path | What it carries | Leaves through | When | State |
| --- | --- | --- | --- | --- |
| Field writes and device actions | Approved claims and the device actions of the rights register (time sync, reinitialise, communication control, acknowledge, schedule writes, BBMD and foreign-device edits, device backup and restore, router table edits, the node's alarm recipient entry) | Command authority, then the write half | v0.6 writes; v0.7 device actions, with device backup and restore at v0.7.1; field schedule writes with schedules in v0.8 | Designed (AIO-15, AIO-192) |
| HTTP API reads and the SSE stream | Values, events, claims, model, health | Pull | v0.4 | Designed (AIO-18, AIO-140) |
| MCP reads | The same, for agents | Pull | v0.11 | Designed (AIO-160) |
| Webhooks | Events only, never samples; signed, at least once | Push, own queue per endpoint | v0.9 | Designed (AIO-153) |
| Alarm routes | Email, webhook, work item | Push, own outbox per destination | v0.9 | Designed (AIO-98) |
| History export and archive | CSV and Parquet files; sealed files to a path or an S3 bucket | Pull; push to the archive | v0.5; archive v0.12 | Designed (AIO-122, AIO-135) |
| Site model export | Canonical JSON document; generated RDF graph | Pull | v0.6 to v0.11 | Designed (AIO-9, AIO-205) |
| Packages and bundles | Handover package, support bundle, audit export, decommission record, backup bundle | Files; the first four signed by the node signing pair as [certificates-and-keys.md](certificates-and-keys.md) lists (the audit export, from v0.8.1, is unsigned and marked so until v0.11.2); the backup bundle encrypted, not signed | v0.12 | Designed (AIO-261, AIO-275) |
| BACnet serving | Minimal device in v1; Load Control objects and a read-only point mirror later | Field interface | v0.6; later | Designed (AIO-191, AIO-173, AIO-19) |
| Haystack server | Read-only view generated from the site model, on the API listener; a writing server stays later | Pull | v0.17 | Designed (AIO-531; [api-agent-interface.md](api-agent-interface.md)) |
| OpenADR reports | Event reports to the utility | Push, off by default | After v1 | Designed (AIO-58) |
| Logs and node health | The node's log store, with warnings and worse in the system journal; health as published points | Read from the log store by cursor; point table; log destinations push as a scoped exception ([logging.md](logging.md)) | v0.3.1 store; v0.9 destinations | Designed (AIO-1303, AIO-796) |
| Samples to another system | A live feed to an MQTT broker or a data platform | Pull: `kelva feed`, a process outside the node, reads the stream by cursor and publishes; a complete copy reads sealed history files | After the first release | Designed (AIO-320) |

Nothing leaves the node unless a person configured it: no telemetry, and the update check is off by default (AIO-177).

## Gaps found

None of the twelve gaps changes an owner decision. Gaps 1, 2, 4 and 7 are the ones that decide whether a new protocol or outside system costs a crate or a rework.

| # | Gap | Effect today | Fix proposed in this note |
| --- | --- | --- | --- |
| 1 | Outside data with no device has no way in. AIO-8 promised that a protocol not written in Rust reaches the node through the API “as a point source with its own identity”, and AIO-18 has no operation for it | Weather, interval meter data, prices and IoT sensors cannot become points; integrators would fake them as node-held points written by commands | The API-fed network: a network of driver kind `api` owned by a service principal, with devices and points like any other, fed by one catalog operation |
| 2 | Features beyond points are added to the BACnet driver one issue at a time: schedules (AIO-84), controller alarms (AIO-92), trend logs (AIO-133), device actions (AIO-192), Load Control (AIO-173) | A Haystack history pull or an OPC UA alarm source each need new service code | Typed capabilities declared by a driver; services find a capability, never a protocol |
| 3 | Diagnostics are only health counters | The toolbox would reach around the contract or run a second stack on the box | A diagnose half, an exchange log and a frame tap, agreed with the toolbox thread |
| 4 | Nothing describes a driver to the rest of the node. Addresses live in per-protocol typed tables known only to code | Every protocol needs its own import screen, profile reader, CSV columns and API shapes | A driver manifest, generated from Rust types for compiled-in drivers |
| 5 | Status mapping is implicit: BACnet reliability, Haystack curStatus, Modbus exception codes and OPC UA status codes each have to land in one quality set, or in a device flag | Two drivers can call the same situation by different qualities | The manifest carries a mapping table; the conformance kit holds a golden per protocol |
| 6 | Write semantics assume a priority array | KNX group writes and plain MQTT command topics have no read back and no slots | Three write models (slotted, virtual array, none); a point with no read back is never commanded by anyone |
| 7 | No push of samples out. Webhooks carry events only, and four features design their own durable delivery: webhooks, alarm routes, the archive, OpenADR reports | Sending data to a cloud store or broker needs a custom client; four outboxes to build and test | One egress model and one outbox for the node's own deliveries; a sample feed is a reader outside the node (AIO-320) |
| 8 | No rule for writes that arrive through a serving surface. Load Control requests are designed; Haystack pointWrite and writes to a future BACnet mirror are not | A later serving protocol could create a second write path | Every write arriving through a serving surface becomes a claim by that surface’s principal at a named level, or is refused |
| 9 | Silence detection is written for BACnet (the check read). Protocols that only send on change have nothing to poll | A dead MQTT or KNX device would look steady forever | Each collection mode declares its silence rule; the conformance kit tests it |
| 10 | Driver time. The bench runs drivers in lockstep on a simulated clock (AIO-244). rusty-bacnet reads Tokio’s clock, which a test can pause; a plugin has no Tokio | A driver that reads the system clock breaks lockstep runs and replays | Drivers read time only from the node’s clock port; a conformance check |
| 11 | No build issue for Modbus, and the plugin pass named Modbus as the first proof of the contract | The contract is proven by one protocol until v0.11.1 | AIO-317, since 2026-12-22 in v0.11.1 for its read half, waiting for rusty-modbus 0.3.0, which carries #152, #153 and, for the conformance kit, #154 ([driver-binding.md](driver-binding.md), “What Kelva needs from rusty-modbus”) |
| 12 | The contract’s version was left open in AIO-8 | Plugins and the developer kit need a stable target | Contract revision 1 lives in kelva-drivers and changes in place until Kelva 1.0, like every other format (repository rule 10). The step contract of a plugin is published with the loader, after three unlike protocols have passed the kit on it ([driver-plugins.md](driver-plugins.md)) |

## The common driver model

A driver is a protocol brain that the node lends I/O, time and a request budget (AIO-8). The common model adds five things around that: one intake, a third half, capabilities, a manifest, and declared rules for collection, silence and writes. A new protocol fills these in; nothing above the driver layer changes.

### One intake

Every value reaches the latest-value table through one intake in kelva-points, whatever its source. The intake checks kind, declared range and finite values, sets quality, stamps the start counter and a sequence number beside the receive time the sample brings, replaces the latest entry and then puts the change on the sample stream (AIO-8). Field drivers, read backs and API-fed networks all use it. Published and node-held points keep their own writers (AIO-194, AIO-165) but land in the same table with the same sample shape.

### API-fed networks

An outside system that has data but no driver gets a network of driver kind `api`. It closes gap 1 and is also the no-code route for a protocol before it has a driver.

- **Owned by one service principal.** The network row names it. Agents cannot own one. Devices and points are declared by a person or a profile and pass the same import review; the address is the outside system’s own key, checked by the network’s address schema.
- **One catalog operation pushes samples.** A batch of point id or outside key, value, optional source time and optional status. The network’s declared status mapping turns the status into quality and flags; the node stamps receive time as for any sample. Device text arrives in the untrusted envelope.
- **Silence and health.** Each point declares its expected period and goes stale after three missed periods. The network is down when its principal has sent nothing for its heartbeat interval, and every point on it goes down.
- **Bounded.** Batch size and a rate per principal, refused with typed errors when exceeded, as the request budget bounds a field network.
- **Read only in the first release.** An API-fed point has write model “none”, so nothing commands it (below). Commanding an outside system would go out through the outbox with a read back, after the first release.

Typical uses: a weather service bridge, a utility interval data loader, an IoT or LoRaWAN gateway, occupancy counts from a booking system, a script that bridges a protocol nobody has written a driver for.

### The contract: three halves

| Half | Held by | Calls |
| --- | --- | --- |
| Read | The point service | scan, inventory, watch, unwatch, read\_now, health, and each point’s collection state with its reason |
| Write | Command authority only | apply, release, inspect, and the device actions of AIO-15 |
| Diagnose | The API only, under a diagnostics right | Typed tools run as jobs, the exchange log, the frame tap; never a write to a device |

The write half’s rules are unchanged from AIO-8. The diagnose half is new and is described in the next section.

### The shared driver base

BACnet is built, and the parts of it that know nothing of BACnet sit inside its driver. Before a second driver is written they move out, once, so that Modbus does not copy them (owner, 2026-12-23).

| Part | In the BACnet driver today | In the base |
| --- | --- | --- |
| The board | `board.rs`: the watched points, the order of what is heard, silence, replacement, health and the exchange log | The same, for any driver |
| The network task and its supervision | `network.rs`: start, back-off, the end of calls | The same; the driver supplies its longest wait and, on a stack with its own transport, how to connect |
| The polling turn | `network.rs`: rounds, misses and probes, until the stack’s watch hub polls for BACnet in v0.3 | For step functions only, with tests of its own |
| Pacing | The stack paces each request (`bacnet_ops::limits`); the board holds the diagnose share | An interface: the budget, the accounts per cause and the diagnose share. BACnet’s stack stays behind it; for a step function the base paces itself |
| The frame gate | `gate.rs`: looks once more at a write when its frame is handed to the link | One gate per channel, with a rule per protocol that decodes each frame. It lets through what changes nothing on a device, refuses the rest, and lets one request that changes something through per opening, which only an order of command authority makes |

What stays in a driver: its address, its codec, its status mapping, its gate rule and, on a stack with a transport of its own, its `connect`. For a step function the base opens the channel.

- **The move changes nothing that a device sees.** The BACnet driver’s tests, the conformance kit and the write lane’s tests pass before and after, with no expectation edited. The gate still asks its last question at the moment the frame is handed to the link, and “not sent” still means that nothing went out.
- **A driver cannot pass the gate by.** Where a driver has a `connect`, the base calls it, puts the result behind the gate and hands the driver only that. What wraps a stack’s own transport stays with the driver. A source check allows a stack’s transport constructor at one named place per driver and refuses `std::net`, `tokio::net` and `socket2` everywhere else in a driver module.
- **Pacing comes before the gate, and nothing waits between the gate and the link.** Only the BACnet stack knows each request that it sends, so its limits stay where they are. A second limiter would pace twice, and one at the gate would hold a frame after the stack’s timer has started.
- **A driver that closes its connection has not failed.** No point goes down for it and the back-off does not grow. Only a refused or lost connection counts for the back-off, whose longest wait the driver sets (60 seconds for BACnet, 5 minutes for Modbus). Today’s network task treats every end of a link as a failure.
- **On a stream, one `send` is one whole frame.** A frame with octets missing or left over is refused, and nothing is joined across sends.
- **No runtime type in the contract.** `contract/halves.rs` and `contract/updates.rs` use Tokio’s one-shot channel, join handle and notifier today. They move behind types of our own, so that the contract can be written down later without them.
- **BACnet runs on the base’s network task (start, back-off, end of calls) and board.** From v0.3 the stack’s watch hub does its polling (AIO-585), so it reports what it heard instead of reading rounds.
- **A new driver is a step function** (design lead, 2026-12-23). Modbus is the first: `step(now, event) -> actions`, the shape sketched in [driver-plugins.md](driver-plugins.md), called in the node by the base. It is tested with no network and no waiting. The frame gate’s issue (AIO-1103) settles the events and actions before the Modbus driver starts.
- **A stream with an unanswered write is aborted** (design lead, 2026-12-23). The base turns the abort on before it hands a write to the link, and off when the device’s answer has come, so that the operating system does not deliver the write after the node has given the connection up. That takes back only what has not left the node: the write stays unconfirmed until the second look ([command-authority.md](command-authority.md)). Every other close is an ordinary one ([driver-binding.md](driver-binding.md), “Modbus”). This holds for channels that the base opens. A BACnet/SC connection belongs to its stack’s transport and needs it from there (AIO-277).

The work comes after the BACnet driver collects many devices on one network (AIO-585) and has its write lane (AIO-192), and before the Modbus driver crate (AIO-863).

### Capabilities

A capability is a typed extension a driver declares; each names the half that holds it. A service asks the registry which networks offer a capability and never branches on a protocol name.

| Capability | Calls | Used by | Half | BACnet | Haystack | Later |
| --- | --- | --- | --- | --- | --- | --- |
| alarms.mirror | Active events, a sweep; acknowledge through the write half | kelva-alarms | Read; write for acknowledge | GetEventInformation (AIO-92) | None standard | OPC UA alarms and conditions |
| history.backfill | List logs, read a range by cursor | kelva-history | Read | Trend Log read (AIO-133) | hisRead stream (AIO-134) | OPC UA HistoryRead |
| schedules.read, schedules.write | Read a schedule whole; write through a claim | kelva-schedules | Read; write | Schedule and Calendar objects (AIO-84) | None standard | None |
| clock.read, clock.sync | Device time beside node time; set it | Diagnostics, schedules | Read; write | Local\_Time, TimeSynchronization | None | KNX time telegrams |
| device.reinitialize | Restart a device | Command authority | Write | ReinitializeDevice | None | OPC UA methods |
| serve | Expose chosen node points in the protocol | The egress service | Its own serving surface | Minimal device; Load Control later | Read-only server later | OPC UA server; MQTT publish is `kelva feed`, outside the node (AIO-320) |

A capability’s calls and types are part of the contract revision. A driver that declares one passes that capability’s conformance scenarios.

### The driver manifest

Every driver describes itself in one manifest. A compiled-in driver’s manifest is generated at build time from its Rust types and checked by the gate; a plugin carries the same shape as a file. The rest of the node reads the manifest, so a new protocol needs no new screen, import code or API shape.

| Field | What it holds | Who reads it |
| --- | --- | --- |
| Identity | Name, version, protocol, contract revision, publisher | Registry, workspace, support bundle |
| Transports | Datagram, stream, serial or HTTP channels it needs | The node, to lend channels (and the plugin sandbox) |
| Address schema | The point address as a JSON Schema, generated from the same Rust type as the typed address table | Workspace forms, profiles, CSV import, API, the binder’s evidence |
| Settings schema | Network, device and point settings with defaults | Workspace forms, configuration checks |
| Discovery | The scan scopes it supports and what each sends | Import review, the rules for a site with a BMS |
| Collection modes | Poll, subscribe with lease, unsolicited, each with its silence rule | Point service, health |
| Write model | Slotted, virtual array, or none; the slot or level set | Command authority, level table |
| Status mapping | Protocol status to quality and device flags | Intake; conformance goldens |
| Units | Whether the protocol names a unit, and in which code list. The mapping to the closed unit list is the unit register’s, not the driver’s (AIO-671) | Import, binding checks |
| Request costs | Request kinds, their weight, outstanding requests per device | Budgets, the enable-time plan check |
| Capabilities | As above | Services |
| Diagnostic tools | Each tool’s inputs, what it sends, its class and cost | API catalog, MCP, workspace |
| Simulator and conformance | The simulator it ships and its last conformance result | Gate, acceptance |

The typed address tables of AIO-8 stay for the drivers that this project writes; their schema is generated from the same type, so the table and the manifest cannot disagree. Contributed drivers and plugins use the checked-document table of AIO-8. In the site model export, each address becomes a protocol reference through the ontology’s references module (Brick already has `ref:BACnetReference`); the graph never sits on the value path.

### Planned devices and points

An integrator usually has the points list before the devices are on the network. Import therefore accepts a plan as well as a scan, and the two meet in one match step owned by kelva-drivers (closing gap G6 of the integrator walk-through).

- **Plan sources are declared in the manifest.** Every driver accepts a CSV whose columns come from its address schema. A driver may add its protocol’s own engineering format: BACnet EDE files (the BACnet Interest Group Europe exchange format, with its state text and unit text files), a Modbus register map, later a KNX ETS project export. rusty-bacnet has no EDE reader today; the node reads it as untrusted input with bounded size, refusing a row with a typed reason and keeping the rest.
- **A plan creates points in the state planned** (AIO-315, v0.7.1). Each is a row of the point table that is not enabled and has a field that says that no scan has found it yet; the publish that accepts its match takes that field away ([driver-binding.md](driver-binding.md), “What a point is”). Planned points get their pt\_ id at plan import, as scanned points do at scan import (AIO-8 amended), so equipment, bindings, alarm rules and checkout lists can be drafted against them. A planned point causes no traffic.
- **The match step runs after a scan** of a device the plan names. BACnet matches on device instance and object type and instance first, then on object name; Modbus on unit id and register address; other drivers declare their keys in the manifest. A match keeps the planned point id and fills in the device facts.
- **Every difference is a proposal a person reviews**: planned but not found, found but not planned, a name, kind or unit that differs from the plan, a device instance moved. Nothing is renamed or re-typed silently. An agent may prepare the review; a person accepts it.
- **Enable is unchanged.** A matched point is enabled like any imported point, and it is commanded only after command authority’s own gates.

### Collection modes and silence

Every collection mode states how a device that stopped talking is told apart from a steady value. A point is enabled only with a silence rule (gap 9).

| Mode | Protocols | Silence rule |
| --- | --- | --- |
| Poll | BACnet ReadProperty(Multiple), Modbus, Haystack watch poll, OPC UA Read, SNMP GET and GETBULK | Stale after three missed refreshes |
| Subscribe with a lease | BACnet COV, Haystack watch lease, OPC UA monitored items | A check read on the slow cycle (BACnet), the subscription keep-alive (OPC UA), a failed lease renewal |
| Unsolicited | MQTT, KNX group telegrams | A death message where the protocol has one (Sparkplug NDEATH and DDEATH, an MQTT last will); else a declared longest silence, then a read request where the protocol allows one (KNX GroupValue\_Read) |
| Pushed by an outside system | API-fed networks | Declared expected period per point; heartbeat per network |

### Write models

| Model | Protocols | Apply | Release | Inspect |
| --- | --- | --- | --- | --- |
| Slotted | BACnet priority array, Haystack write levels | Write at the claim’s slot | Write null only if the slot still holds the node’s value | Read every slot |
| Virtual array | Modbus registers and coils (after v0.12), BACnet properties with no priority array, OPC UA variables, KNX group objects that can be read, MQTT points with a state topic, Sparkplug metrics echoed after a command | Write the value the node’s virtual array resolved to, only if the device holds one of the node’s values, then read back | The same: the next slot or the relinquish default is the new resolved value | Read the value; command authority adds its virtual array |
| None | API-fed points, KNX objects that cannot be read, MQTT command topics with no state topic, every SNMP object, every Modbus point until its writes are built | Not offered | Not offered | Not offered |

Command authority already requires an on-site test write with a read back before automation or an agent commands a point (AIO-15). A point with write model “none” cannot pass it, and no one may command it. Single-value devices cannot tell the node’s value from another writer’s identical value; the check before a write is best effort and the inspect call says so. Modbus declares “none” in v0.11.1 although its registers can be read back: the read half ships first, and no write half exists until the change that adds it. Every slotted and virtual array point is shown to the rest of the node as one sixteen-slot priority array with a relinquish default; a point with write model “none” has none (command authority, “One priority array for every point”; AIO-780, owner, 2026-12-20).

### Requests, budgets and time

- **Every request carries its cause and principal**: collection, command authority, or diagnose with the person or agent behind it. Each cause has its own account in the network’s budget. The diagnose share of a network’s rate is capped, a quarter as a starting guess to measure. The cap, the tool classes’ defaults at a site with a BMS and every pacing value are site settings with these as defaults, changeable at run time by an integrator.
- **The node owns the budget**; the driver declares request costs. For a protocol that answers one request at a time, Modbus first, the cost is wire time and the budget is the endpoint’s time ([driver-binding.md](driver-binding.md), “Modbus”); the percentages below apply to that share. A plan that does not fit is refused with the numbers at the publish that would enable it (AIO-8). The check runs on every publish that changes what a network collects (owner decision of 2026-12-21, AIO-869): the publish plan shows each changed network's request rate now and after the change against its budget, by cause; from 85 % of the budget it warns; above 100 % the publish is refused with a typed error that names the points and poll classes that take it over and what would bring it back under. No role overrides the refusal: the way through is to change the plan or the budget. The overload rule that stretches the slow class stays for load the plan could not foresee, such as a slow device, and is never the way a known over-budget plan runs, with one exception: a network that is above its budget when the node starts, because a cost changed with a new version, is collected all the same, reads degraded, and has to be brought under with the next publish that changes it (AIO-1313).
- **Drivers read time only from the node’s clock port** (AIO-244). For the BACnet driver this is already true through Tokio’s clock, which the bench can pause; for a step function it is the time that comes with each event. The conformance kit runs every driver on a paused clock (gap 10).

## Diagnostics in the contract

The integrator toolbox runs inside the node through the driver contract, agreed with the toolbox thread on 2026-12-19. The node owns UDP 47808 on the field interface, so a second BACnet stack on the box would fail to bind or lose replies, and would bypass the request limits that keep a site with a BMS safe. rusty-bacnet’s CLI, terminal UI and MCP server stay laptop tools; the node exports a tool profile for the site and accepts a laptop’s capture for viewing. The tools themselves, their phasing and the stack asks they need are in the \[integrator troubleshooting toolbox note\](troubleshooting-toolbox.md), whose section “The seam with the common driver model” lists the same nine parts. The hooks (cause, accounts, exchange log, collection state) go into the contract from the thin slice, AIO-68, because adding them to every request later means touching every call site.

| Part | What the driver provides | Default |
| --- | --- | --- |
| Health with reasons | Status and counters per network, device and point, and each point’s collection state with a reason from a closed, protocol-neutral list: refused, poll only, no answer, table full, lease lapsed, no route, moved, replaced, lease lost, always polled. The state carries the id of the point’s last exchange record | Always on |
| Passive evidence | Arrival log of I-Am and similar announcements with who put them on the link, duplicate device instances, the node’s own foreign-device registration, routers and networks heard | Always on, sends nothing |
| Exchange log | One structured record per request and answer: time, device, service or function, size, round trip, outcome, a closed per-protocol error code, the transaction id (invoke id, Modbus transaction id), the cause and principal, and the frame number while a capture runs. A bounded ring per network, in memory | Always on |
| Frame tap | Raw frames in and out of one network, decoded by the protocol’s own decoder (bacnet-ops-core, run in the browser as WebAssembly, so the node serves only octets), exported as pcap where the medium allows | Off; started by a person with the diagnostics right, bounded in time and size |
| Typed tools | Each tool declared by the driver with its inputs, what it sends, its cost and its class | Run on the diagnose half |

Tool classes, each stating whether it runs at a site with a BMS by default:

| Class | Sends | Example | Default at a site with a BMS |
| --- | --- | --- | --- |
| Passive | Nothing | Read the arrival log, decode a capture | Yes |
| Probe | Unicast reads to one device | Read any property, read the device clock beside node time, Modbus register probe, Haystack about | Yes |
| Survey | Broadcasts or many devices | Who-Is in a range, BBMD table survey, router map | Only by explicit choice, at most once a minute per network |
| Device management | Changes a device | None in the first release | No |

Rules that hold for every protocol:

- **Never a write.** No tool writes a device. Commands stay with command authority, and device actions with its device action entry.
- **Paced and accounted.** Every tool request is charged to the diagnose account of its network’s budget, under the person or agent who started it, and is journaled.
- **Long tools are jobs** with progress, cancel and time and size bounds: surveys and captures.
- **Redaction in the driver.** Credentials, such as Haystack sign-in exchanges, never reach a capture, a log or a support bundle.
- **One declaration, two forms.** A compiled-in driver declares its tools in Rust, and the build generates a typed operation for each in the API catalog, so routes, MCP tools and the TypeScript client stay checked by the gate. A plugin later carries the same declaration in its manifest and its tools appear under one generic operation family.
- **Agents use the same tools** under their grants and autonomy level, never device management.

## Data out: one egress model

Everything that leaves the node, other than a field write, is a serving surface that others pull from, a delivery the node pushes through one outbox, or one of the two cursor exporters the site link's rule allows (below). Both select what they carry with the same filter language (AIO-9) and act under a service identity with grants.

### Serving surfaces (pull)

The API and its stream, MCP, the minimal BACnet device, and later the Haystack server, BACnet Load Control objects and a read-only BACnet mirror. Each one:

- **Exposes an exposure list**, not the whole site: a filter over points resolved against the published site revision, as the stream already does (AIO-18). For the read-only Haystack view the caller's grant is the exposure list: rows it may not read are never served (AIO-531).
- **Answers from the latest-value table**, never by asking a driver, so serving never adds field traffic.
- **Turns any write it receives into a claim** by its own service principal at a named level, through plan and commit, or refuses it (gap 8). Load Control requests already work this way through the demand resolver (AIO-58). A Haystack pointWrite or a write to a mirrored BACnet object would follow the same rule if they are ever offered.
- **Opens no listener the lifecycle note did not allow**: HTTPS on the management interface, BACnet/IP on the field interface (AIO-177) and, once the SNMP driver ships and only where the node settings file turns it on, the SNMP notification listener on field interfaces (owner, 2026-12-21). An MQTT broker or an OPC UA server inside the node would each need an owner decision.

### Deliveries (push)

Webhooks, alarm email and web push, and OpenADR reports: events and acts. Sample feeds are not deliveries: they read the node (below). One outbox serves them all:

| Property | Rule |
| --- | --- |
| Durable | Each destination has a cursor and a queue in SQLite; a node restart resumes where it stopped |
| At least once | Each delivery has a stable id so the receiver can drop duplicates |
| Bounded | A cap per destination; when full, the oldest undelivered entries are marked as a gap and the destination’s health turns degraded, with an alarm |
| Signed | Webhooks per endpoint secret (AIO-18); files as [certificates-and-keys.md](certificates-and-keys.md), “What the node signing pair signs”, lists |
| Visible | Failures listed per destination; delivery health as published points |
| Registered by a person | An administrator action, journaled; field-network addresses refused (AIO-18) |

### Cursor exporters (the two push exceptions)

Two copies off the node push without the outbox, each from a cursor of its own, because what they carry is a stream of records or of immutable files rather than events: a gap there is not "the oldest entries marked", and their budgets differ.

- **Log destinations and the journal copy** read the log store and the journal by cursors kept in the log store directory, never in the node store, with their own budget, retry and gap rules ([logging.md](logging.md), "Delivery").
- **The archive copy** copies sealed history files and scheduled bundles to the archive target that the site names, its own or one that somebody else runs for it, each read back and verified by digest after the copy. The history manifest records which sealed files are archived, and `bundles/index.json` which bundles are. A bundle is removed from the box after its copy is verified, or earlier only when the bundle retention cap forces it, with a node alarm ([configuration-identity.md](configuration-identity.md), "Where bundles go"). A failed copy is retried, never marked as a gap ([histories.md](histories.md), [configuration-identity.md](configuration-identity.md)).

Both go through the egress guard and are rows of the exposure statement. Nothing else pushes off the node.

### Sample feeds after the first release

A sample feed sends live values to a system the site or the owner runs: an MQTT broker, as Sparkplug B or as plain topics, or a data platform. It is a reader, not a delivery (AIO-320, keeping the site link's pull rule, [site-link.md](site-link.md), “Data out”):

- **A process outside the node.** `kelva feed` is a command of the `kelva` tool, an API client like the stdio bridge. It runs beside the node or on another machine, signs in as a service principal holding the Read right under a grant whose points are its exposure list (no new right), reads the event stream with a filter, and publishes what it reads. The node opens no connection to the broker and holds none of its secrets; the feed holds them.
- **Resumes by cursor.** The feed states its cursor on each read. After a broker or link outage it resumes from that cursor; when the cursor has fallen past retention it starts again from a snapshot and publishes a gap marker (a Sparkplug rebirth, or a gap message on plain topics) before any later value. A value goes out with its quality, unit and sample time, never alone.
- **Live, not complete.** The stream is coalesced, so a feed carries the latest values, not every sample. A complete copy reads the sealed history files by manifest cursor, or takes the site's archive target.
- **Seen by the node.** An Administrator registers a feed as a paired reader, as [site-link.md](site-link.md) registers an off-site copy, whichever road it reads over, so the node keeps its lag point and raises the lag alarm. A feed that stops reading shows as lag; the node cannot see the broker itself.
- **The node's silence is published.** The MQTT last will covers the feed dying. When the node dies or its stream stalls while the feed and the broker stay up, the feed sees no event and no stream heartbeat (every 15 seconds, [api-agent-interface.md](api-agent-interface.md)): after three missed heartbeats it publishes death, a Sparkplug NDEATH, or a stale message on every plain topic it carries, so no consumer reads the last value as current (point 5, silence must be detectable). When the stream resumes it rebirths with a gap marker before any later value.
- **Where the code lives.** `kelva-cli` depends on `kelva-base` only, so the feed does not use the MQTT driver's encoders in `kelva-drivers`. It has encoders of its own for the two payload shapes, and the conformance kit holds golden payloads that both the driver's and the feed's encoders must produce byte for byte, so the two never drift. The feed and its MQTT client sit behind a `feed` cargo feature of `kelva-cli` that is off by default, so the `kelva` tool every operator installs carries no MQTT client; the release ships a second build with it on.
- **Who runs it.** The site runs the feed. The release ships an example systemd unit that runs it as its own user, and nothing installs or updates it: it is not the node's part, and the updater, which installs the node and the assistant, leaves it alone. Its broker credentials live in a file readable only by that user, outside the node's key register; the node never sees them and the support bundle, which collects only the node's own files, never includes them.
- **Nothing comes back in.** A feed subscribes to no command topic. Values from MQTT reach the node only through the MQTT driver's intake, and changes to equipment only through command authority.

Nothing here is needed for the first release. The feed follows the MQTT driver, the first new protocol after it, and produces the same two payload shapes, held equal by the conformance kit's goldens.

## Conformance kit

The acceptance suite of AIO-8 becomes a kit in kelva-drivers that any driver, built in or plugin, runs against its own simulator on a paused clock. A driver is accepted when it passes the scenarios for its core halves and for each capability it declares. The kit, the simulator harness and a template driver are the open developer kit.

### Parts

| Part | What it is |
| --- | --- |
| Device double contract | What every simulator must let a test do: answer, go silent, restart, be replaced by another device at the same address, move, answer slowly, return a wrong type, return out of range, refuse a subscription, report a full subscription table, apply a write and then time out, hold another writer’s value |
| Protocol-neutral scenarios | Written once against the contract, run for every driver: the list below |
| Per-protocol goldens | Status mapping (each protocol status to quality and flags) and address round trips through the schema, compared byte for byte. Unit codes are held with the unit register |
| Decoder fuzzing | Every decoder the driver uses is fuzzed for hostile input: bounded memory and time, typed refusals, no panic (repository rule 2). The stacks own their own fuzzing; the kit checks the driver’s adapter layer |
| Recorded exchanges | Captures from real sites, with addresses and names replaced, replayed as regression tests. The toolbox’s exported captures feed this |
| Lockstep run | The same scenarios on the bench’s in-memory segment, so two runs give the same trace (AIO-212) |

### Scenarios every driver passes

1. A device that stops answering is reported, and its points go stale and then down within their silence rule, never left looking fresh.
2. A value of the wrong type, out of the declared range, or not a finite number is marked bad and never handed on as a value.
3. A scan sends nothing outside its stated scope.
4. The request budget holds under a full collection plan, and the diagnose share stays under its cap while a survey runs.
5. A driver or device restart loses no claim and invents no value; every point is never read, or down, until a fresh sample arrives.
6. A replaced device’s points go down, no write goes to it, and its bindings and automation writes are suspended until a person confirms it. When the known device is back, its bindings act again by themselves and automation writes still wait for a person.
7. A write that times out is not sent again; the driver reads to find the outcome.
8. A release leaves a value the driver did not write untouched.
9. A point with write model “none” offers no write call.
10. Every request carries its cause and principal; no credential appears in a log, exchange record or capture.
11. The driver reads time only from the clock port: the same scenario on a paused clock gives the same trace twice.
12. Each declared capability passes its own scenarios, for example a history backfill that resumes from its cursor after a restart without duplicates.

A behaviour that a protocol does not have makes a scenario “not applicable”, with the reason; that is not a pass that nobody looked at. Each scenario comes with a driver that is broken on purpose and must fail it. The part of scenario 4 about surveys joins with the first survey (AIO-307).

The kit records the result in the manifest’s conformance field, for one revision of the contract. The gate writes and compares it; nobody writes “passed” by hand (design lead, 2026-12-27, AIO-668). The registry lists a capability only when the driver registered a handle for it and has that result (AIO-673). A plugin is installed only with a passing result for the node’s contract revision.

## How a new protocol slots in

A new protocol is a crate that fills in the model; nothing above kelva-drivers changes. Before writing one, check the two cheaper routes: a gateway already on site that speaks BACnet or Modbus, or an API-fed network when the data comes from another system.

1. **Choose the route.** Gateway, API-fed network, compiled-in driver, or (once the loader exists) plugin.
2. **Choose the stack.** Rust, a licence `cargo deny` accepts under the node’s policy (Kelva rule 12), an I/O-free core where one exists.
3. **Write the address and settings types.** The manifest’s schemas are generated from them.
4. **Declare the rules**: status mapping and the code list of its units, collection modes with their silence rules, the write model, request costs, discovery scopes.
5. **Write the simulator** against the device double contract.
6. **Pass the conformance kit**, then declare capabilities and diagnostic tools and pass their scenarios.
7. **Add device profiles** for common devices, and ask the ontology for a reference term if the protocol needs one.

### Fit of the candidates

Stacks as read on crates.io on 2026-12-19; nothing was compiled or tried.

| Protocol | Network / device / point | Collection and silence | Write model | Discovery | Rust stack | Route |
| --- | --- | --- | --- | --- | --- | --- |
| Modbus TCP and RTU | Gateway or serial line / unit id / register map entry | Poll; three missed refreshes | None in v0.11.1; virtual array when writes arrive | Probe a range of unit ids; register map in a profile | rusty-modbus 0.3.0 or later (own): its codec, client core and registers crates, not its Tokio client | Compiled in, second implementation: TCP reads in v0.11.1 (owner, 2026-12-21 and 2026-12-22); a serial line on the node and writes later |
| MQTT with Sparkplug B | Broker connection / edge node and device / metric | Unsolicited; death certificates, and a rebirth request after a gap | Virtual array where the device echoes the metric after a command; else none | Birth messages list metrics and types | rumqttc-v4-next (MQTT 3.1.1) or rumqttc-next (MQTT 5) 0.35.0 (Apache-2.0), chosen again when the driver is scheduled: what rumqttc 0.25.1 brings has five open advisories; for the payloads a codec of our own, since sparkplug-rs is EPL-2.0 | Compiled in, first new protocol after the first release |
| MQTT with plain topics | Broker connection / topic prefix / topic and a JSON path | Unsolicited; last will, else declared longest silence | Virtual array where a state topic is declared; else none | None; profile required | The same MQTT client | Same driver, profile-driven |
| OPC UA | Endpoint session / server / node id | Monitored items with keep-alive; poll fallback | Virtual array | Browse | async-opcua 0.20.0, MPL-2.0 (file-level copyleft: needs a `cargo deny` decision) | After a licence decision |
| KNX IP | Tunnel or router / individual address / group address and datapoint type | Unsolicited group telegrams; a read request where the object can be read | Virtual array if readable, else none | None on the bus; an ETS project export as the profile source | knxkit 0.1.3 is EPL-2.0 or GPL-3.0, so not usable; the frame codec is small enough to write | Own codec, later |
| SNMP v2c and v3 | SNMP network / agent address / OID, or a table column at an index | Poll; three missed refreshes. Notifications only as a hint to poll now, through a listener that is off by default | None: never SET | A scoped probe of stated addresses, of the Survey class; profile required | async-snmp 0.19.1 (MIT OR Apache-2.0) | Compiled in, read only, after Modbus (owner, 2026-12-20; [snmp-driver.md](snmp-driver.md)) |
| LonWorks | Through a gateway that serves BACnet, Modbus or OPC UA | As that protocol | As that protocol | As that protocol | No Rust stack searched for | Gateways only |
| LoRaWAN, EnOcean, cloud IoT | Through the network server or gateway’s MQTT or HTTP output | API-fed or MQTT | None | Profile | None needed | API-fed network or the MQTT driver |

MQTT is recommended first because it is the usual output of IoT gateways and LoRaWAN network servers, Sparkplug B gives discovery and death messages the model needs, and its client library is small and permissively licensed. The owner chose this order on 2026-12-19 (question 2).

## How the three stacks fit

rusty-bacnet already fits nearly every part of the model; rusty-haystack fits better than AIO-8 assumed; rusty-modbus has on `dev` what a driver that reads needs, and 0.3.0 is planned to release it. Read in code on 2026-12-19: rusty-bacnet f7b6df9, rusty-haystack bda6630 (0.10.1); on 2026-12-23: rusty-modbus `dev` 28d8ce3.

| Part of the model | rusty-bacnet | rusty-haystack | rusty-modbus |
| --- | --- | --- | --- |
| Discovery | Who-Is by scope, router discovery, Device::inventory | Filter read, nav | CLI discover only; no library discovery |
| Collection | Watch hub: COV with poll fallback; each sample says how it came (notification or poll) and a reader sees how many it dropped | watchSub, watchPoll, watchUnsub; WebSocket watch push | Client core for one or more requests in flight; grouping of points into requests (#152, on `dev`) |
| Silence | Check read in the watch hub, merged on its dev (RB-3124) | Lease renewal is the caller’s job | Poll only |
| Write model and inspect | Slotted: write, relinquish, priority\_array; value source asked for (RB-3123) | Slotted: point\_write; reading the write array takes the raw `call` | Virtual array: function codes typed; the check before a write is the node’s |
| Status mapping | Status flags and reliability in the inventory record | Passes `curStatus` through as a tag; the mapping is the driver’s | Exception codes typed |
| Diagnostics | bacnet-ops-core decodes B/IP, B/IPv6, SC and MS/TP frames into a field tree with octet ranges, and builds for WebAssembly; BBMD survey and SC report exist; per-caller accounts in the request limits | haystack-mcp and haystack-cli exist; no frame decoder needed over HTTP | rusty-modbus-cli has a shell and dashboard; codec decodes every public function code |
| Exchange records | One record for each request as it ends, through a sink that the host sets, merged on its dev (RB-3136); at the commit first read there was none | The op-level Transport trait is a natural hook | The client core reports each attempt with its transaction id, its times and its result |
| Host-supplied I/O | Codecs and several cores already free of I/O; client core in progress (RB-2995) | `Transport` trait at the op level and `HaystackClient::from_transport` exist today, but sign-in, encoding and status handling sit behind the built-in HTTP client; a seam at the HTTP level is asked for ([driver-binding.md](driver-binding.md)) | Codec, client core (#153, on `dev`), server core and registers are no\_std and sans-IO |
| Clock | Reads Tokio’s clock through one module; a test can pause it | Not checked | The cores read no clock: the host passes the time |
| Simulator | In-repo server and MS/TP simulator | rusty-haystack-server could play a server; it depends on the app crate | rusty-modbus-sim with device profiles, one unit each; several units are in the server crate; the fault controls (#154) are in progress |
| Licence and toolchain | MIT; 1.99.0 | MIT; 1.99.1 | MIT OR Apache-2.0; 1.100 |

The engine pins Rust 1.97.1 and wasmtime 51.0.2 needs 1.97.0, so the node’s toolchain floor (AIO-22) is the highest of the set, 1.99.1 today, and at least 1.100 once rusty-modbus is taken in (AIO-862). The dual licence move (AIO-60) is unchanged by this note.

New asks of the stacks, to file only on the owner’s word (owner question 4):

- **Request outcome hooks** in rusty-bacnet, and an operation hook in rusty-haystack, are already in the toolbox note’s stack asks; they are not asked twice. The one in rusty-modbus is dropped, because its client core reports each attempt (owner, 2026-12-23, AIO-317; question 3 below).
- **rusty-modbus:** device-double controls in rusty-modbus-sim (go silent, answer slowly, restart, return an exception, swap word order) for the conformance kit. An input to the refresh, like #152 and #153. Since 2026-12-23 every need of rusty-modbus stands in one list ([driver-binding.md](driver-binding.md), “What Kelva needs from rusty-modbus”).
- **rusty-haystack:** a curStatus to quality table in the client’s documentation, and a test that the client reads a point’s write array. Sent to the stack’s design lead on 2026-12-23 with the other asks ([driver-binding.md](driver-binding.md)).

## Owner decisions

Three questions go to the owner as decision cards, one at a time, each with a recommendation. Everything else in this note follows from decisions already made: the diagnose half is how the owner’s ask to expose rusty-bacnet’s tooling inside Kelva is met, and the write and silence rules follow from command authority’s test write.

| # | Question | Recommendation | Status |
| --- | --- | --- | --- |
| 1 | Do API-fed networks, outside data pushed in as points, come in the first release? | Yes, read only, at v0.10: weather and interval meter data feed demand and fault work, and it is the route for any protocol without a driver | Decided 2026-12-19, as recommended |
| 2 | Which protocol follows the first release? | Modbus as the second implementation once its stack refresh lands, then MQTT with Sparkplug B as the first new protocol, OPC UA after a licence decision, KNX later on its own codec, LonWorks through gateways only | Decided 2026-12-19, as recommended. Changed 2026-12-21: Modbus reads over TCP move into the first release; the rest of the order stands |
| 3 | File the new stack asks now? | Yes: one rusty-modbus issue (simulator device-double controls) and the two Haystack items as a comment on AIO-60; the observer hooks are asked through the toolbox note | Decided 2026-12-19, as recommended: [rusty-modbus #154](https://github.com/jscott3201/rusty-modbus/issues/154) filed; Haystack items go on AIO-60. Changed 2026-12-23 (owner, AIO-317): the hook of rusty-modbus is dropped, because its client core reports each attempt. The others stand |

## Proposed Linear changes

These lines were proposed to the design lead; rows marked with a question wait for that answer.

| Change | Project, milestone | Gaps |
| --- | --- | --- |
| Comment on AIO-68: write the trait as contract revision 1 with three halves, a manifest generated from types, and time from the clock port | Kelva drivers, v0.1 | 4, 10, 12 |
| New: conformance kit (device double contract, the twelve scenarios, status and unit goldens, paused-clock runs) with the BACnet simulator of AIO-74 | Kelva drivers, v0.3.1 | 5, 9, 10 |
| New: driver manifest and capability registry; workspace and import read schemas from it | Kelva drivers, v0.3 (manifest), v0.3.1 (registry) | 2, 4 |
| Diagnostics seam part 1 (collection state reasons, exchange log, passive evidence, request cause and accounts): taken from the toolbox note’s Linear lines, hooks on AIO-68 from v0.1; not repeated here | Kelva drivers, v0.3 (state reasons, request cause and accounts), v0.3.1 (exchange log, passive evidence) | 3 |
| Diagnostics seam part 2 (frame tap, tool declarations generating catalog operations, jobs): taken from the toolbox note’s Linear lines; not repeated here | Kelva drivers, v0.7 | 3 |
| Comments on AIO-84, AIO-92, AIO-133, AIO-134, AIO-192 and AIO-173: build as declared capabilities | As they are | 2 |
| New: one outbox for push deliveries, before AIO-153 and AIO-98; comments on AIO-153, AIO-98, AIO-135 | Site services, v0.9 | 7 |
| Comments on AIO-156 and AIO-173: a write through a serving surface is a claim by its principal, or refused | As they are | 8 |
| Comments on AIO-189 and AIO-179: silence rules per collection mode; status mapping tables | As they are | 5, 9 |
| New (question 1, decided): API-fed networks, read only, and the catalog operation that feeds them | Kelva drivers and API and agents, v0.10 | 1 |
| New: Modbus driver as the contract’s second implementation, blocked by rusty-modbus #152, #153 and #154 | Kelva drivers, no milestone; the read half v0.11.1 since 2026-12-22 | 11 |
| New (question 2, decided): MQTT Sparkplug B driver; sample feeds (since AIO-320, a reader outside the node); OPC UA licence decision | Kelva drivers, no milestone | 7 |

One more line comes from the planned points section: a new issue for plan import (CSV from the address schema, BACnet EDE) and the match step, in Kelva drivers at v0.6, with a comment on AIO-188 that the planned state and plan sources belong to the import flow.

## Sources, and what was not checked

Design only; nothing was compiled, run or measured. Read on 2026-12-19:

- The accepted notes: [driver binding](driver-binding.md) in full, the data flow review in full, and the API and agents note (AIO-18) by section (seams, stream, webhooks, Haystack). Project notes for alarms, histories, demand response, BMS coexistence, commissioning, node lifecycle, site model and ontology use.
- Linear: the Kelva drivers project’s issues and AIO-68 and AIO-84 in full.
- Code: rusty-bacnet f7b6df9 (bacnet-ops, bacnet-ops-core, bacnet-tool, bacnet-mcp, bacnet-cli, bacnet-client, bacnet-transport module headers and types), rusty-modbus 70c8e50 (crate headers, simulator, CLI) and, on 2026-12-23, 28d8ce3 (client core, registers, server core), rusty-haystack bda6630 (client operations and Transport trait), kelva d72aaa5 (kelva-drivers placeholder, simulation bench note).
- crates.io, 2026-12-19: rumqttc 0.25.1 (Apache-2.0), async-opcua 0.20.0 (MPL-2.0), knxkit 0.1.3 (EPL-2.0 or GPL-3.0), sparkplug-rs 0.5.1, wasmtime and wasmtime-wasi 51.0.2 (wasmtime-wasi offers p2 and p3 interfaces; MSRV 1.97.0). On 2026-12-23, with `cargo deny`: rumqttc 0.25.1 (RUSTSEC-2026-0049, -0098, -0099, -0104 and -0382), rumqttc-next and rumqttc-v4-next 0.35.0 (no advisory), sparkplug-rs (EPL-2.0).
- The integrator toolbox thread, for the diagnostics seam.

Not checked: the MQTT, Sparkplug B, OPC UA, KNX and LonWorks specifications; any LonWorks Rust stack; whether async-opcua fits the node’s size on ARM; the Haystack clock; every guess marked as one (the diagnose share of a quarter).

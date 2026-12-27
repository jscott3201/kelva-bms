# Design note: integrator troubleshooting toolbox

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

Status: accepted by the owner on 2026-12-19 with all three questions answered. Design only; nothing here is built or tested.

**Amended by [remote-administration.md](remote-administration.md) (AIO-560, owner, 2026-12-20).** An engineering mode joins the toolbox in v0.7 Diagnose, separate from the read-only tools: writes of any writable property, BBMD and router table edits, and, from v0.7.1 Commission, device backup and restore, object create and delete, and File objects, each a command authority action. Read-only BACnet routing sessions let a technician's own tool read the field through the node, fenced and audited; writes go through engineering mode.

**Amended by the alignment review (owner, 2026-12-20).** The whole toolbox lands in v0.7 Diagnose: probes, surveys, captures, the diagnostics operations and screens, and the device actions. v0.3 Collect and v0.3.1 Model (one release until 2026-12-27) keep only the evidence they read (health counters first, then passive evidence and the point trace). See “Phasing by milestone”.

**Amended by [operator-workspace.md](operator-workspace.md), "Drivers" (owner, 2026-12-21).** The networks page (health card and evidence map) and the network and device tools open from Engineering's Drivers tab, on each network's and device's page; Diagnostics keeps the cross-network exchange log, captures and the Logs viewer.

## Summary and recommendation

Build the troubleshooting toolbox into the node, on the drivers it already runs, rather than asking integrators to run a second BACnet tool beside it. The node owns the BACnet port on its field interface, so a second stack on the same box either fails to bind or loses replies, and it would bypass the request limits that keep the node polite beside an existing building management system (BMS). rusty-bacnet already has almost every tool an integrator needs (scoped discovery, router and BBMD surveys, inventory, the watch hub’s per-point “why”, priority arrays, a frame tap with a decoder, pcap export, an SC connection doctor). The node exposes them through the common driver model’s diagnose half, charged to the same request budget as collection.

The toolbox has four layers, cheapest first:

1. **Always-on evidence.** Health and counters per network, device and point; a bounded exchange log of every request and its outcome; passive evidence such as I-Am arrivals, duplicate instances and routers heard. Costs no traffic.
2. **The point trace.** One deterministic answer to “why is this value stale, bad or missing”: it walks point, binding, collection, device, path and network, and stops at the first broken link with its evidence and the next tool to try. The same answer in the workspace, the API, the `kelva` tool and MCP.
3. **Tools on demand.** Typed, protocol-specific operations in four classes (passive, probe, survey, device management), each paced, journaled and refused by rule where it would disturb a BMS. No tool writes a device; writes stay with command authority.
4. **Traffic capture.** The node’s own traffic from the driver’s frame tap, bounded in time and size, started by a person, decoded in the browser by bacnet-ops-core compiled to WebAssembly, and exported as pcap.

The bacnet CLI, its terminal UI and bacnet-mcp stay what they are: laptop tools for the integrator. The node exports a ready profile for them and opens pcap files they take, so the laptop and the node tell one story.

The owner settled three questions on 2026-12-19: the node captures only its own traffic and opens laptop pcaps; agents may run passive tools, traces and probes on their own, while surveys and captures need a person; and reinitialize, communication control and time sync are command authority actions, off by default and enabled per device, not toolbox tools.

## Decisions this respects, and scope

The toolbox adds no new principle; it puts accepted decisions to work for the person on site. Where this note and an accepted note differ, the accepted note wins and this note is corrected.

| Source | What it fixes for the toolbox |
| --- | --- |
| Driver binding (AIO-8) | Health at three levels; a status page per network, device and point with the collection method and why; paced requests, scoped scans, no configuration writes or communication control by itself; device actions and engineering writes off at sites with a BMS unless enabled per device; routers only for MS/TP in the first release |
| Engineering and commissioning (AIO-176) | The engineering workspace is where integrators work; the `kelva` tool is a client of the API; test writes go through checkout and command authority, with a witness on site for remote writes |
| API and agent interface (AIO-18) | One typed operation catalog generates routes, MCP tools, the TypeScript client and the rights description; MCP is mounted in the node only with AI on; bacnet-mcp stays an off-node engineering tool; device text comes back in an untrusted envelope |
| Running beside an existing BMS (AIO-19) | The BMS is a second source; no recipient-list edits outside the alarm recipient entry device action, enabled per device; paced priority array survey; a table that shares a slot with another writer is refused |
| Operator workspace (AIO-175) | The “why” panel on every point, place-organised pages, the report view, WCAG 2.2 AA |
| Node lifecycle and security (AIO-177) | Interface roles; no metrics port; logs to the node's log store, warnings also to the system journal ([logging.md](logging.md)); a sandboxed systemd unit; the support bundle (AIO-275); node health points (AIO-1303) |
| Data flow review | One audit journal at the bottom of the crate order; quality kept apart from device flags |
| AI-optional note | Every tool works with AI off; agents reach the node only through the API with the same checks as people |

In scope: finding why data does not arrive, arrives late or arrives wrong, for BACnet first, then Haystack and Modbus. Out of scope: writing devices (command authority), backups of controllers, MS/TP serial monitoring from the node (no serial port in the first release), and the common driver model itself, which a sibling note designs. That note carries the diagnose half and the exchange log this note relies on; the seam is described below.

## The questions an integrator brings

Eight questions cover nearly every call-out about communications, and each has one place in the toolbox that answers it. The layers are numbered as in the summary.

| # | The question on site | Answered by | Layer |
| --- | --- | --- | --- |
| Q1 | Why is this value stale, bad or missing? | The point trace | 2 |
| Q2 | Why can’t the node see device X? | Path check: interface, foreign-device registration, BBMD tables, router to the network, the device’s own answer; for SC the connection doctor’s phases | 1, 3 |
| Q3 | Is this network healthy? | Network health: error and timeout rates, round trips, duplicate instances, BBMD consistency, routers heard | 1, 3 |
| Q4 | What is the node sending, and is it too much? | Traffic by cause (collection, commands, diagnostics, agents) and by device against the budget | 1 |
| Q5 | What does the device hold right now? | Probes: any property, the priority array with the slot in control, the device’s alarms and logs | 3 |
| Q6 | Did my write land, and is it still ours? | The command trace of command authority, linked from the point trace; not a toolbox tool | 2 |
| Q7 | What changed since it worked? | Rescan differences, moved and replaced devices, device restarts seen, binding revisions, all on one timeline | 1, 2 |
| Q8 | Can I hand this to someone else? | A capture as pcap, a diagnostic snapshot in the support bundle, the point trace as a report | 4 |

Q1 is the one asked most and costs the most time today: in most systems the answer is spread over a driver log, a point’s status flag and a network screen, and the person joins them by hand. The point trace joins them for them.

## What the protocol stacks already have

rusty-bacnet already carries a complete BACnet toolbox as libraries; rusty-modbus has the building blocks but no traffic or per-device evidence; the Haystack client has the operations and nothing to observe them with. Read from the code on 2026-12-19: rusty-bacnet `dev` at f7b6df9 (0.16.0), rusty-modbus `dev` at 70c8e50, rusty-haystack `dev` at bda6630.

| Capability | rusty-bacnet | rusty-modbus | rusty-haystack client |
| --- | --- | --- | --- |
| Discovery | Who-Is by scope (local, network, directed, global, ranges), Who-Has, duplicate-instance table (`bacnet-ops` client and device) | TCP sweep of a CIDR range and unit-id probe with Read Device Identification (CLI only; 64 connections at once by default) | `about`, `ops`, `formats`, filter `read`, `nav` |
| Network map | Who-Is-Router-To-Network, read of a router’s table (Initialize-Routing-Table with zero ports), BBMD BDT/FDT survey with a consistency verdict (`bacnet-tool::bbmd`) | None | None |
| Device facts | `Device::inventory` point records with problems per row; describe device; Standard 223 export (experimental) | Read Device Identification (FC 43/14); Diagnostics (FC 08) in the codec | Server tags |
| Per-point collection state | Watch hub `State` and `Why`: starting, subscribed, polled (refused, poll only, foreign sender, no answer, table full, lapsed), unreachable, gone (moved, replaced, missing); `CovSupport` per device | None: no poll scheduler | Watch subscribe, poll and unsubscribe; lease left to the caller |
| Request pacing and attribution | `RequestLimits`: global rate, one request per device, rates per network, per-caller `Account` with token bucket, agent share on the meter | Pool limits; one request at a time on a gateway is the caller’s job | None |
| Counters | Network layer and router totals; frame tap drop counters | Pool metrics (connections created, failed, retired) and server metrics; no per-unit counters | None |
| Traffic | Frame tap per transport (B/IP, B/IPv6, SC plaintext, MS/TP, Ethernet), bounded and lossy, own traffic only; libpcap wire capture and pcap writer in the CLI; I-Am arrival log naming who put each frame on the link | `tracing` spans with transaction ids; no frame tap | No tracing in the client |
| Decoding | `bacnet-ops-core` decodes B/IP, B/IPv6, SC and MS/TP frames to a field tree with octet ranges, no I/O, builds for WebAssembly | Codec decodes every function code; exception codes named | Grid decoding |
| Device data on demand | Any property, priority array, trend, event and audit logs, alarms and summaries, files | Raw registers and coils | `hisRead`, `pointWrite` (not a diagnostic) |
| SC diagnosis | Connection doctor over six dial phases with typed hints; `sc-check` of certificate files; SC link report | Not applicable | TLS on or off only |
| Agent access | bacnet-mcp: 13 tools and two prompts (`survey_site`, `investigate_point`), costs reported per call, untrusted text envelope | None | haystack-mcp (read-only, app-side) |

Three of the BACnet pieces the node needs live in the CLI crate rather than a library: the pcap writer, the libpcap capture and the SC connection doctor. They are the first asks of rusty-bacnet below.

## One stack per port: why the toolbox lives in the node

Every toolbox request leaves through the driver that already collects the site, so there is one BACnet stack on the field interface, one request budget and one record of what was sent.

*Diagram: Every toolbox request leaves through the driver that collects the site (where toolbox requests go · one stack, one budget)*

The diagnose half sits beside collection and command authority on the same request limits and the same stack; the laptop reaches the field from its own address and never shares the node’s port.

- **The port is taken.** The node binds UDP 47808 on its field interface (AIO-177). The bacnet tool on the same host either fails to bind or, with `--share-port`, shares the port so that each unicast reply reaches only one of the two programs and replies go astray.
- **The budget is shared.** A field controller often handles one transaction at a time, and at a site with a BMS the BMS is already its client. bacnet-ops keeps one confirmed request outstanding per device across every caller of one client. A second stack would double that without either side knowing.
- **The record is whole.** A request sent by the toolbox shows in the same exchange log, the same counters and the same capture as collection and commands, so the point trace can see that a diagnostic read, not the device, took the slot.
- **The rules hold.** The defaults at a site with a BMS (no global Who-Is without a deliberate choice, no communication control but a person's device action enabled for that device, its own subscriber process identifiers) are enforced in one place.

What goes through the node is a request on the integrator’s behalf, charged to their own account (bacnet-ops `Account` under `charged`), so their share is visible on the request meter beside collection’s. The diagnose share of a network’s rate is capped, as a default a quarter of the network’s rate, so no toolbox user can starve collection; collection never borrows from it.

The laptop tools stay useful for what the node cannot do: a second vantage point on another subnet, an MS/TP trunk monitor on a serial port, or a site where the node is down. A laptop on its own address does not collide with the node, since BACnet/IP replies go to the asker’s address. The node helps them along (see “Where it surfaces”).

## Always-on evidence: health, exchange log, passive evidence

Most answers come from evidence the node keeps anyway, without sending anything extra. Three kinds, all in memory, all readable through the API, none stored as history unless a person asks.

### Health and counters

AIO-8’s three levels, with one counter shape that every driver fills, so the workspace and agents read Modbus and Haystack the way they read BACnet. Windows: the last minute, the last 15 minutes, the last 24 hours and since start.

| Level | Counters and facts |
| --- | --- |
| Network | Requests sent, answered, timed out, errored, rejected, aborted; round trip median, 95th percentile and maximum; share of the budget used and the 95th percentile wait for a slot, by cause; driver task restarts; foreign-device registration (BBMD, time to live, last result) |
| Device | The same request counts and round trips; last good exchange; points subscribed, polled and unreachable; subscriptions held against the device’s budget; COV support as learned; identity facts (vendor, model, firmware, database revision); restarts, moves and replacements seen |
| Point | Collection state and its reason; how the last sample came (first read, notification, poll, check read, read-back after a command); age against stale-after; the id of the last exchange that concerned it; the last error |

A site can promote any network or device counter to a node health point (AIO-1303, once the site settings can name it) to trend or alarm it like any other point. Nothing is promoted by default.

### Exchange log

Every request a driver sends and what came back is one record in a bounded ring per network: time, device, cause (collection, command authority, or diagnose with the principal), service or function code, the protocol’s transaction id, sizes, round trip, outcome (answered, error with its class and code, reject, abort, timeout, NAK) and, while a capture runs, the frame number. Guess for the size: 10,000 records a network, with the last 32 per device kept even after the ring rolls, about 2 MB a network. The log is lost at restart; that is acceptable because its purpose is the last hours, and transitions that matter are recorded as health events.

For BACnet the record comes from the stack's request records (RB-3136), installed on the client and read through `bacnet-ops`, which adds the account a call ran under and the time its limits held the request. The driver runs every call under `charged` with one account per cause and principal, and resolves the device inside the charged call, so the Who-Is that finds a device carries the same account. A record with no account is the stack's own, and names which: a subscription renewal, a poll or a check read of the watch hub. Sizes count service data only, so they compare across transports. The closed outcome list for BACnet: answered, sent (unconfirmed), the device's error (class and code), reject or abort, the node's own abort, timeout after retries, not sent, cancelled, or failed with a cause (router refused, wrong answer type, stopped, receive side ended, initiation disabled, link, other). A call the stack refuses before it names a destination (an unknown device, a bad address) makes no stack record, so the driver records it itself with the same cause and principal. The same holds for a question for routers, of which the stack makes no record. What the stack's own tasks send with no caller, such as the check of a path through a router, has no record at all: it is rare, no point waits for it, and the driver's wrapper of the link counts the broadcasts that the node sends (design lead, 2026-12-27, AIO-1305).

### Passive evidence

What the node hears without asking: I-Am arrivals with who put each one on the link (the device itself, a forwarding BBMD or a router, from bacnet-ops `arrival`); instances claimed by two addresses; routers and the networks they announce; broadcasts from other clients on the node’s subnet, counted per sender, which is how a Who-Is storm from another tool shows up. The driver counts these itself, where a frame passes its wrapper of the link. The tables of a BBMD are not among it: they are known only by asking, so they belong to the survey (design lead, 2026-12-27, AIO-302).

### Health events on the timeline

Transitions are recorded, not just shown: device online, slow, offline, moved, changed, replaced, back but not confirmed; restart seen; subscription refused or table full; budget pressure on a network; rescan differences. They are written to the audit journal as health events, damped by the rule below, and they form the device’s timeline. That timeline answers Q7 and feeds “since you were last here” (AIO-175).

**The rule that damps them** (design lead, 2026-12-27, AIO-1316): the told state is the worst of the last ten minutes, in the order that [driver-binding.md](driver-binding.md) gives (“Many devices on one BACnet network”). For a network the order is down, degraded, up.

| What the device or network does now | What is told |
| --- | --- |
| Worse than what is told | At once. In the first minute after a start of the node, or after its network came up, at the end of that minute if it still holds |
| Better | The worst of the last ten minutes, once those have passed without anything as bad as what is told |
| Not known, because its network is down or nothing was asked yet | Nothing, and the ten minutes begin anew. A failed network is one event and not one for each device |

A network comes up when it was down or starting before. A link that is only opened again because nobody answered is none of this: the network stays up, its devices stay offline, those behind a router too, and the first minute does not begin again. Otherwise a network with every device silent would open its link once a minute and never say that they are offline.

An event says when the state really began or ended and how often it changed since the event before. What is told is kept over a start, so a device that was offline before and still is writes nothing. Tried from every state that the rule reaches: a device that is offline and online for 30 seconds each all day changes 2,880 times and writes one event.

## The point trace: why is this value stale

The point trace answers Q1 with one verdict: the first link in the chain from point to wire that is broken, the evidence for it, and the next step. It is a fixed, ordered list of checks over the evidence above, written in Rust in the point service, not a model and not a heuristic score, so the same state always gives the same verdict, with AI on or off.

By default the trace sends nothing; it reads what the node already holds. A person may add “check now”, which makes one fresh read of the point charged to their own account and runs the trace again on the result.

| Step | What it checks | Example verdicts (closed list) | Next step offered |
| --- | --- | --- | --- |
| 1. Point | Imported, enabled, the authority among duplicate sources | `not-enabled`, `device-not-enabled`, `duplicate-not-authority` | Enable, or open the authority point |
| 2. Consumers | Who reads it and at what maximum age; binding suspended for a replaced device | `binding-suspended`, `need-faster-than-collected` | Confirm the device; change the poll class |
| 3. Value | The kind check and the declared range | `value-rejected` with the value and range | For Modbus: the raw words in all four word and byte orders side by side |
| 4. Collection | The watch state and its reason | `collection-refused`, `point-unanswered` (its device answers), `waiting-for-first-read` | Subscription view of the device; read the property by hand |
| 5. Last exchange | The outcome of the last request about this point | `last-error` with class and code (such as an object deleted at the device), `last-timeout` | Rescan the device; read the property by hand |
| 6. Device | Online, slow, offline; restarts, moves, replacements | `device-offline` since 14:02, `device-replaced`, `device-moved`, `device-slow`, `device-not-asked` | Device page; describe device |
| 7. Path | Route to the device’s network, the router’s answers, foreign-device registration, BBMD tables, SC hub link | `no-route` to network 2, `registration-lost`, `sc-hub-down` | Router query; BBMD survey; SC doctor |
| 8. Network | Driver task state, budget pressure, interface link | `budget-short` with the slow class stretched to 9 min, `network-starting`, `network-down`, `network-stopped` | Network health; raise the budget |
| 9. Healthy | None of the above | `no-fault-found` when the point reads ok, with the last sample’s age and source; `not-explained` when it does not | Watch it live; start a capture |

**The verdict names the cause and not its effect** (design lead, 2026-12-27, AIO-637). A step fails only for what is its own. What a later step causes passes with that remark, and the verdict comes from the step of the cause; otherwise an offline device would read as a fault of each of its points. So a binding that is held because the device is replaced passes step 2, and one held because the device changed fails there. A point that is down because of its device, its route or its network passes steps 4 and 5, where a missing answer fails only while the device answers others. A device that is not asked, or that does not answer, because its route or its network is down passes step 6. How a value comes, for example polled because the device’s table is full, is part of the document and no verdict.

The trace stops at the first failing step but still reports what it saw at every later step, so a person sees that the device is also slow even when the first fault is a deleted object. It also says what it could not check, for example that Haystack gives no per-point reason.

A trace is a document the node builds, with the evidence ids it used (exchange records, health events, sample source). It can be saved to a fault case (AIO-16), attached to an alarm, printed through the report view, or handed to someone else. It is the collection tab of the point’s “why” panel (AIO-175) beside the control and logic tabs, so a runtime input held on bad quality links straight to the reason the value went bad.

## Field faults the toolbox is built for

Five families of fault cause most first-day and service calls on a BACnet site. For each, the node recognises the signs from its own evidence, names them as a finding on the network or device page, and offers the tool that confirms them. It never repairs a network on its own: it does not edit BBMD tables, renumber devices or change router settings.

### BBMD and foreign-device problems

| Fault | Signs the node sees | Confirming tool | What the node does itself |
| --- | --- | --- | --- |
| Node’s registration refused or lapsed | BVLC-Result NAK on Register-Foreign-Device, or no answer; remote devices go quiet together | Network page: registration state, time to live, last result | Retries at the registration interval; network reads degraded; one health event |
| One-way BDT entry | Devices on one subnet answer a broadcast Who-Is from some subnets and not others | BBMD survey: `one-way-entry` | Points at the BBMD pair in the finding |
| Wrong distribution mask, or two BBMDs on one subnet | The same I-Am arrives twice, once from the device and once forwarded by a BBMD (arrival log) | BBMD survey: `mismatched-masks`; arrivals view | Counts duplicate deliveries per sender |
| Foreign devices past their time to live | Other tools’ traffic stops after a fixed period | BBMD survey: `foreign-device-expiring` | Nothing; the finding names the entries |

### Router problems

| Fault | Signs the node sees | Confirming tool | What the node does itself |
| --- | --- | --- | --- |
| No route to a network | Points on network N are `unreachable: no route`; no I-Am-Router-To-Network for N | Router discovery scoped to N; the router’s routing table | Asks once per quiet period where the network went (bacnet-ops backoff) |
| Router refuses or is busy | Reject-Message-To-Network with its reason in the exchange log | Exchange log filtered by outcome | Backs off per the reason; counts it on the network |
| Two routers claim one network number | Two routers announce the same network in the evidence | Routers heard; both routing tables | A finding naming both; the node keeps using the router that answered last |
| A router carries smaller messages than it claims | Large ReadPropertyMultiple requests to one network time out while single reads succeed | Probe: the same read as RPM and as RP; exchange log sizes against outcomes | Proposes a message size limit for that network on the network row; a person accepts it |

### Device instance conflicts

| Fault | Signs the node sees | Confirming tool | What the node does itself |
| --- | --- | --- | --- |
| Two devices share an instance | Two addresses claim one instance (`Client::duplicates`), on one network or on two | Duplicate instances view; describe device at each address | Marks the device in conflict; keeps collecting only at the address it confirmed; refuses to bind or command a point on an ambiguous instance |
| Another device takes the node’s own instance | Answer to the node’s start-up Who-Is for its own instance (AIO-191) | Arrivals view | Serves nothing on that network until a person changes one of them, and keeps reading and commanding. When the device names the node's own site, a node that starts commands nothing until an administrator confirms (AIO-1275) |
| Two MS/TP stations share a MAC behind a router | A device that alternates identity or answers only some reads; repeated `replaced` and back | Timeline of the device; laptop MS/TP monitor | Holds bindings while the other one answers, lets automation write nothing until a person confirms, as for any replaced device (AIO-8), and names this as a likely cause |

### MS/TP behind routers

The node has no serial port in v1, so it judges a trunk from the IP side and hands the wire to a laptop.

- **Trunk or device.** The network page compares round trips across the devices of one MS/TP network: all slow points at the trunk (baud rate, token rotation, too many masters), one slow points at the device.
- **Devices that come and go.** A device heard in some Who-Is answers and missing from others is flagged as intermittent; a wrong Max\_Master or a gap in station numbers is a common cause the laptop monitor’s findings confirm.
- **Gentle by default.** A remote network the node learns is MS/TP gets a longer timeout on its network row, a lower request rate of its own once the stack keeps one (AIO-1337), and smaller requests where devices do not segment.
- **The laptop’s view.** The node’s laptop profile names the trunk’s network number, and the node opens the laptop monitor’s MS/TP pcap (link type 165) in its own viewer beside its exchange log.

### Slow or silent devices

| Fault | Signs the node sees | Confirming tool | What the node does itself |
| --- | --- | --- | --- |
| Slow device | Round trip 95th percentile well above its own usual and its network’s | Device health over 24 hours; the node’s share of the device’s requests | Device state `slow`; stretches the slow class before the others (AIO-8) |
| Subscribed but silent | The check read, and the read after it, find a value that changed with no notification | Point trace: how the value comes, “polled, the subscription is silent”; capture shows no notifications from the device | Polls the point and subscribes again after a backoff |
| Lost subscriptions after a restart | Restart seen through the device’s restart time or a fresh I-Am | Timeline: restart; subscription view | Renews the device’s subscriptions at the limits’ pace |
| Answers Who-Is, not reads | Recent I-Am but reads time out | Describe device (Max APDU, segmentation) against request sizes | Falls back to single reads; proposes a smaller batch size |
| Silent | No answer to reads or a directed Who-Is, route known, router answering | Point trace stops at step 6; directed Who-Is probe | Device offline after the configured misses; one alarm event; claims marked unconfirmed (AIO-8) |

## Tools on demand, by protocol and class

Each tool is a typed operation that a driver declares, sorted into one of four classes by what it does to the network. The class, not the tool, decides who may run it, how often, and whether it runs at a site with a BMS.

| Class | What it does | Pacing | At a site with a BMS | Suggested right |
| --- | --- | --- | --- | --- |
| Passive | Sends nothing: reads node evidence, decodes octets, opens a capture | None | Yes | Anyone who can see the point or device |
| Probe | Unicast reads of one device, at most about 20 requests | The person’s account inside the diagnose share | Yes | Operator and above |
| Survey | Broadcasts, or many devices, or more than about 20 requests | Shows its cost first; at most one a minute per network; runs as a job with progress and cancel | Yes, with a confirmation and the narrowest scope as default; a global Who-Is only by a deliberate choice | The Capture right: Technician and up |
| Device management | Changes device state: communication control, reinitialize, time sync, BBMD table writes, object create or delete | Not a toolbox class: offered as command authority actions, off by default, enabled by an Administrator per network or device, per device only at a site with a BMS (owner question 3) | No | Each action's own right, in no role by default; object create or delete needs Engineering write |

Every result says what it cost (requests sent, time waited for the budget) as bacnet-mcp’s results do, and every run is journaled with the person and the scope. Device text comes back in the untrusted envelope AIO-18 defines.

### BACnet

| Tool | Class | Built on |
| --- | --- | --- |
| Decode octets as B/IP, B/IPv6, SC, MS/TP, NPDU or APDU | Passive | `bacnet-ops-core::decode` |
| I-Am arrivals, duplicate instances, routers heard | Passive | `bacnet-ops` `arrival`, `Client::duplicates` |
| The node’s own subscriptions on a device, with lifetimes and renewals | Passive | Watch hub |
| Describe device: services, object types, Max APDU, segmentation, database revision, route | Probe | bacnet-ops device reads |
| Read any property or object, with RPM and the RP fallback | Probe | `bacnet-ops` client reads |
| Priority array with the slot in control and each slot’s value | Probe | `priority_array` |
| Device alarms and summaries | Probe | `format::alarms` (GetEventInformation, GetAlarmSummary, GetEnrollmentSummary) |
| Trend, event and audit logs on the device, with a summary | Probe | `Device::read_trend`, log records |
| Clock probe: the device’s Local\_Time and Local\_Date against the node’s clock | Probe | Two property reads |
| A router’s routing table | Probe | Initialize-Routing-Table with zero ports, which cannot change it |
| One BBMD’s BDT and FDT | Probe | `bacnet-tool::bbmd` |
| Who-Is in a stated scope; Who-Has by name or object | Survey (a single address or a range of 10 or fewer instances is a probe) | `Discover`, `Find` |
| Router discovery (Who-Is-Router-To-Network) | Survey | bacnet-ops |
| BBMD survey: follow the tables to at most 16 BBMDs and give the consistency verdict | Survey | `bacnet-tool::bbmd` |
| Inventory of one device, with or without values | Survey (about 28 requests for a 200-object controller, 58 with values) | `Device::inventory` |
| SC connection doctor and link report | Probe, against the site hub only | SC doctor (CLI today), `sc_report` |

### Modbus

| Tool | Class | Built on |
| --- | --- | --- |
| Read raw registers or coils, shown in all four word and byte orders with the profile’s scale | Probe | The Modbus driver’s read, decoded by rusty-modbus-registers |
| Read Device Identification (FC 43/14) | Probe | The Modbus driver’s read |
| Serial diagnostics counters (FC 08, read-only sub-functions only; never restart or clear counters) | Probe | rusty-modbus codec |
| Unit-id probe over a stated range, one harmless read each, one at a time | Survey | Node-side, paced; not the CLI sweep, which opens 64 connections at once |
| Gateway connection state | Passive | The shared driver base; the driver uses no pool |

### Haystack

| Tool | Class | Built on |
| --- | --- | --- |
| Server facts: `about`, `ops`, `formats`, and how the node authenticated (SCRAM, HTTP Basic, mutual TLS) with the server’s certificate facts | Probe | rusty-haystack client |
| Read by filter, raw grid | Probe | `read` |
| Navigate the server’s tree | Probe | `nav` |
| Watch status: lease, last poll, points the server dropped | Passive | Driver task state |

A tool that a protocol cannot answer is absent, not empty: Modbus has no network map and Haystack no per-point reason, and the workspace says so rather than showing a blank panel.

## Traffic capture

The node captures its own traffic from the driver’s frame tap, which needs no extra rights and sees BACnet/SC in plain text, something no wire capture can. Capturing every host’s traffic on the wire is left to laptops, whose pcaps the node opens (owner decision of 2026-12-19, question 1).

**What the tap sees.** Every frame the node sends and every frame it takes in, on B/IP, B/IPv6 and BACnet/SC, broadcasts from other hosts on its subnet included. It does not see a conversation between two other devices. The tap is lossy by design: when a reader falls behind, frames are dropped and counted, and the capture shows the count.

**A capture session.**

- Started by a person with the capture right, on one network, with an optional filter (device, network number, service, errors only).
- Bounded: 30 minutes, 50,000 frames or 50 MB, whichever comes first; one session per network at a time; 500 MB across all kept captures. All three numbers are guesses and site settings.
- Kept as a record for 7 days, then deleted; start, stop, export and deletion are journaled.
- Linked to the exchange log: each exchange record made during the session carries its frame numbers, so a timeout in the log opens on the frames around it.

**The viewer.** The workspace shows the frame list (number, time, direction, source, destination, link message, APDU type, invoke id, service, error), the selected frame’s field tree and a hex view that marks the field’s octets, with the terminal UI’s filter words (`dev:`, `net:`, `svc:`, `pdu:`, `errors`, `bcast`). Decoding runs in the browser with `bacnet-ops-core` compiled to WebAssembly, so the node sends octets and does no decoding work for a person scrolling. API and MCP callers get the same decode from the node.

**Export and import.** B/IP frames export as pcap (Ethernet or raw IPv4 link type), which Wireshark reads as BVLC, BACnet and BACnet-APDU. SC frames are plain text inside the node and are not exported, since a pcap of decrypted SC traffic would travel further than the node’s access rules. A pcap taken on a laptop opens in the same viewer, parsed in the browser and not stored unless the person attaches it to a case, so a capture from another vantage point and the node’s own exchange log can be read side by side.

**Modbus and Haystack.** Neither stack has a tap today. The Modbus driver sends every frame through the shared driver base, so its tap is made there and not asked of the stack (design lead, 2026-12-23). Until it is built (AIO-867), the exchange log is the record of what was sent. A Haystack capture would carry credentials and session tokens, so Haystack gets the exchange log only.

## Where it surfaces: workspace, API, MCP, CLI, off-node tools

One set of operations in the AIO-18 catalog serves every surface, so a person in the workspace, a script with the `kelva` tool and an agent over MCP see the same verdicts and the same numbers.

### The API

The catalog gains a `diagnostics` family. For compiled-in drivers each tool is declared in Rust and the build generates its typed operation, so routes, MCP tools and the TypeScript client stay checked by the gate; a plugin’s manifest later lands in one generic operation family for plugin tools (agreed with the common driver model note).

| Operation | What it returns |
| --- | --- |
| `diagnostics.trace` | The point trace for one point, optionally after one fresh read |
| `diagnostics.health` | Counters and states for a site, network, device or point |
| `diagnostics.exchanges` | Exchange log records, filtered by device, point, cause or outcome, paged with signed cursors |
| `diagnostics.evidence` | Passive evidence: arrivals, duplicate instances, routers heard, broadcast senders |
| `diagnostics.timeline` | Health events for a device or network |
| `diagnostics.tools` | The tools a network or device offers, with class, inputs and expected cost |
| `diagnostics.run` | Runs one tool; a survey returns a job whose progress comes on the event stream |
| `diagnostics.captures.*` | Start, stop, list, page frames, export pcap, delete |

### The workspace

The toolbox is a part of the engineering workspace (AIO-176), with one piece in every operator page:

- **Networks page.** A health card per network and a network map drawn only from evidence: the node’s interface, its foreign-device registration, BBMDs, routers, network numbers and devices. A link the node has no evidence for is drawn as unknown, never as healthy. It reuses the shared read-only graph canvas ([graph-views.md](graph-views.md), AIO-877), the component the sequence editor is built on (React Flow with dagre layout).
- **Device page, diagnostics tab.** Health, the timeline, the exchange log, the node’s subscriptions, the node log filtered to the device (`logs.read`, with the Read logs right; [logging.md](logging.md)), and the tools panel.
- **Point “why” panel, collection tab.** The point trace, for operators as much as integrators (AIO-175).
- **Tools panel.** A form built from the tool’s input schema, its expected cost shown before it runs, and its result drawn by a small set of generic renderers (table, tree, log), with hand-made views only where a generic one fails: the priority array, the BBMD consistency matrix and the capture viewer.
- **Readiness board.** The connect stage of AIO-176’s board reads device health directly: a device is connected when it is online and its enabled points are collecting.

### The kelva tool

The `kelva` tool (AIO-262) gets a `diag` group generated from the same catalog: `kelva diag trace`, `health`, `exchanges`, `run`, `capture start|stop|export`, with JSON output and stable exit codes. `kelva diag decode` and `kelva diag open-pcap` work offline, on bacnet-ops-core alone. Two terminal screens sit on the same data (decided 2026-12-19, owner). `kelva console`, at v0.12 First release (moved by the owner on 2026-12-20), is a live status screen at the box over the console socket, for when the HTTPS listener itself is the fault: listeners and certificates, services, driver tasks, network health, the last health events, the update window and clock trust (AIO-391). It replaces the small `kelva-node` command this note named before. `kelva diag watch`, at v0.7 Diagnose, is a live view over the `diag` operations (AIO-392). Both only read. The rules for every screen are in the [engineering and commissioning note](engineering-commissioning.md), “The kelva command line tool”.

### MCP, with AI on

Four tools in the node’s MCP route (AIO-160; [agent-tools.md](agent-tools.md)): `kelva_explain_point` (the trace), `kelva_health`, `kelva_exchanges` (exchange records, or a capture’s counts by service, outcome and device, never raw frames; it replaces the separate `kelva_capture_summary`, AIO-932) and `kelva_run_diagnostic` (by tool name, limited to what the agent’s rights allow; a probe needs level 3). One prompt mirrors bacnet-mcp’s `investigate_point`. Agents run passive tools, traces and probes on their own; surveys and captures need a person (owner question 2).

### Off-node tools

- **A ready profile for the bacnet tool.** The node exports a profile for the integrator’s laptop: the field network’s broadcast address and port, the BBMD to register with, the SC hub’s address and the site CA’s certificate (never the node’s key), a low request rate, and the node’s own device instance marked so the laptop never claims it.
- **pcap import**, as above.
- **The support bundle** (AIO-275) gains a diagnostic snapshot: counters, recent health events, the last exchanges per device and, only if the person picks them, captures.

## Safety, coexistence and rights

The toolbox can look at anything and change nothing. That rule is in the driver contract, not in a screen: the diagnose half has no call that writes a device, so no tool can compile one.

- **Writes stay with command authority.** A person who wants to prove an output moves goes to checkout (AIO-176), with its claim, its witness rule and its record. The point trace links to the command trace; it does not offer a write.
- **Collection comes first.** The diagnose share is capped per network (a quarter of the rate as a starting guess). When a network is already short of budget, a survey waits or is refused with the numbers, and a probe takes its turn behind collection.
- **Defaults at a site with a BMS.** Probes run as anywhere. Surveys ask for confirmation and start at the narrowest scope; a global Who-Is is a deliberate choice; BBMD and router reads use only the read forms (Read-BDT, Read-FDT, Initialize-Routing-Table with zero ports). No tool subscribes: watching an object that is not enabled polls it at most every 5 seconds for at most 15 minutes, under the person’s account, and stops by itself.
- **Hostile input.** Device text comes back in the untrusted envelope; frames are decoded by a decoder that reports malformed octets and never panics; an imported pcap is capped at 100 MB and parsed in the browser; survey results are bounded (at most 4,096 devices kept a survey) so a flood of answers cannot grow memory.
- **Rights.** As the rights register of [settings-and-rights.md](settings-and-rights.md) declares them: view evidence (anyone who can see the thing), Diagnose for probes and traces, and Capture for surveys and captures, both Technician and up. Each probe, survey and capture is journaled with the principal, scope and cost; passive views are not.
- **Remote work.** Every tool is read-only, so remote sessions may use all of them; the witness rule of AIO-176 applies to writes, which the toolbox does not make.
- **What captures hold.** Device names, values and, for SC, decrypted traffic. Captures are seen only by holders of the capture right, kept 7 days, and leave the node only as a B/IP pcap export or in a support bundle the person fills.

## AI off and AI on

With AI off the toolbox is complete: every verdict comes from the point trace’s fixed rules and every tool runs from a form or the `kelva` tool. Nothing in it waits for a model.

With AI on, an agent uses the same operations through MCP and gains three things a person would otherwise do by hand:

- **Reading across.** An agent can run the trace for every stale point on a floor and group them by verdict (“41 points, all behind router 192.0.2.1, which stopped answering at 14:02”). The grouping is the agent’s; each trace in it is the node’s.
- **Choosing the next tool.** From a verdict’s “next step” an agent can run the probe that follows and report what it found, inside its own account and the diagnose share.
- **Writing it up.** A summary for the case or the shift note, labelled as the agent’s, with the traces and exchange records it used attached as evidence.

An agent’s conclusion never changes the node’s state. If it finds that a device was replaced, it proposes the confirmation; a person confirms. An agent may run passive tools, the point trace and probes on its own, under its own account inside the diagnose share; a survey or a capture needs a person, or a person’s approval of the agent’s plan (owner decision of 2026-12-19, question 2).

## The seam with the common driver model

The common driver model note owns the driver contract; this note owns what is built on the contract’s diagnostics. The two threads agreed the seam on 2026-12-19, and the driver model note carries it as written here.

The contract gives every driver, besides its read and write halves:

1. **Health** in one counter shape per network, device and point, with the collection method and why.
2. **A per-point collection state** with a closed, protocol-neutral reason list (from the watch hub’s: refused, poll only, no answer, table full, lapsed, no route, moved, replaced; plus Haystack lease lost; Modbus always polled) and the id of the point’s last exchange record.
3. **An exchange log**: one record per request and response, in a bounded ring per network, always on, carrying the protocol’s transaction id, a closed per-protocol error code and, during a capture, the frame number.
4. **A cause on every request**: collection, command authority, or diagnose with the principal, each charged to its own account, with the diagnose share capped.
5. **A frame tap**, where the protocol and stack offer one: off by default, bounded, started by a person, decoded by the protocol’s own decoder, exportable as pcap where the medium allows.
6. **A diagnose half** beside read and write: typed tools in the four classes, each declaring its inputs, what it sends, its expected cost and whether it runs at a site with a BMS by default. Held by the API only; never writes a device.
7. **Passive evidence as health**: arrivals, duplicate instances, foreign-device registration, routers and networks heard.
8. **Jobs** for long tools, with progress, cancel and time and size bounds.
9. **Redaction** in the driver: credentials never reach a capture or the exchange log.

Everything else in this note (the point trace, the workspace views, the capture store, the `kelva` commands, the MCP tools) is built above the contract and needs nothing more from a driver. A new protocol that fills the contract appears in the toolbox without UI work; its tools show in the generic tools panel, which reads each driver’s build-time manifest: the tools, their classes and the exchange error enum.

## Phasing by milestone

The hooks go into the driver contract in the thin slice, because adding a cause and an exchange record to every request later means touching every call site; the views follow the milestones that bring the drivers they describe.

| Milestone | What lands | Rides with |
| --- | --- | --- |
| v0.1 Thin slice | The contract carries cause, accounts, the exchange log and the per-point collection state, filled by the BACnet read of one device | AIO-68 |
| v0.3 Collect | Health counters and events: data the later tools read | AIO-189, AIO-190 |
| v0.3.1 Model | The exchange log that keeps a quiet device's records; passive evidence; the point trace for BACnet: data the later tools read | AIO-302, AIO-303 |
| v0.7 Diagnose | The whole toolbox (owner, 2026-12-20, alignment review): BACnet probes (describe, read any property, priority array, alarms, logs, clock probe); the `diagnostics` API operations; the device diagnostics tab and the “why” panel’s collection tab; `kelva diag trace`, `health`, `exchanges`, `run` and `watch`; surveys (scoped Who-Is and Who-Has, routers, BBMD survey, inventory as a tool); the networks page and map; capture with the browser viewer, pcap export and import; the laptop profile export; device actions through command authority (reinitialize, communication control, time sync), off by default and enabled per device, after the v0.6 write lane (AIO-192); the `kelva` tool's site commands. The commissioning worklist and readiness board follow at v0.7.1 (AIO-249 to 251) | AIO-304 to 308, AIO-310, AIO-262, AIO-392 |
| v0.11 Agents | The four MCP tools and the agent rights for diagnostics | AIO-160, AIO-157 |
| v0.12 First release | `kelva console` at the box (AIO-391); Haystack tools; the diagnostic snapshot in the support bundle | AIO-193, AIO-275 |
| v0.17 Integrate | The SC connection doctor | AIO-277 |
| After the first release | Modbus tools and a Modbus frame tap: the driver’s reads are in v0.11.1 (owner, 2026-12-21) with the exchange log and health every driver has, the tools are not; wire capture if owner question 1 is answered yes later | AIO-867 |

## What this asks of the protocol stacks

The toolbox asks nothing of the engine or the library. It asks rusty-bacnet to move three pieces from its CLI into libraries and to add one hook; the Haystack asks are inputs to its coming refresh, and what is needed of rusty-modbus stands in a list of its own. Each is written as a technical ask with no private detail, for the stack’s own tracker.

### rusty-bacnet

| Ask | Why the node needs it |
| --- | --- |
| A library function that writes tapped frames as pcap (B/IP as Ethernet or raw IPv4, MS/TP as link type 165), moved out of the terminal UI’s capture code | Capture export without the node copying CLI code |
| The SC connection doctor (phase of a failed hub dial and its hint, from typed failures) moved into a library crate beside `sc_report` | The SC tool at v0.17, and the path step of the point trace |
| A per-request outcome hook on the client, if none exists: device address, service, invoke id, sizes, round trip, outcome (answered, error class and code, reject, abort, timeout) and the charged account. Filed as RB-3136; its request records are merged on its dev (2026-12-21) and reach the node with the pin move of AIO-766 | The exchange log and the counters, without wrapping every call |
| A share cap for a group of accounts within a network’s rate, beside the per-caller token buckets | The capped diagnose share |
| A check command or schema for the tool’s profile file | The node writes profiles for laptops; the tool should be able to say one is valid |

### rusty-modbus

Changed on 2026-12-23. The driver runs on the stack’s client core inside the shared driver base, so the frame tap, the outcome hook, the counters per unit and the paced probe that this note asked for on 2026-12-19 are the base’s and the driver’s work, and are no longer asked of the stack for the node. For the outcome hook, which the owner had agreed to ask for, the owner confirmed it on 2026-12-23 (AIO-317). Everything Kelva needs from rusty-modbus stands in one list ([driver-binding.md](driver-binding.md), “What Kelva needs from rusty-modbus”).

### rusty-haystack, for the refresh

- An operation hook with timing and outcome, and `tracing` spans in the client.
- A report of how a connection authenticated (SCRAM, HTTP Basic, mutual TLS) and the server certificate’s facts.
- A stated guarantee that credentials never appear in errors, logs or hook records.

## Options rejected

| Option | Why not |
| --- | --- |
| Ship the bacnet CLI and TUI on the node and let integrators run them over SSH | Collides with the node’s port, bypasses its request limits and records, and gives each protocol its own tool and habits |
| Run bacnet-mcp inside the node as the agent’s BACnet access | A second client with its own policy beside the driver’s; AIO-18 already keeps bacnet-mcp off-node and gives agents the node’s own MCP tools |
| A metrics endpoint (Prometheus) for driver counters | AIO-177 has no metrics port; counters are in the API and promotable to health points |
| Keep the exchange log on disk | Write load on small storage for evidence whose value is the last hours; transitions that matter are health events in the journal |
| A scored or learned “likely cause” for stale points | Not explainable on site and not the same with AI off; the trace’s ordered rules give one verdict with its evidence |
| Decode captures on the node for the workspace | The browser can run `bacnet-ops-core` as WebAssembly, so the node only serves octets |
| A test write as a diagnostic tool | Writes belong to command authority and checkout, which already have the claim, witness and record |

## Owner decisions needed

Three questions change what the node is allowed to do on a site; everything else above is a default a site can tune. They go to the owner one at a time.

| # | Question | Recommendation | Status | Answer |
| --- | --- | --- | --- | --- |
| 1 | Should the node capture the wire (every host’s BACnet/IP traffic through libpcap), or only its own traffic? | Own traffic only in v1, plus opening laptop pcaps. Wire capture needs raw socket rights that AIO-177’s sandboxed unit does not grant, and a laptop on the same switch does it today | Decided as recommended | Own traffic only, plus opening laptop pcaps (owner, 2026-12-19, decision card) |
| 2 | Which tool classes may an agent run without a person? | Passive tools, the point trace and probes, under the agent’s own account inside the diagnose share; surveys and captures only by a person or a person’s approval of the agent’s plan | Decided as recommended | Passive tools, the point trace and probes on their own; surveys and captures need a person (owner, 2026-12-19, decision card) |
| 3 | Do device management actions (reinitialize, communication control, time sync) belong in the toolbox? | Not as toolbox tools. Offer them as command authority actions (the Invoke right, a reason, a record), off by default and enabled per device by an engineer, refused at sites with a BMS unless enabled there per device as AIO-8 says; built after the v0.6 write lane | Decided as recommended | Command authority actions, off by default, enabled per device (owner, 2026-12-19, decision card). Since then each has a right of its own in place of Invoke, and an Administrator enables it ([settings-and-rights.md](settings-and-rights.md), “The rights register”) |

## Sources, and what was not checked

Read first-hand on 2026-12-19:

- rusty-bacnet `dev` at f7b6df9 (0.16.0): crate headers of `bacnet-ops`, `bacnet-ops-core`, `bacnet-tool`, `bacnet-mcp`, `bacnet-transport` (`tap.rs`), `bacnet-network` (`totals.rs`); the watch hub’s `State`, `Why`, `Update`, `Sample` and `CovSupport`; `limits` and `Account`; `docs/CLI.md` (terminal UI, capture screen, network and routing, BBMD, packet capture), `docs/mcp.md` (tools, BBMD tables), `docs/design/tui.md` (workflows W1 to W13, screens).
- rusty-modbus `dev` at 70c8e50: CLI commands and `discover.rs`, client methods (`device_id.rs`), codec diagnostics, pool metrics.
- rusty-haystack `dev` at bda6630: client operations; no `tracing` calls in `haystack-client/src`.
- Accepted Kelva notes: driver binding (AIO-8), commissioning (AIO-176), API and agents (AIO-18), BMS coexistence (AIO-19), operator workspace (AIO-175), lifecycle and security (AIO-177), the data flow review; the AIO issues of the Kelva drivers project.

Not checked, and worth checking before build:

- Whether bacnet-ops already has a request-rate meter a host can read per device (the TUI’s meter shows agent shares, so something exists). It had no per-request outcome hook; RB-3136 adds request records. Their known limits are filed upstream: concurrent requests inside one charged call do not split the limits wait between them, so the wait by cause is approximate.
- Whether the frame tap’s timestamps share a clock with the watch hub’s samples, so the log and a capture align without correction.
- Whether `bacnet-tool` (BBMD survey, command classes) is meant as a library a host may depend on; it is a workspace crate not yet published.
- How much a 10,000-record exchange ring and a 50,000-frame capture cost on the edge reference box (AIO-21), which nothing has been measured on yet.
- Every number marked as a guess: the diagnose share, ring sizes, capture bounds, retention, the 20-request line between probe and survey.

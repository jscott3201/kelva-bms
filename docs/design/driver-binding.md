# Driver binding in the Kelva site node

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

Status: accepted by the owner on 2026-12-19 with all six decisions answered. Design only; nothing here is built or tested. Linear issue AIO-8. Amended on 2026-12-19 with the corrections of the cross-feature reviews; the section “Amendments after the cross-feature reviews” lists each change and its source. Amended on 2026-12-20 with “Many devices on one BACnet network” (AIO-585), which also states how moved devices are handled until AIO-768. Amended on 2026-12-20 by the priority array pass (AIO-780: the write models), and on 2026-12-21 after its cross-note pass: the on-site test write passes when the release reaches what the array resolves to, and is not offered where another holder has the Operator slot (AIO-817). Amended on 2026-12-21 (owner, AIO-317): the first release reads Modbus over TCP and writes nothing to it; “Modbus” states what makes it read only, how answers are checked and how a wrong decode is caught. Amended on 2026-12-23 (owner, AIO-8, AIO-312, AIO-864): driver plugins run in a separate locked process and have their own note, [driver-plugins.md](driver-plugins.md); BACnet and Modbus stay compiled in on a shared base; a device profile can be shared as one file at v0.11.1. Amended on 2026-12-23 (design lead, AIO-317) after a check against rusty-modbus `dev` 28d8ce3: “Modbus” gains the scale register, the not-available value, required orders, the split of a refused group, a limit on stray answers and the rules for later writes, and “What Kelva needs from rusty-modbus” is the one list of its needs.

## Summary and recommendation

Driver binding is the layer between field protocols and everything else on a Kelva site node. It finds devices, imports their points, keeps a current value and a quality for each point, and carries out the writes that command authority approves. It does the work that a driver framework does in a building management system (BMS).

The recommended design, in eight points:

1. **One shape for every protocol.** Network, device, point. Each level has a status and a health record. BACnet, Haystack and Modbus drivers fill the same tables and speak the same contract.
2. **Thin drivers over the existing stacks.** `rusty-bacnet` already has discovery, point inventory, a COV and polling hub, request limits and guarded writes in its `bacnet-ops` crate. The BACnet driver is an adapter, not a new stack. Modbus needs more: the stack decodes registers and groups reads, and the register maps and the poll scheduler are ours to write.
3. **A point is a stable id, not an address.** Bindings, history, alarms and grants name the point id. The protocol address is a column that can change without breaking anything that refers to the point.
4. **Import is not enable.** A scan records what a device offered, and each imported point gets its stable id at import. A point is read only after it is enabled, and commanded only after command authority’s own gates.
5. **COV where the device takes it, polling where it does not, and a check read either way.** A subscribed point that says nothing is not proof that its value is unchanged, so every subscribed point is also read on a slow cycle.
6. **Every value carries its quality and age.** No consumer ever receives a bare number. A value that cannot be trusted is marked, never replaced.
7. **Drivers cannot write on their own.** Only command authority holds the write half of a driver. The hot path for values never touches the semantic model.
8. **A polite second client.** Beside an existing BMS the node paces its requests per device and per network, takes few COV subscription slots, never changes device configuration except by a person's device action or engineering write that is enabled for that device, and stays off MS/TP trunks in the first release.

The owner answered the note’s six questions on 2026-12-19, each as recommended at the time; the fourth was changed that evening. The sixth answer also asks that the node’s own drivers be designed around sandboxed plugins, which “Driver plugins” and [driver-plugins.md](driver-plugins.md) carry on.

## Decisions this note respects, and its scope

These are settled and are not reopened here.

| Decision | What it means for this note |
| --- | --- |
| The first release is a site node that supervises existing field controllers | Almost every point lives on someone else’s device. The node is a client first |
| BACnet first, Haystack next, Modbus available, oBIX dropped | Three drivers are designed; BACnet sets the shape |
| `rusty-haystack-core` and `rusty-haystack-client` are the Haystack driver library | The driver task supervises reconnects and watches, which the client leaves to its caller |
| Running beside an existing BMS is in scope | Reading a BMS through its BACnet export is a first-class case |
| Drivers are tokio tasks in one Rust binary, with no message bus | The contract is a Rust trait and channels, not a wire protocol |
| The site model is typed SQLite tables; the Brick graph is generated from them | Networks, devices and points are tables. The graph is never on the value path |
| Every write goes through command authority’s ledger (AIO-15) | A driver exposes writes to the authority only |
| A person may bind an input by hand when the binder refuses, recorded as manual | The binding record carries who made it and how |
| Every point needs a recorded on-site test write before automation or agents command it | The driver supplies the test write and its read back; the authority records it |
| The BACnet vendor id is deferred until the node runs | Development builds carry a clearly marked placeholder |
| BTL certification is a stretch goal | The driver does not block a BTL profile, and commits to none |

In scope: the driver contract, discovery and import, the point tables, how values are collected and handed on, how approved writes reach a device, behaviour beside an existing BMS, and health.

Out of scope, with the owning note: rights, levels, leases and how writes end (AIO-15, accepted). What a sequence sees when an input is not usable (AIO-7). Equipment, classes and the binder request (AIO-9, AIO-61). History storage (AIO-55). Alarm routing (AIO-10). Serving the node’s points to other systems and the wider coexistence plan (AIO-19).

## The driver model

A driver is one supervised tokio task per configured network, inside the node binary, in the crate `kelva-drivers`. A network is one way of reaching devices: a BACnet/IP port, a BACnet/SC hub connection, a Haystack server, a Modbus TCP gateway or a serial line. The supervisor restarts a failed task with a backoff and reports the restart as network health.

### The contract

Every driver implements one trait with two halves. The read half is held by the point service. The write half is created once at start and handed to command authority alone, so no other code can compile a call that changes a device.

| Call | Half | What it does |
| --- | --- | --- |
| `scan(scope)` | read | Looks for devices in a stated scope and returns discovery records. Sends nothing outside the scope |
| `inventory(device)` | read | Reads what one device offers as point candidates, with every problem kept beside its row |
| `watch(points)` | read | Starts collecting the given points. Returns a stream of samples and state changes |
| `unwatch(points)` | read | Stops collecting them and cancels their subscriptions |
| `read_now(points)` | read | One fresh read, charged to the same request budget |
| `health()` | read | The network’s and each device’s current status and counters |
| `apply(claim)` | write | Carries out one approved write and reads it back. Called only by command authority |
| `release(claim)` | write | Ends one write by the protocol’s checked procedure. Called only by command authority |
| `inspect(point)` | write | Reads who holds the point now: the BACnet priority slots with Relinquish\_Default and, where the device reports them, each slot’s writer; the Haystack write levels with their writer; or the Modbus register. Command authority turns the answer into the point’s priority array (AIO-780) |

A driver never decides whether a write is allowed, never retries a write that timed out, and never keeps a value it could not read. Those rules come from command authority and are repeated here because the driver is where they are enforced last.

### What each driver is built on

| Driver | Library, as read | What the driver adds |
| --- | --- | --- |
| BACnet | `bacnet-ops`, at the commit that the root `Cargo.toml` names: Who-Is by scope, router discovery, reads for an inventory, the watch hub with its check read, a record for every request, request limits, and the requests of an order as one unit | Mapping to point ids, poll classes, who gets a subscription, the write gate, the state of a device across its hubs, health |
| Haystack | `rusty-haystack-core` and `rusty-haystack-client` 0.10.1: reads, watches, a `pointWrite` that sets one level, SCRAM, HTTP Basic and mTLS. Its watch calls need the changes asked for below before the driver can use them | Reconnect, watch renewal and retry, which the client leaves to its caller |
| Modbus | The types, codec, client core and registers crates of rusty-modbus, none of which does I/O, from release 0.3.0 or a later one (AIO-862). Read and tried at `dev` 28d8ce3. Its client and pool are Tokio crates; the driver uses neither | Register maps, poll grouping, the connection through the shared base. The stack decodes, scales and groups; what is still asked of it is in “What Kelva needs from rusty-modbus” |

### Adding a driver

In the first release a driver is a Rust crate compiled into the node. It implements the trait and ships a simulator. A driver that this project writes has a typed table for its addresses; a contributed one uses the checked document that its manifest describes, as a plugin would. There is no plugin loader. A protocol that cannot be written in Rust reaches the node from outside through the API as a writer and a point source with its own identity. The owner decided this on 2026-12-19 and asked that the node’s own drivers be designed around a sandboxed plugin model, as some BMS products let others add drivers as modules. The next section says where that stands.

Every driver ships with a simulator that runs in the node’s test suite. `rusty-bacnet` has an in-repo server and an MS/TP simulator, and `rusty-modbus` has `rusty-modbus-sim`. A driver without a simulator is not accepted.

A driver from outside that can be public joins the repository as a crate of its own, once the contract is open to one (AIO-1108); [driver-plugins.md](driver-plugins.md), “Upstream first”, says what that asks and what the author gets for it.

## Driver plugins

A driver plugin is a driver that somebody else writes and a site installs. Its design has its own note, [driver-plugins.md](driver-plugins.md) (owner, 2026-12-23), which replaces the design pass that stood here. In short:

- A plugin is one signed WebAssembly file with one step function: an event goes in, actions come out. It owns no socket, no address and no clock.
- It runs in a separate locked process beside the node, not inside the node binary as this note first said.
- The node owns every channel and checks each frame in a gate before it leaves. A plugin only reads at first.
- BACnet and Modbus stay compiled in, on the base they share ([driver-model.md](driver-model.md), “The shared driver base”).
- The loader has no date. It starts after the first release when three organisations need it, one of which has to keep its driver private (owner, 2026-12-23), and ships when its exit tests pass.

### The acceptance suite

Every driver, built-in or plugin, passes one suite against its simulator before it is accepted. The suite is the real definition of a well-behaved driver:

- A point whose device stops answering is reported, never left looking fresh.
- A value of the wrong type or outside its declared range is marked bad.
- A write that times out is not sent again.
- A release leaves a value the driver did not write untouched.
- A scan sends nothing outside its stated scope.
- The request budget holds under a full poll plan.
- A restart of the driver or the device loses no claim and invents no value.

The suite, the simulator harness and a template driver are the developer kit. They are part of the open core.

### How the built-in drivers follow this

The owner maintains all three protocol stacks, so they can be shaped to fit instead of being worked around. The first three drivers are compiled in, and each stack moves toward I/O that the node owns on its own schedule.

| Stack | Where it stands | What the node's driver does |
| --- | --- | --- |
| BACnet | The most mature. Its codecs, the MS/TP master, the B/IP node, the router and the device core are already free of I/O. The client’s timers, retries, segmentation and COV renewal, and `bacnet-ops`, still live in tokio crates | Uses `bacnet-ops` over tokio and stays compiled in. It moves onto the I/O-free cores (RB-2995) as they land, for the tests' sake and not to become a plugin |
| Modbus | Types, codec, client core and registers are free of I/O, need no allocator and build for `wasm32` (tried at `dev` 28d8ce3). Client, pool and transports are Tokio crates | Written on that core as a step function at v0.11.1 (design lead, 2026-12-23), compiled in, and later the first driver tried in the loader (owner, 2026-12-23) |
| Haystack | An HTTP client. 0.10.1 always brings `reqwest` and `tokio-tungstenite`, and with them certificate bundles whose licence `deny.toml` refuses (checked 2026-12-23) | Compiled in, over a transport the node supplies once the client can take one, which also clears the licence |

So the rule for a built-in driver is the contract, the shared base and the acceptance suite, with no access to the database, the point table or command authority except through the contract.

### Compared with drivers inside a BMS

|  | The studied BMS, as the [coexistence note](bms-coexistence.md) calls it | Kelva |
| --- | --- | --- |
| Unit | A module inside the BMS’s own process | A crate in the node, or later a WebAssembly file in a locked process beside it |
| Reach | The BMS’s object model and, with granted permissions, the host | Only the devices on its network row, through a gate in the node |
| Framework | Base classes for networks, devices, points, tuning and polling | One contract: network, device, point, with pacing, polling and health supplied by the node |
| Signing | Required, or becoming so | Required for a plugin outside development mode |
| Writes | The driver writes when its own copy of a point changes | The driver writes only when command authority calls it |

The biggest differences are reach and writes. The author of such a module has to get polling, tuning and write behaviour right. Here the node supplies them, so a new driver is mostly a codec and a register of what its device offers.

## Device discovery and point import

Import has four steps, and each one leaves a record. Nothing is read on a cycle and nothing is commandable because a scan found it.

1. **Scan.** A person with the Capture right ([settings-and-rights.md](settings-and-rights.md)) starts a scan with a stated scope; an agent proposes a scan plan (its scope, budget and time) and a person approves it, as for the toolbox's surveys ([device-onboarding.md](device-onboarding.md), design lead, 2026-12-21). The scope is the local network, one BACnet network number, an instance range, one address, one Haystack filter, or one Modbus unit id. A global BACnet Who-Is needs an explicit choice. Scans are paced by the network’s request budget and can be scheduled for quiet hours.
2. **Record.** The scan writes a discovery record per device: what was asked, what the device offered, what it refused and what failed. The four outcomes not asked, not offered, failed and withheld stay distinct, so a missing property is never mistaken for an absent one.
3. **Review.** The workspace shows candidate devices and points beside what the node already has. A person accepts devices and chooses points, singly, by filter or by a device profile. An agent may prepare the selection as a proposal; a person accepts it.
4. **Enable.** An accepted point, which has had its stable id since import, gets its settings and its enabled flag. Accepting a device and enabling a point are drafted changes of the `drivers` section, so they need Edit drafts and Publish, and the point is collected from the publish that enables it (AIO-897, AIO-898). Only enabled points are collected; a point that was imported and not enabled is a record and causes no traffic (owner decision 3).

### What a BACnet inventory brings

`Device::inventory` returns one record per object: name, description, units, state texts, number of states, whether it takes commands, relinquish default, COV increment, minimum and maximum present value, polarity, status flags, reliability, event state and the priority in control. A value of the wrong type is kept as a problem on its row and stays out of the record. One read of the whole object list ends after the longest time of one call, because an order may stand behind it. So a list that takes longer is read in pieces, several elements in one request, and one by one only from a device that refuses that. A read without an answer is repeated twice at most. An inventory that ends early gives no rows, and says how many objects it had read of how many and why it ended (design lead, 2026-12-23, AIO-646). It reads vendor, model and database revision again at its end, and gives no rows either when another device answered or the revision is new, because its rows would come from two states of the device or from two devices. A device with more objects than the limit is refused after the first question (design lead, 2026-12-27). The node copies these into the point row as device facts, each marked with the scan that read it.

### Device profiles

A device profile is a schema-checked text file that names a kind of device and says how its points are selected, named and typed. For Modbus it is the register map and is required, since the protocol describes nothing. For BACnet and Haystack it is optional and saves repeated review: thirty identical VAV controllers are imported with one profile and an exception list.

Profiles are data in the site’s configuration, shareable between sites. A profile proposes; the import still shows what will be created before it is accepted.

**One profile, one file** (owner, 2026-12-23, AIO-864). From v0.11.1 a person exports a profile as one file and imports it at another site, without waiting for the file packs of v0.17 (AIO-260). The file is the profile’s own text under the head that every exchange file has, its layout number and the node version ([configuration-identity.md](configuration-identity.md)). It holds no address, no site name and no credential. The import reads it as hostile input under the profile limits, in the parser child ([supervision-recovery.md](supervision-recovery.md), “Untrusted heavy work”), checks it against the schema, shows its digest, which covers the profile and not the head of the file, and puts it in a draft. Export needs the Export site configuration right and import the Edit drafts right ([settings-and-rights.md](settings-and-rights.md)). A profile of the same name with other content is shown as a difference and replaces nothing until a person accepts it. It creates no point. It carries no signature, so the screen shows who imported it and claims nothing about who wrote it. A pack carries the same file unchanged, so there is one format and one reader. The repository’s public folder of profiles, from v0.5.1, holds the same text (owner, 2026-12-23, AIO-1107; [driver-plugins.md](driver-plugins.md), “Upstream first”).

**How a profile enters a site before v0.11.1** (design lead, 2026-12-23). From v0.5.1 a profile enters a site as a naming rule does: as text on the Drivers pages (AIO-232), or through the operation behind them (AIO-887), into a `drivers` draft. That text is read in the parser child too (AIO-544). Until then the node file is the only way in (AIO-1330).

**What a profile can set, and what it cannot** (design lead, 2026-12-23). The schema is a closed list, and a file with any other field is refused whole.

- It may set what it is for (the maker, the model and how such a device is recognised), which objects to enable and, for each point, its name, kind, direction, unit, state texts, plausible range, poll class, stale-after time and COV increment. For a protocol that describes nothing, an entry also has the fields that the protocol’s own section names: for Modbus the largest gap that a read may span and the columns of `point_modbus`, but not the unit id, because a profile sets no device address, nor the accepted multiplier, which belongs to one device; for SNMP those of its note ([snmp-driver.md](snmp-driver.md), “Profiles: how MIBs become points”). It may ask for smaller requests than the node would send. A class in it is a proposed fact. Each protocol’s schema is closed in the same way.
- It sets no allow list entry, no command level, no limit on a command, no behaviour on loss, no network and no device address, no request budget and no timeout, and no request size above the site’s.
- **So it opens no way to a write, and the harm it can do is indirect.** A wrong unit, scale or word order gives a wrong value to a rule or a sequence, and a wrong class can keep a freeze protection point off the list that no agent grant may include. That point is still closed to agents until a person opens it ([command-authority.md](command-authority.md), “Points that agents keep off”). Where the device reports a unit and the profile says another, the point is an exception in the review and is not enabled until a person has chosen. A profile never changes the unit, kind or range of a point that is already enabled: it shows a difference.
- **A review looks first** at unit, scale, range and class, and at every point whose class protects something. That holds for a profile in the public folder and for one a person imports.
- One that puts every point in the fast class meets the request budget like any plan: the publish is refused above 100 %.

A profile has at most 256 KiB and 2,000 entries (guesses). It is kept as one record for the profile itself and one for each entry, because a record of a section has at most 64 KiB ([configuration-identity.md](configuration-identity.md)). A profile has an id of its own, and an entry is `<profile>/n`, so all entries of one profile stand in one part and the profiles of a site spread over the parts ([data-and-service-patterns.md](data-and-service-patterns.md)).

### Scanning again

A later scan of a known device produces a difference, not an overwrite: objects added, objects gone, names or units changed. Added objects become candidates. A changed name or unit is flagged on the point and on anything bound to it. An object that is gone marks its point as missing and its quality as down; the point row stays, so history and bindings keep their reference.

A BMS can renumber the objects of its BACnet export when someone edits the export. When object identifiers move but names match, the node proposes a rematch by name. It never applies one by itself.

### With AI off and with AI on

With AI off, import is scan, filter, profile and review by a person. With AI on, an agent may propose which points to import, their kinds and units, and candidate bindings to equipment. The node checks each proposal against the device facts and a person confirms. An agent at level 4 with the Publish right may accept a device and enable points itself, in a draft it wrote (owner, 2026-12-21, AIO-894; [agent-tools.md](agent-tools.md), “Publishing”).

## The point database

The point database is a set of typed SQLite tables owned by `kelva-points`, the same crate that holds command authority’s ledger. Configuration is in SQLite. Current values are in memory. Samples over time belong to the history service.

### Tables

| Table | One row per | Main columns |
| --- | --- | --- |
| `network` | Way of reaching devices | driver, connection settings, request budget, default poll classes, enabled |
| `device` | Accepted device | network, protocol identity, vendor and model as read, last scan, overrides of the network defaults, enabled. Its physical place (a space and a free "mounted in" label, such as a panel) is a site model relation, `device_place`, changed through a draft ([site-model.md](site-model.md), [device-onboarding.md](device-onboarding.md)) |
| `point` | Accepted point, and from AIO-1301 on a published one, whose row no publish of the site touches | stable point id, source kind, device, name, kind, unit, whether a person stated that the device gives the value in this unit, direction, poll class, stale-after and the reason for a longer one, enabled, `retired_in` (the revision that took the point away; for a published point the head at the time when its key was left out) and the mark “missing at the device”, which the node itself writes. The lifecycle is read from these and is no column (“What a point is”). A published point has its publisher and its key in place of the device |
| `point_bacnet` | BACnet point | object type, object instance, property, array index, commandable as read, relinquish default as read, and the Trend Log object that logs it where one does (set by hand at review until the stack's inventory reports what each Trend Log logs, then proposed from it; read by device log backfill, [histories.md](histories.md)) |
| `point_haystack` | Haystack point | record id on the server, `cur`, `writable` and `his` markers as read |
| `point_modbus` | Modbus point | unit id, table, address, length (text only), data type, word order, byte order, scale, offset, scale register (kind, table, address, data type, both orders, not-available value, plausible range), accepted multiplier (empty until a person accepts one), not-available value, bit mask, plausible range (in the point’s unit, after scale and offset). Complete for reading; new at v0.11.1, before the first release, so it is part of the first frozen layout, and the columns a write needs come with a layout conversion at the minor version that adds writes |
| `discovery_record` | Scan of one device | scope asked, time, who started it, state (complete, or not read with the reason: scan stopped, device lost, budget spent, time over, device changed during the inventory), how many objects it had read of how many, rows offered, rows refused, rows failed; a record that is not complete offers no rows, so a device is complete or absent ([device-onboarding.md](device-onboarding.md)) |
| `device_fact` | Fact read from a device | point or device, property, value as read, the scan it came from |
| `binding` | Entry of an immutable binding revision (bn\_ id): one point used by one consumer | point id, consumer (deployment input, deployment output, fault rule input), conversion, promised refresh, maximum age, plausible range, reaction to a bad value (hold; for a sequence’s input also last good with a limit, or a fallback value) and who approved it, what the device’s fault flag does (hold by default, or pass, with a reason and who approved it, for a sequence as for a fault rule), what out of service does (pass by default, or hold), how the binding was made, by whom |

The protocol address lives in its own table per protocol, so each column is typed and checked. There is no free-form address string and no tag blob.

**The tables follow the head** (design lead, 2026-12-27, AIO-706). The newest site revision is the source, and these tables are a copy of it for its readers. One function fills them by difference: it writes the rows that differ, adds the missing ones, marks a field row that the head does not have with the revision that took it away (`retired_in`), and never deletes. A publish calls it in the transaction of the revision, and every start calls it on the head before anything reads the tables.

| At a start or a publish | What happens |
| --- | --- |
| The tables are as the head | Nothing is written. For 5,000 points the comparison took 8 ms in a trial |
| They are empty, and the head has points | Every row is written |
| A row is missing, differs, or is marked as retired although the head has it | It is written as the head has it. What the node itself wrote in it, such as “missing at the device”, stays, unless the device or the address in it changed: then the mark is taken off, because nobody has looked there yet |
| A field row that the head does not have | Retired, never deleted. A publish writes its own number into `retired_in`, and a start that of the head, because it knows no other |
| A row of another source kind | Not looked at. A publish that brings its id as a field point is refused. A start that finds its id among the field points of the head is refused as for a damaged table, and names the id |
| The head itself cannot be read | The start is refused before the tables are looked at, and nothing is written |
| The process ends in the middle | Tables and head are as they were before |
| A table cannot be read | The start is refused, as for any damaged table of the store |

There is no digest beside the tables that says they are right: in 3,000 random histories a start that trusted one kept every row that somebody had altered. The lifecycle of a point is worked out from the columns of its row and is no column of its own (“What a point is”).

### What a point is

- **Stable id.** Assigned at import and never reused; enabling is a flag, so proposed facts and matched BMS records can name a point that is not collected. Every point also has a source kind: field (from a device, the subject of this note), published (written by one named node service, with no command levels, AIO-194) or node-held (writable through command authority’s ledger only, AIO-165). All three share one pt\_ id space, one quality set and one history; only field points have a device and a protocol address. Everything else refers to it: bindings, history, alarms, grants, claims and the semantic model.
- **Kind.** Number, boolean, multistate or text. Fixed at enable, checked on every sample.
- **Unit.** One entry from a closed list, or none. Absolute and difference temperatures are different units. A sample is held in the point’s own unit; conversion happens at each binding, from the same closed list.
- **What the device says about its unit** is judged with each reading of a number, by “When a number is taken” below.
- **Direction.** Input, output or setpoint. This is a description for people and for binding checks. The right to command a point is command authority’s allow list, not this column.
- **Lifecycle** (design lead, 2026-12-27). A point is in one of five states, and each is read from its row: **retired** when `retired_in` has a number; otherwise **planned** when its declared record says that no scan has found it yet, from v0.7.1 on ([driver-model.md](driver-model.md), “Planned devices and points”); otherwise **disabled** when it is not enabled; otherwise **missing** when it has the mark “missing at the device”; otherwise **enabled**. A candidate is no state of a point: it is a row of a discovery record, and gets its point id when a person accepts it and it is imported. Retired points keep their id and their history.

The semantic model (AIO-9) is an overlay on this table. Equipment has points by reference to the point id. A point can exist, be collected and be trended with no equipment attached, and moving a value never needs the model.

### How a changed set of points is taken live

The points that the driver watches and those in the latest-value table change together, all or none (design lead, 2026-12-27, AIO-711; AIO-1317 connects it to a publish). The order matters, because the device can speak, fall silent or come back between any two steps:

1. The driver lets go of the points that are gone, disabled or read in another way, which means another object, property, kind, unit, scale or device, or a person's statement about the unit that is added or taken away. Nothing more comes for them, also not what was on its way.
2. The time is taken. Then the driver watches the points that are new, enabled or read in another way. When it refuses one, it watches the old ones again, and the table was not touched. If it cannot do that either, the points that it lost read down, and the driver part ends and is built again from the set that the table has.
3. The table's set is replaced whole, under the lock of its writer. A new point counts from the time of step 2 and not from that of the change. The driver says that a device is lost at the moment when it begins to watch, so a table that begins later would take that word for an old one, and the point would read “never read” while its device is down.
4. The stream of step 2 is read.

| What changes | What becomes of the value |
| --- | --- |
| Nothing, or only the name | It stays, and no read is missed |
| The range | It is judged again: outside the new range it is bad at once. A bad one stays bad until the next reading |
| The poll class or the stale-after | It stays, and no read is missed: the driver takes the new class over in step 2 without letting go of the point. Each poll class has a hub of its own, so the new hub watches it before the old one lets go. How long the value still counts as good is judged once at the change (AIO-713). One that is stale stays stale until the next reading |
| Object, property, kind, unit, scale or device, or a person's statement about the unit (`stated_unit`, AIO-633) that is added or taken away | Never read, or down when the device is lost, until the next reading |
| The point is disabled | It is gone. The word that the device is lost is kept |
| The point is enabled again, or new | Never read, or down |
| The point is retired | The table no longer knows it, and a rule that reads it holds with “no such point” |

**Claims on a point that the change takes away** (design lead, 2026-12-27; AIO-1317, v0.4). A claim is at a place: a device, an object and a level. The node ends every claim whose own point is no longer enabled at that place, also when another point has the place now: the point was disabled or retired, or has another object or device. A start does the same, so a crash between the publish and the release leaves no claim behind. A claim on a point that leaves the allow list is released at once, also when the driver refuses the set. Every other one ends once step 3 is done, because a set that the driver refuses leaves the point where it is. A claim on a device that the site no longer has stays open until the site has the device again, because the node has no way to it (AIO-589). The release goes to the old place, which the claim holds itself, and needs no watch there. Until it has ended, a new command to that point or to that place is refused with a typed error that names the claim. An allow list entry cannot name a point that is not enabled, so a publish that disables one takes its entry out as well or is refused.

A device or a network that is added, moved or taken away needs a start of the node until AIO-1318 (v0.5.1). A publish that changes one while the node runs is refused with that reason.

### Settings come down in layers

Poll classes, request budgets, timeouts and COV choices are set on the network, may be overridden on the device, and may be overridden again on the point. Most sites set them once per network.

### The value in memory

For every enabled point the point table holds the latest sample:

| Field | Meaning |
| --- | --- |
| value | Typed by the point’s kind, in the point’s unit |
| quality | ok, stale, bad, down, disabled or never read. “Fault” is kept for fault rules and cases (AIO-16) |
| flags | What the device says about the value: in alarm, fault, overridden, out of service |
| unit stated, not read | The node’s own mark and none of the flags: the device does not say its unit, and a person has stated it (“When a number is taken”; AIO-633) |
| source time | The node’s receive time, with the start counter and a sequence number. It is the time at which the answer arrived, which the driver reads from the clock port, so a sample that waits in a queue is as old as it is. The device’s own time, where the protocol gives one, is kept for logs only |
| age | From the node’s monotonic clock, so a clock change cannot make an old value look fresh |
| via | First read, notification, poll, check read, or read-back after a command. The last is what the driver read after a write, and it says nothing about how often the point is collected; the panel, history and the audit show it in those words (design lead, 2026-12-22, AIO-920) |
| reason | Why the quality is not ok, in the driver’s words |

Quality is the node’s judgement. Flags are the device’s statement. They are kept apart: a point can be ok in quality and overridden at the device, and a rule or a person needs to see both. The runtime’s input gate reads the device’s fault flag and holds the input by default (AIO-7); the point’s quality is unchanged by it. A BACnet object whose reliability is not good is reported the same way, through its fault flag.

A value that fails its kind check, falls outside the range the point declares, decodes to a value that is not a number, or is the one that the register map names as “not available” is given the quality bad, with its cause, and is not handed on as a value. The last good value stays beside it, marked as such and with its own age, for a person to see. Only a point whose quality is ok holds a value to act on. A Modbus measurement read with the wrong word order usually lands far outside its declared range, and that catches it; a register map entry without a declared range is flagged at import for that reason. A running total is different: any value from zero to its modulus is a possible reading, so a range catches nothing there, and “Modbus” states the two checks that do.

## Polling and COV

The node collects a point by subscription where the device takes one and by polling where it does not. The choice is made per point by the driver and reported, never assumed.

### Poll classes

A point’s refresh is a named class, not a number typed per point. The classes are data on the network row. The candidate defaults:

| Class | Refresh | Typical use |
| --- | --- | --- |
| Fast | 5 s | Inputs of an active sequence |
| Normal | 30 s | Operator views, fault rule inputs |
| Slow | 5 min | Setpoints, configuration values, energy counters |

The fastest refresh the node offers is 1 s, which is the floor in `bacnet-ops` and matches the shortest frame period of the runtime host. A consumer does not set a point’s class directly. The runtime host registers the refresh each admitted deployment needs and withdraws it at retirement; the point takes the fastest class any current consumer asks for and falls back when the need ends.

### BACnet

The driver uses the `bacnet-ops` watch hub, which already does most of the work:

- Each point is read once when it is added. One that asks for change of value is then subscribed for a finite lifetime (default 5 minutes, at most 8 hours) and renewed before it lapses. Subscriptions that never lapse are not used.
- A device that refuses COV is remembered and polled. A full subscription table is not a refusal: the point is polled and asked again after a backoff.
- Polled points of one device are read together in batched ReadPropertyMultiple requests, falling back to ReadProperty.
- **What a poll asks for.** The value and, beside a present value, the status flags and the unit, where the object type has Units. The unit comes with every poll and not only with the first read, because a number counts only in the unit that the device says, and a device whose units were changed need not say so anywhere else. One request holds at most 16 points and 32 properties: ten numbers with their unit, or 16 points without one. A notification brings no unit, so its value is judged by the unit of the last read, which each check read renews. A loop names its unit in another property, which is watched as a point of its own (design lead, 2026-12-27, AIO-767).
- A subscription that a device lost in a restart is made again as soon as the hub sees the restart, by the device’s restart time, and otherwise when the check read finds it silent.
- One object that never answers, or a request too large for the device, does not stop the other points: the hub finds the silent one, says so, and goes on reading the rest.
- One hub runs per settings group, so each poll class is one hub. A watch holds at most 4,096 points, so a large site uses several.
- A slower class has a request budget of its own inside the network’s, so a burst of its reads never makes a faster class late (AIO-189).

The node adds two rules on top:

- **The check read.** Every subscribed point is also read, every 5 minutes by default. A device can stop sending notifications without refusing anything, and silence then looks the same as a steady value. A value that a check read finds changed is taken at once. The point is told as silent, and polled for 5 minutes, only when the next read disagrees as well: a notification may cross one read (AIO-455).
- **A subscription budget per device.** Field controllers have small subscription tables, and a BMS may already hold most of the slots. The node takes at most a configured number of subscriptions per device, 16 by default, and polls the rest at their class. The hub’s own cap counts for one hub, and the points of a device sit in several, so the driver picks who gets a slot: the points that ask, by the shortest refresh a consumer needs and then by their id. A slot that is given up is free one lifetime later, because the device may hold the old subscription until then (design lead, 2026-12-27, AIO-455).

The node does not write COV\_Increment on a device it does not own. Where a finer increment is needed it uses SubscribeCOVProperty with its own increment if the device supports it, and polls otherwise.

### What the watch hub tells

The hub gives a state and a reason for each point. The driver makes of them what a point, its device and its network say (design lead, 2026-12-27, AIO-767). A state or reason that this version does not know never reads as good. Unreachable means that the device does not answer, whatever reason the point keeps, with three exceptions. The reasons “not for this point” and “no way known” have rows of their own. After a failed renewal the device stays as it was until a poll goes unanswered. The table describes the stack at the commit that AIO-766 will name. On its `dev` branch two parts of it were still missing on 2026-12-27: what it does with silence (rusty-bacnet #3188) and the proof of the instance (#3234). The driver does not go back to the hub before both are there.

| What the hub says | The point | The device |
| --- | --- | --- |
| The first read is under way | Never read | As it was |
| A value, by read, poll, check read or notification | A sample, with the time at which its answer arrived | Online |
| The device answers and this object does not | Down alone, “no answer” | Online |
| The device refuses this point | Down alone, with the device’s error | Online |
| A renewal of the subscription failed, whatever the error | Polled, “lease lapsed”. Its value gets older until the next poll brings one | As it was: this reason says nothing about the device |
| The request never left the node, or was given up there | Down, “driver failed”; “no route” when the node found no way to the address | As it was, or no route |
| The device does not answer | Down with its device | Offline |
| No router was ever known for its network, and the driver knew none before it opened the link again | Down, “no route” | No route |
| Another device answers at the address | Down, “replaced”, and no write goes there | Replaced |
| The device neither proves nor denies its instance | No value. Down, “cannot be read”, after as many polls in a row as make a device offline | As it was |
| The node’s own link failed or its receive side ended | Down, “driver failed” | Stays as it was last known |

Every point names an address and an instance, and with #3234 the stack gives a value only with the proof that this instance answered. The proof goes in the same request. A device without ReadPropertyMultiple is asked for it before the first and again after the last read of a poll, so there an exchange back and forth within one poll is not seen. A notification counts when it names this instance as its sender; a device whose notifications name another one is polled. The stack does not look for such a point at other addresses and does not say that it moved: a device at another address is silent at its old one. Finding it is the driver’s own search (“Replaced and moved devices”).

The hub says “no route” only while no way to the device was ever known. When a router that was there goes away, the hub goes on saying that the device does not answer. A link that is opened again starts with an empty table of routes, so the driver keeps, for each network, that a way was known since the node started: its silent devices then stay offline and do not turn to “no route”. That a router refuses the network is found by the driver, from the routers’ own messages (“Routes, and whose table” below).

### Many devices on one BACnet network

The v0.1 driver reads one device on its own network. From v0.3 Collect one network task collects every enabled device on its network, on the local link or behind a router (AIO-585). It is built on the watch hub, after the driver returns to it (owner decision on AIO-592, AIO-767), so the hub's per-device work is not written twice.

- **On the network, a device is its configured address.** In the site configuration it is its id, so an edit of the address makes no other device ([configuration-identity.md](configuration-identity.md), “Sections of the site configuration”). A device on the node's own network is its B/IP address and port. A device behind a router, such as an MS/TP station, is a network number and its MAC on that network. The stack's address rules hold: no broadcast or group form, no network 0 or 65535 for a routed device. The driver watches a device's points on a handle pinned to that address, never on one that follows an instance. An instance alone never chooses a device. Until following a move is built (AIO-768), an I-Am never moves a device to a new address. From then on a device that is followed is watched at the address where it was found, and the write gate compares with that address.
- **What happens to one device changes no other.** The hub runs one scheduler per device address, so each device has its own reads, misses, backoff and replaced state, and its own health: online, slow, offline, replaced, changed, back but not confirmed, moved, no route or disabled. Network health rolls up from them, and “back, not confirmed” makes no network degraded, because every value of such a device is good. The devices share only the network's request budget, and those on one network behind a router also the line to it, as below. A lost device spends its probes in that budget and nothing more, so the other devices read on time and their writes go out. Every sample carries its device, and a value from one device is never published for a point of another.
- **One device state across hubs.** One hub runs per settings group, so a device whose points sit in several poll classes has a scheduler in each hub, and the hubs can disagree for a while. The hubs know online, offline, replaced, and no route for a device to which no way was ever known. A route that a router refuses, slow, changed, “back, not confirmed” and moved are the driver’s own findings. A device that is disabled is disabled whatever the hubs say. Otherwise its state is the worst of them, in the order replaced, no route, offline, moved, changed, back but not confirmed, slow, online. Every other finding that holds is shown beside it, such as “changed” beside “moved”. “Moved” says that the device is followed at another address and answers there, so one that falls silent there too reads offline. One hub that finds another device at the address puts every point of the device down and refuses every write to it, whichever hub its points are in.
- **A silent link is opened again only when nobody answers.** A link can go deaf without an error. The driver closes and opens it when the last request to every device went unanswered, at most once in each longest wait between two looks, and with no order and no call of the driver under way. The hub’s own requests do not count, since with many silent devices one of them is nearly always out: they end with the link and are asked again. When every device that it asked within that wait is silent, it asks the others once each before it decides. What counts is that something answered, not a device’s state: a replaced device answers. With one device this is the rule of v0.2; judged by the states alone, one device that is off would restart the link of all the others, and a deaf link could stay unseen for hours (design lead, 2026-12-27, AIO-587).
- **Orders wait their turn.** An order is given up when its write would come later than half a request timeout after its read. So at most the request rate times the timeout, divided by four, begin at once on one network: 7 with the defaults, and at least one (AIO-587). Of the devices on one network behind a router one order begins at a time (AIO-588).
- **On each network behind a router, one request at a time.** The stack has one confirmed request out to a remote network through its router, whatever the number of devices there, and a request without an answer holds that line for a request timeout. So such a line carries as many requests as it has answers: about five a second when an answer takes 0.2 s, and none for 3 s after a silent device was asked. By the design of #3188 the stack's questions to silent devices and points there use at most a quarter of the line's time. The driver adds none of its own there but for the search for a moved device; a release that is due is an order and is still tried at the command path’s own pace. In the stack's model, with a poll every 5 s, a healthy device beside one that fell silent went 8 s without a value, beside five 19 s and beside ten 32 s, once. So a point polled every 5 s can turn stale once when about five or more devices on its network fall silent together, and it recovers with the next poll. Nothing more is told for it: an alarm keeps its state and is marked unknown, a fault rule is held and starts fresh, and the device stays online. The publish plan does not check this limit yet and says so (AIO-1337). A class that comes late on such a line is told like any other (design lead, 2026-12-27, AIO-588).
- **Routes, and whose table.** The driver's client learns which router serves a network only from the field port: the Who-Is-Router-To-Network it sends, which the gate lets out, and the I-Am-Router-To-Network answers it receives there. It does not share a table with the node's own router for routing sessions and tunnels, whose field port is a B/IP port of its own (remote-administration.md), so nothing that arrives from a service or tunnel port can teach the driver a route. On a hosted BACnet/SC network the driver takes a route only from the VMAC of the enrolment that lists that network, and alarms on any other (amended 2026-12-20, [sc-integration-hub.md](sc-integration-hub.md)). When no router is known (the hub's `Missing`), or a router answers with Reject-Message-To-Network for that network with reason 1 (no route to the network) or 2 (router busy), the device's points are down with `NoRoute`, never `NoAnswer`. Any other reason (message too long, unknown message type) is the failure of that one request. The driver hears these messages itself, because the hub does not pass them on. A router that only falls silent refuses nothing, so the devices behind it read offline (AIO-588). When the route returns, every point is read once before it is current again, as for a device that returns.
- **The write gate checks where a frame goes.** With one device on the link, the gate did not need to. With several, it holds at most one opening per device, and one device's opening never delays another's: an opening for a device that does not answer holds up only that device. An opening names the order's device and the port the frame must leave by, the field port. For a local device: its MAC on the link, and a network header with no destination network, so a frame for a station behind a local controller that is also a router never passes as one for the controller. For a routed device: the network number and MAC in the frame's network header, and the router MAC the driver's client held for that network when the gate opened. A write frame goes out only when all of these match. A broadcast write never goes out. A routed write is not sent when no router is known as the gate opens, or when the route changed between the opening and the frame; the next order asks again.
- **The node file lists the devices.** Each device has its id, its instance and either an address or a network number and MAC. Every point names its device. Two devices with one instance or one address are refused, and so are a point whose device is not in the file and two points on one property of one object of one device. Every local address is on loopback, or none is; a routed device counts with the network's own address for that rule. A file with any refusal is refused whole. Stored configuration replaces the file later. In v0.3 the file can also give a network or a device its own limits (AIO-550); until the operations for drafts arrive at v0.5.1 the file stays the author of devices and enabled points ([device-onboarding.md](device-onboarding.md), “Before the pages”).

Until the search for a moved device is built (AIO-768), a device that has moved reads as offline, or as replaced when another device answers at its old address.

### Haystack and Modbus

Haystack points are collected through a server watch, polled by the driver at the class’s refresh, with the watch’s lease renewed by the driver task. Modbus has no subscription: the driver groups registers that are adjacent in one table into one request, within the gap and length limits of the device profile, and reads each group at its class’s refresh. A point and its scale register are read in the same refresh. “Modbus” below says what happens when a device refuses a group.

### Staleness

Every point has a stale-after time, derived from how it is really collected: three refreshes for a polled point; for a subscribed one, two check periods and one request timeout, so one missed check read is not enough. It is never less than two refreshes and one request timeout, because a shorter one would not outlast one missed read; for a polled point that only counts for a class faster than 3 s. The derived value comes from the configured period, not from one that a slow device has stretched, so a point that is read too seldom is seen. A person may set a stricter one, down to the same least value (13 s for the class of 5 s and a timeout of 3 s), and a longer one only with a reason and their name (design lead, 2026-12-27, AIO-713). The derived value follows the way in which the point is collected now. What a person sets is held to the least value of the slowest way in which the point may be collected, so a point that asks for a subscription and is polled meanwhile never falls below it. When a slower class would leave a stricter value below the least one, the publish or the node file is refused and names the point. When it passes without a sample the quality becomes stale. A binding may ask for a stricter maximum age than the point’s own, never a looser one. If no class or subscription can meet the freshness a binding asks for, the binding is refused when it is made, not at run time. A polled input of a fault rule needs a poll period of at most a third of the shortest delay behind it and a stale-after shorter than that delay; the fault detection note has the rule.

**A change of the refresh while a value is there** (design lead, 2026-12-27, AIO-713). The point table keeps two moments: until when the reading that is there counts, good or bad, after which it is stale; and until when the last good value counted, which tells how long a silence was ([runtime-host.md](runtime-host.md), “Late and missed frames”). A good reading sets both and a bad one only the first. A change moves each of them once, as below. Every reading after it uses the new stale-after.

| At the change | It counts until |
| --- | --- |
| The value is stale already | It stays stale until the next reading. A slower class never wakes an old value |
| The new stale-after is longer | The arrival of the reading and the new stale-after |
| The new one is shorter | The change and the new stale-after, but never later than before the change |

The third row gives the faster collection time to bring its first reading. Counted from the arrival instead, a change from 30 s to 5 s made the value stale in 63 of 100 cases of a small model although every read was answered.

### Request budgets

Every request is paced. The BACnet driver uses two limits of `bacnet-ops`: a request rate for the whole network, and one outstanding confirmed request per device. A site sets the budget on the network row. The rates `bacnet-ops` offers for single network numbers behind a router are not used: while other requests wait, it does not keep them (rusty-bacnet #3237, 2026-12-27). They are planned as AIO-1337. The publish plan shows each changed network's request rate against its budget: it warns from 85 % and the publish is refused above 100 %, with no override ([driver-model.md](driver-model.md), “The node owns the budget”; owner, 2026-12-21, AIO-869). Slowing the lowest class first is only for load the plan could not foresee, such as a slow device, and it is reported with the numbers. The node never silently falls behind.

**Renewals go beside the rate.** The renewal of a subscription waits for the device's turn and takes no place of the rate, so the rate alone does not keep a network with subscriptions inside its budget. In a model of 100 devices with 12 subscriptions each, 1,200 in all, and a rate of 10 a second, a scan beside them brought the average to 14.9 a second. The driver therefore gives `bacnet-ops` the network's rate less what the renewals need, rounded down to whole requests, and the poll classes and orders reckon with this smaller rate. In the same model the average was then 10.0. On a network with a rate below 4 a second nothing is subscribed, because the rounding would take too much of it, and the points that ask are polled with that reason. The node promises the average and not each second: up to 19 requests began in one there, and up to 31 with other plans, never more than one at a device. The renewals of a network need at most half of its rate, which is 1,200 subscriptions at a rate of 10 and a lifetime of 5 minutes. A plan above that is refused with the error of the budget check, by `--check` and by a publish, which for a changed node file is the start, and a longer lifetime is the first way out. The lifetime is a field of the network in the site configuration, beside its budget. A network that is above it when the node starts, because a cost changed with a new version, is collected all the same and reads degraded ([driver-model.md](driver-model.md), “Requests, budgets and time”, names this exception). The stack will take renewals into the rate (rusty-bacnet #3241, no date), and above three quarters of it they would begin to come late. The driver then gives the stack the whole rate again, and the poll classes still leave out what the renewals need (design lead, 2026-12-27, AIO-455).

After a start the driver adds the points that a consumer needs first, and the others when each of those is read, down or bad, after 60 s in any case. The first reads of the hub do the rest, inside the same budget, so there is no start-up read of its own kind. This needs first reads that go in batches, as polls do. On 2026-12-27 the stack read each new point with a request of its own (tried by its project), so 5,000 points took at least 500 s at 10 requests a second, longer than the 5 minutes that a program may wait. The change is planned there (rusty-bacnet #3254), and AIO-397 is not built before it is there. In a model with batches, 100 devices had 50 points each and the rate was 10 requests a second, so a device needed five requests of ten points: two in the class of 30 s, one of them for inputs, and three in the class of 5 minutes, one of them for inputs. The model counts the share of each class and not only the rate: the class of 5 minutes gets the 3 requests a second that the faster one leaves. Its 100 requests for inputs took 33 s, and its 300 took 100 s when all points were added at once. With a second request for inputs in that class, 200 in all, the last input was read after 73 s: 67 s at 3 a second, and 6 s more because the other points are added after 60 s and ask too. A point that asks for change of value still starts with requests of its own. So it is polled first like the others and moves to its subscription when the start-up read is over, as in a change of class. The subscriptions have a request budget of their own: what the poll classes leave of the rate, and at least one request a second, so that they also come to stand where the plan uses the whole budget. A class can come late by that one request a second until they do (design lead, 2026-12-27, AIO-397).

## How values reach the runtime host and the site model

Drivers write samples to one place, the point table, and every consumer reads from there. No consumer talks to a driver.

*Diagram: Values go through the point service, writes through command authority (data path · values up, writes down)*

Values flow up from drivers through the point service to every consumer. Writes flow down from command authority, the only holder of a driver’s write half. People and agents reach both through the API.

### The path of a sample

1. The driver receives a notification or a poll answer and turns it into a plain sample: point id, value, status, the read time from the clock port, the device’s own time where there is one, and how it came. The driver contract owns this type. A driver never sees the point table’s types (decided 2026-12-19, AIO-68).
2. The point service converts the sample, checks kind and range, sets the quality, and replaces the point’s entry in the latest-value table. A sample read before the one that is there is refused, so what is known of a point never goes back in time.
3. Then, still under the lock of the table’s writer, the change goes onto the sample stream, a bounded broadcast that history, alarms, the fault service and the API’s event stream read. Every change of what a reader of the table would see makes an entry (design lead, 2026-12-27, AIO-634): a reading that is taken in, good or bad; a point that goes down, alone or with its device; a down mark that ends, also by an answer that is not taken in; a point that is enabled, disabled, added, changed or retired; a stale-after that changes; and a loss of time that makes a value stale. The entry has the whole new state of the point, with the moment until which it counts, and says whether it brings a new reading. Only the passing of time makes none, because that moment tells it. A slow reader loses samples and is told how many; it never slows a driver. Every reader that judges state from the stream (alarms, demand monitoring, the fault service) re-reads the latest-value table when told of a loss and records the gap; history marks the gap.

**How a reader that judges or shows a state catches up** (design lead, 2026-12-27, AIO-634), at its first start and after a loss alike:

1. It takes the end of the stream as its place.
2. It reads the latest-value table.
3. It goes on from its place, and passes over an entry whose number is not higher than the one that the table gave for that point. It takes up a point that the table did not have only with the entry that adds it; otherwise an older entry would show a retired point again.

Every change has a number, taken under the writer’s lock, and the table keeps the number of each point’s last change. The order matters. A reader that reads the table first and then takes its place misses what changed in between for good, and one that leaves out the last rule goes back to an older value for a moment. The writer’s order matters too, because readers take no lock: with the stream written before the table, a reader can take its place behind a change, read the table before it has that change, and miss it for good. In a program with two readers and every kind of change, 11 of 3,000 runs ended with a wrong picture in that order, and none with the table first. With an entry only for some of the changes, about a quarter did.

History needs each reading and not the picture. So it does not go to the end of the stream: it goes on with the oldest entry that is still there ([histories.md](histories.md), “The path from driver to store”). It is told how many entries are gone and not whose, so it marks the gap on every series that it records. Before it goes on, it takes the state from the table of each point whose last change is older than that oldest entry. The others come with the entries that are left. Without this, the last recorded state of a point was wrong in 593 of 3,490 runs with a loss, and with the state of every point taken at once nearly every run had its samples out of order; this way none had either. An entry that brings no new reading is no second sample for it. The stream holds 8,192 entries, more than one read of all 5,000 points of the edge class. It is in memory only. A place names the start of the node, so one from an earlier start is told that it lost an unknown number of entries.

### When a number is taken

A point that declares a unit takes a number only when the unit of that number is known (design lead, 2026-12-27, AIO-631 and AIO-633). The value is kept in the point’s own unit, so there are two ways to know: the device says it, or a person has stated on the point that this device gives the value in the point’s unit.

| What the device says about the unit | Nobody stated it | Stated on the point |
| --- | --- | --- |
| The point’s unit | ok | ok, without the mark |
| The plain unit, such as °C, for a point that is a difference. Devices use it for setpoint adjustments | ok | ok, without the mark |
| The unit of a difference, for a point that is none | bad | bad |
| Another unit, or a code that the register does not have | bad | bad: the device contradicts the statement |
| The object has no such property, or the driver does not ask for one here | bad | ok, with the mark “unit stated, not read” |
| The protocol knows no units, so the unit comes from the accepted register map. BACnet never gives this answer | ok | ok, without the mark |
| Its answer about the unit was another refusal, passed over it, could not be decoded or was no unit | bad | bad |

Each reading is judged alone, because a device can be replaced or updated between two reads. So a device that begins to name its unit takes the mark away, and one that names another unit takes the value away. A value that is no number, and a point that declares no unit, need none of this; a statement on a point without a unit is refused. The statement belongs to the point and not to a binding: two bindings could state different things about one device.

**What a statement is about, and when it ends** (design lead, 2026-12-27, AIO-633). It is about the unit and the scale of the point, its device, its object and its property. It never holds for others:

- **In the node file it is the key of the unit itself:** `stated_unit` stands in place of `unit`, and a point with both is refused. So nobody can change the unit and leave the statement behind. The author of the file vouches for the whole entry, also when the object or the device in it changes. Who stated it, and when, is told by the revision that set the field.
- **In a draft (from v0.5.1)** a change of one of these five takes the statement out, unless the draft states it again. The plan says which.
- **Another device at the address** has to be confirmed by a person, who then answers for the statements about it too. A replaced device is confirmed by the publish of its new instance, which is a change of the device. The call that confirms a changed device names the points with a statement, and each is stated again or ends: the call publishes a revision that takes out those not stated again. One from the node file cannot be ended by a call, so confirming states it again (AIO-454).
- **The value that is there goes with each such change.** The point reads never read, or down while its device is lost, until the next reading (AIO-711).

### The boundary with the runtime host

This boundary is agreed with the runtime host note (AIO-7) and both notes carry it.

| Rule | Detail |
| --- | --- |
| The host never calls or subscribes to a driver | It samples the latest-value table at the start of each frame. There is no queue from a driver to the engine thread |
| What each input carries | Typed value in the point’s unit, quality (ok, stale, bad, down, disabled, never read), device flags kept apart from quality, the receive stamp (receive time, start counter, sequence number), and the monotonic receive time. Staleness is judged on the receive time |
| Who decides what | This layer decides when a point is stale and reports it. The host decides what a sequence or rule sees for an input that is not ok. The driver layer never substitutes a value |
| What the binding carries | Point id, unit and type conversion, the promised refresh, maximum age, a plausible range and the reaction to a bad value. The reaction is hold by default (owner decision on the runtime host note). Last good value with a limit, or a fallback value, applies only where the binding names it and records the person who approved it. A fault rule input offers hold only. The binding also carries the two settings for device flags (fault: hold by default; out of service: pass by default). The host executes these checks in its one input gate; the binding defines them. The binding’s plausible range may narrow the point’s declared range, never widen it |
| Maximum age | A binding may tighten the point’s limit and never loosen it. A freshness no class can meet is refused when the binding is made |
| Refresh | The host registers interest (point, needed refresh) when a deployment is admitted and withdraws it at retirement. The poll plan belongs to this layer |
| Coherence | There is no atomic read across points. Coherent means every input is within its maximum age at frame start |
| Addresses | A binding names a point id. Re-addressing a point keeps its bindings, and somebody has to look at them again, because another object can be another thing. A suspended binding reads as not ok, so the instance holds |
| Start | After node start every point is never read until a sample arrives, or is down once its device is found not to answer. An instance stays warming until each required input has been ok once, and is reported as unable to start after a time limit |
| Outputs | The host sends outputs to command authority as leased claims, to the divergence recorder in shadow, or to the fault service. Read backs return as ordinary points |
| Host values | The host publishes deployment outputs, instance state and host-provided inputs as published points (AIO-194) in the same table: one named publisher, no command levels, quality from “Published points” |

Frame periods come from a closed set of 1, 2, 5, 10, 15, 30 and 60 s, plus 150, 180 and 300 s for fault rules only (AIO-7 amendment). Nothing runs under 1 s in the first release, so the 1 s polling floor is enough.

### Published points

A published point has no device. One service of the node writes it (AIO-194 and AIO-1301; the rules here: design lead, 2026-12-27).

- **A handle for each run of the service.** The handle holds the pass of that run ([supervision-recovery.md](supervision-recovery.md)). The point table looks at the pass while it holds the lock under which it writes, and the supervisor closes the pass of the old run before it starts the new one. In v0.2 only the API has such a pass; AIO-1301 gives one to each run of a service. So a run that was given up and still goes on never puts a value over one of its successor. A look before the lock would let it.
- **What it gives:** a value, or bad with a reason. Stale, never read and disabled come from the point table, and a bad finding becomes stale like a good one. It also gives the time at which it found the value, by the boot clock, never a later one than now nor an earlier one than its last. A service that repeats an old finding with the time of now would hide that its source hangs.
- **How long it is good:** the service declares an age for each point and publishes at least every third of it, also when nothing changed.
- **Its id** is kept for the pair of publisher and key, so it stays over every start and every version of the service. A point that a service no longer publishes is retired, and its id is never given to another. When its key comes back, it has its old id.

| What happened to the service | What a reader sees |
| --- | --- |
| It has not published yet in this start of the node | never read |
| It runs and publishes in time | ok, or bad with its reason |
| It runs, but its source hangs or it says nothing | The last finding, until its declared age has passed since it was found, and stale from then on |
| It ended, crashed, was given up or is parked | The same |
| A new run has started and has published nothing yet | The same, with the last finding of the old run |
| A new run of it publishes | The value of the new run |
| The node started again | never read until the service publishes; the values are in memory only |

A write from anybody else is refused: another service, the command path, and the API.

### Units

The closed unit list and its conversion table live in `kelva-points`, since every consumer of a point needs them. A conversion is applied at the binding and in the workspace, and at the API only when the caller asks for a display value (decided in [units-locale-time.md](units-locale-time.md), owner question 1), never in the driver and never to the stored value. Absolute and difference temperatures do not convert into each other. Every stored number tied to a point (a sample, an alarm limit, a gate threshold, a node-held range, a schedule value) is stored in the point’s unit with the unit recorded; display units convert only at the API and the workspace.

### The site model

The site model reads from this layer in three ways and writes to it in none.

- **Device facts** feed the model’s proposals. A BACnet object’s name, units and device type are evidence for a point’s class, never a decision.
- **Bindings** connect a point id to a program input or output. The binder request is built from the model’s tables (AIO-61); the binder decides required inputs; a person may bind by hand where it refuses. Output decisions wait on the engine (OCE-1222), so until then every output binding is made or confirmed by a person.
- **Health** of devices and points is shown on the equipment they belong to.

A binding is checked when it is made: the point’s kind must fit, its unit must convert from the closed list, and for an output the point must be commandable as read from the device. A manual binding passes the same checks and records the person’s name.

### Binding by hand is the common path at first

The engine and library review of 2026-12-19 sets what the binder can do today, and the binding workflow is designed for it.

- **Fault rules.** At library `15707e3`, 30 of the library’s 137 fault rules have every input confirmed, 22 have an eligible plan, and the binder refuses 203 input uses. The later commit `37b6f1f4` has 41 eligible plans (see below). For most rules a person binds inputs by hand for some time, so the manual path is a first-class screen with search by device fact, kind and unit, not an exception dialog.
- **Outputs.** Output records carry a name and sometimes a unit. Every output binding in the first host version is made by a person, checked for kind, unit and commandability, and still needs the on-site test write.
- **Routine inputs.** Most of the nine unconfirmed routine inputs look like software values, with probably only two temperatures as site points. A program input may therefore bind to a host-published point or a fixed site value as well as a field point; the binding record says which.
- **Digests move.** Confirming a mapping in the library changes bundle bytes, so registry hashes and subject digests change while content ids do not. A binding refers to the program revision by its program key, the SHA-256 of its CXF source (AIO-17), with the content id as an attribute, and a manual binding is offered for replacement, never silently replaced, when the binder later decides that input.
- **Leverage crates.** `oce-bind` and its siblings sit outside the engine’s 1.0 freeze. The node pins one engine commit for the whole set and treats a binder upgrade like any engine upgrade.

When a point’s kind or unit changes on the device, or its device is replaced, every binding to it is suspended and listed for review. What that means for an input depends on the cause. For a point with another kind or unit, the input takes no value that does not fit, and a fault rule runs on. For a replaced or changed device, the input is not ok whatever value the point has, and a rule runs on and says that it cannot answer; how that ends is in “Replaced and moved devices”. A published change that affects which point an input should use is another case. It marks the binding for rebinding and does not silently move it, and a fault rule runs on with its results flagged (owner, 2026-12-19; [site-model.md](site-model.md), “How a change reaches running control”). Suspension and “needs rebinding” are runtime state on the deployment, never edits to the binding. A binding revision is a minted bn\_ id, immutable, holding the whole input map with each hand choice and who made it; the binder request digest is an attribute (AIO-17, AIO-31). Rebinding makes a new binding revision.

## The write path into command authority

A driver changes a device only when command authority calls its write half with a committed claim. The rules of the claim, the levels and how writes end are in the accepted command authority note; this section says what the driver does with them.

### What the driver does for one write

1. Receives `apply(claim)`: point id, value in the point’s unit, the device-side level (a BACnet priority, a Haystack level, or none) and a deadline.
2. Converts the value to the device’s type. A value the device’s type cannot hold is refused before anything is sent.
3. Sends one write. It does not send again after a timeout: the outcome is unknown, and the driver reads the point to find out.
4. Reads back and returns one of applied, shadowed (written, but a stronger slot is in control), refused by the device, or failed, with what it read.
5. Publishes the read back as an ordinary sample that came by read-back, a test write's included, so the point table shows the new value without waiting for the next poll.

The driver writes only when the value differs from what it last confirmed at that slot, so a sequence renewing its lease every frame causes no traffic.

### By protocol

| Protocol | Apply | Release | Inspect |
| --- | --- | --- | --- |
| BACnet | WriteProperty at the claim’s priority, through `Device::write` | Read the slot; write NULL only if it still holds the node’s value; read back | `Device::priority_array`: sixteen slots, the slot in control, relinquish default, present value |
| Haystack | `pointWrite` at the mapped level with the node’s name as `who` | `pointWrite` of null at the same level, after reading the write array | The point’s write array |
| Modbus, and every other virtual array (a BACnet property with no priority array, OPC UA, readable KNX, MQTT with a state topic, echoed Sparkplug) | Write the value the virtual array resolved to, only if the device holds one of the node’s values; a mask write for packed bits | The same write of the new resolved value: the next slot or the relinquish default; nothing when the point has no relinquish default | Read the value; command authority adds its virtual array |

`bacnet-ops` refuses priorities 1, 2, 5 and 6 by default through its write policy. The node keeps 1, 2 and 6 refused. It keeps 5 refused too, except on each device where the slot survey shows slot 5 unused and the site maps Emergency to it; the shipped default for Emergency is 7 (decided 2026-12-19, command authority). Its `relinquish` writes NULL without reading first, so the read before release is composed in the driver. Telling the node’s own command from another writer’s at the same priority needs the value source properties (RB-3123).

### What a driver refuses to do

The driver has no call for these, whoever asks: writing device configuration (COV\_Increment, units, limits) and writes to any property other than the one named on the point row. Two exceptions exist, and both are calls that only command authority makes:

- **Device actions.** The write half gains one one-shot call for each device action in the rights register's “Each device action” row ([settings-and-rights.md](settings-and-rights.md), “The rights register”). That row owns the list, communication control among it, and this note does not repeat it. Each has its own right, is audited, is read back where the protocol allows, and is off by default per network or device ([command-authority.md](command-authority.md), “One path, checked by the build”; AIO-15).
- **Engineering writes.** Engineering mode's writes of other writable properties, objects and files, under the Engineering write right ([remote-administration.md](remote-administration.md), “Toolbox engineering mode”). They are off by default and enabled like a device action: by an Administrator, per network or device, and per device only at a site with a BMS. That section also says which device actions need engineering mode and which need only their own right.

The build lint that keeps every device-changing call in one module is written from those two lists.

### The on-site test write

Before automation or an agent may command a point, a person runs a test write on site. The driver performs it as an ordinary claim at the Operator level with a short expiry: inspect, apply, read back, release, read back. Command authority records the result on the point’s allow-list entry. The release must return the point to what its priority array then resolves to, read back: on a device array, the device’s lower slots or its own relinquish default; on a virtual array, the next node claim or the relinquish default, which the person sees before the test because it may differ from the value the device held before. On a virtual array with no relinquish default the test is two claims, the test value and then the value read before the test, each read back; the release then writes nothing and the point is “left at” its earlier value, which passes. A point whose release does not reach that state fails the test (AIO-817).

Where a field schedule or another writer holds the Operator level’s slot on the point, the test is not offered: every node level below that slot would be shadowed while it holds a value, so automation could never take effect there. The point stays unqualified with that reason, and the way forward is a person’s: have the controller’s owner move the field schedule’s Priority\_For\_Writing below every node level (16), or change the other writer. The node does not edit Priority\_For\_Writing in the first release (schedules-calendars.md).

## Beside an existing BMS on the same BACnet network

At the site this design aims at, a BMS is already the BACnet client of every controller. The node arrives second and must not degrade what works. These rules are defaults a site can relax per network, never silently.

### Joining the network

- **A unique device instance, checked.** The node’s own Device object instance is configured, and the node sends a Who-Is for it before it goes online. If another device answers, the node does not announce itself and serves nothing on that network, and it raises a device event; its own reading goes on (AIO-191; corrected 2026-12-26, this line said that the network does not start). If the one that answers is a node of the same site, a node that starts also commands nothing and releases nothing until an administrator confirms ([configuration-identity.md](configuration-identity.md), “A store that starts in another box”; AIO-1275).
- **Foreign device, not a second BBMD.** On a routed IP site the node registers as a foreign device with the existing BBMD. It does not act as a BBMD or a router unless a person turns that on.
- **A minimal device.** The node answers as a BACnet device with a Device object and what a client needs to receive notifications. It serves none of its points in the first release (owner decision 5); serving them, and the Load Control object that demand response needs later, are designed with the coexistence note (AIO-19).
- **No MS/TP in the first release.** The node reaches MS/TP devices through the routers already on site. It does not take a serial port on a trunk. A serial port on a trunk comes in a later release (owner decision 2).

### Sharing the devices

- **Paced requests.** One outstanding request per device, a rate per network, and a global rate, all set low by default. The first full inventory of a site is spread over time.
- **Few subscriptions.** The per-device subscription budget above. A full table is met with polling, not retries.
- **Scoped scans.** Discovery uses instance ranges and network numbers. A global Who-Is is a deliberate act.
- **Nothing that changes a device’s behaviour by itself.** No configuration writes, other than a person's device action or engineering write. At a site with a BMS every device action and every engineering write stays off unless an Administrator enables it for that one device.
- **Its own subscriber process identifiers.** The hub takes a range clear of the small numbers other clients tend to use, so cancelling its own subscription cannot cancel another client’s.

### Reading the BMS itself

A BMS’s BACnet export shows as one device with many objects. The node treats it as any device, with three cautions. The object list can be large, so inventory is batched and paced. The values are the BMS’s copies, so each carries the BMS’s own polling delay on top of the node’s. Object identifiers can change when the export is edited, so rescans propose rematches by name.

The same physical point can be reachable twice: directly on its controller and through the BMS’s export, or through its Haystack server. The node flags two enabled points that resolve to the same source, and one of them is marked the authority. The direct path to the controller is the authority wherever the controller is reachable on BACnet; the BMS is used for points that exist only there (owner decision 1).

### Writing where the BMS also writes

Command authority’s rules apply unchanged: the site’s level table maps each node level to its own slot and is confirmed on site before any write; the node never writes into a slot that holds another writer’s value and never fights for one. The driver’s contribution is the inspect call before every first write and every release, and the read back after.

A BMS that commands the same point may show the node’s write as a changed input, and may raise an override alarm of its own. That effect is site specific and is part of the on-site test write.

## Health and offline handling

Health is kept at three levels, and the lower levels roll up. A lost device shows as a quality change on its points within a bounded time, which is the point’s stale-after at the latest.

| Level | States | Set by |
| --- | --- | --- |
| Network | starting, up, degraded, down, disabled | The driver task: socket or connection state, restart count, budget pressure |
| Device | online, slow, offline, replaced, changed, moved, no route, disabled | Answers and timeouts, the device’s own identity when asked |
| Point | The quality on its latest sample | The point service, from samples, check reads and stale-after |

### When a device stops answering

1. Its points keep their last value and become stale when their stale-after passes. The value is never cleared and never refreshed by guesswork.
2. With #3188 the stack asks the device a small question when a poll goes unanswered. The node sets it to two questions, one after the other; the stack’s own default is one. When these go unanswered as well, the device is offline and every point on it is down, with the reason: 9 seconds after the poll with a request timeout of 3 s, however many points it has. That holds when few devices fall silent at once, because each of the three requests also waits for its place in the network’s rate. In a small model 30 devices behind a switch that failed were all offline after 10 s at 10 requests a second and after 28 s at 3, and 100 after 28 s and 98 s. Behind a router the three requests wait in one line with those to the other devices there. In models one silent device took 14 to 17 seconds, the last of ten that fell silent together 93, and the last of 30 on a line that was cut about 5 minutes. Until then its points go stale by their own stale-after, so none of them reads better than it is. A point that alone has no answer is down alone, and its device stays online.
3. The driver backs off, up to its longest wait between two looks (one minute by default). Once in each such wait it also looks where the device’s instance went (AIO-768).
4. One event goes to the alarm service for the device, not one per point. Flapping is damped there (AIO-10).
5. Command authority is told. Claims on that device are marked unconfirmed; what the outputs do is each point’s behaviour on loss, set in the command authority note.

### When it comes back

On the node's own network a silent device is asked again within the longest wait between two looks. Behind a router, with #3188, the silent ones take turns, so with ten of them each is asked about every two minutes. The first that answers ends the long waits of the others there: in the stack's model 30 devices were back 27 s after a line was repaired. The driver reads each point once before calling it ok, renews subscriptions at the limits’ pace, and reports the device online. Command authority then checks every claim on that device against what the device holds, as it does at node start. A restart seen through the device’s restart time counts as a return even if no request was missed: any other time than the one known is a restart, earlier or later, and the command path looks at the claims on that device at once. An announcement of the device alone is only a hint, and starts a check (design lead, 2026-12-27, AIO-445).

### Replaced and moved devices

The node keeps four cases apart and visible. It keeps one row for each device with the identity it knows (instance, vendor, model), what it found instead, and the last database revision and restart time. One check reads them: when the device is first read after a start, when it comes back or restarts, after an announcement, and once an hour. A property that a device gave before and does not give now decides nothing (AIO-445). After a start and after a return, automation writes wait until this check was made. The first read of an automation order also asks for vendor and model where the device takes several properties in one request, and the order is not sent when they are not the known ones. So a swap for another model that no poll missed meets no such write; on other devices it is seen after an hour at most (AIO-454).

- **Moved.** The same device instance answers at a new address. Until AIO-768 the device reads as offline, or as replaced. From then the driver looks for a device that is offline or replaced, once in each longest wait, with one Who-Is for exactly its instance on the device’s own network, never a global one, and an identity read of each address that answered. A device that went to another network is not found: it stays offline, and a person enters its new address. It follows when the configured address does not answer as the device, and in two looks in a row exactly one other address does, with the same vendor and model. With two or more it follows none. A person is told in both cases. A device that is followed reads “moved”, with both addresses. The driver goes on looking at the configured address and goes back to it when the device answers there again. It goes back after two looks that agree. Automation writes then wait as for a known device that is back. What it follows can also be a copy: a controller loaded with the same program and instance answers elsewhere while the right one is off, and nothing on the network tells the two apart. So a followed device is read, and automation writes to it wait until a person publishes its address (design lead, 2026-12-27, AIO-768). The configured address changes only by that publish. Behind a router the search sends no confirmed request until another address has answered the Who-Is, and one search runs at a time for each remote network, because each unanswered read holds the line for all devices there.
- **Replaced: another device answers at the known address.** Every point of the device goes down with the cause “replaced”, until the right device answers again or a person confirms the new one (decided by the owner, 2026-12-19). A value from another device is not a reading of this one. Every write to the device is refused, a person’s included, because it would land on the wrong device. One alarm for the device, “another device answers at this address”, names both identities.
- **Changed: the same instance answers with a different vendor or model.** Reads continue with the points flagged “device changed”, so a firmware update that renames the model does not blank them (owner, 2026-12-19, confirmed 2026-12-22, AIO-445).
- **Objects changed: the device’s database revision is new, and vendor and model are the same.** The node reads every watched point of the device again at once. The device is not replaced and nothing is suspended for it; a point whose kind or unit changed follows its own rule above.

For a replaced and for a changed device, bindings and automation writes are suspended until a person confirms the device. When the known device answers again, reading resumes by itself: its points come back and its bindings act again. Automation still writes nothing to it until a person confirms (owner, 2026-12-27; before, bindings waited for the person too). The mark on the device’s row is the one place that says so, and it outlives a start, a silence and any other device (AIO-454). That a device is followed is such a mark too, so a start in between does not end the wait:

| The device | Its points | A binding fed by it | A person’s write | An automation write |
| --- | --- | --- | --- | --- |
| Changed | Read on, flagged | Held, “device changed” | Goes out | Refused; an open claim is not renewed and may be released |
| Replaced | Down | Held | Refused | Refused; an open claim is unconfirmed, and nothing is sent |
| The known one is back after any other row, and nobody has confirmed yet: “back, not confirmed” | As read | Acts | Goes out | Refused; an open claim is not renewed and may be released |
| Followed at another address (AIO-768) | As read | Acts | Goes to that address | Refused; an open claim is not renewed and may be released |

Held means that the input is not ok, whatever value the point has, and that a rule runs on and says that it cannot answer.

Where two rows fit, the stricter cell counts and both states are shown. Following a replaced device ends the mark “replaced”, but not the wait of automation.

Nothing that is found or released at the followed address ends a claim that was written at the configured one, and its values stay the node’s. It is decided when the device answers at its configured address, or when a person publishes the new one. The other way round nothing can be proved: when what was followed was a copy, a value that a person wrote there stays in the copy. So the event that the driver went back names the points that were written while it followed, with the address (design lead, 2026-12-27, AIO-454, AIO-768).

A changed device, and the known one that is back, are confirmed by a person’s call, which reads the device once itself and refuses when it is no longer what the person looked at. A replaced one is confirmed by the publish of the instance that answers now, because the node reads only the instance that it is configured to read, and a followed one by the publish of its address. An agent confirms none of them. The call needs the Publish right, the one that accepts a device ([settings-and-rights.md](settings-and-rights.md)), and its operation comes with v0.5.1 Faults. Until then a firmware update that renames the model would hold a rule for good. The way out is a new id for the device in the node file: the node then takes it as a device that it does not know yet, and the points keep their ids. That has a price: each of the device’s points names the new id, the node starts again, the rules on them start fresh, and its commandable points owe a new test write.

Confirming another device or a changed one also asks for a new on-site test write of its commandable points (owner decision 4) and closes them to agents until an Administrator opens them again ([command-authority.md](command-authority.md), “Points that agents keep off”). It also asks for the statements about units again (“What a statement is about, and when it ends”). The known device that is back, and the same device at a new address, owe neither.

### The node’s own failures

- **Driver task crash.** The supervisor restarts it and marks its points down, “driver failed”. A driver that hangs and says nothing leaves them to go stale by time.
- **The link stops receiving.** When the BACnet stack says its receive side ended and nobody asked for it (the link failed, or the client's own task ended; RB-3147), the supervisor rebuilds the network's client with the same backoff as a crash. Open requests fail at once instead of waiting out their timeouts, and the points are down, “driver failed”, until each is read again. An end the node asked for is not a failure: stopping or disabling a network, or closing a router or link the node owns, starts no rebuild.
- **Node restart.** Every point starts as never read. Nothing is restored from disk as a current value. A point whose device does not answer goes from never read to down, with the reason and no value.
- **Clock change.** Ages use the monotonic clock, so stepping the wall clock never makes a value look fresh. A forward jump beyond the lost time limit (a site setting, 2 seconds by default) that the monotonic clock did not see is possible lost time, as after a hypervisor pause: every age is then unknown, and every point is stale until it is read again, by a read made after the loss was reported (AIO-405; the runtime host note, “Late and missed frames”).
- **Overload.** When the request budget cannot carry the plan, the slow class is stretched first. The network reads degraded once a class is later than one and a half of its period, and says which and how late. A device is slow only when its own regular reads took longer than their period three times in a row, without the time that they waited for the budget (AIO-190).

### What a person sees

Each network, device and point has a status page with the last successful exchange, the collection method in use and why (for example polled because the subscription table was full), request counts, error counts and round-trip times. The same facts are in the API, so an agent diagnoses with the data an integrator would use.

## Haystack and Modbus specifics

### Haystack

The Haystack driver is a client of a Haystack server, often a BMS with a Haystack module. A network is one server connection with its credentials. A device is the server, or a `connRef` group where the server exposes its own connectors. Points come from a filter read, and the server’s tags are kept as device facts.

- The client leaves reconnection, watch renewal and retry to its caller, so the driver task owns all three and reports each as health.
- Tags from the server are evidence for the site model, on the same terms as a BACnet object name. They are never copied into the model as decisions.
- A point read through Haystack from a BMS is the BMS’s copy, with the same caution on delay as its BACnet export.
- Credentials are stored by the configuration service (AIO-17), never in the point tables.

### Modbus

Modbus describes nothing, so every Modbus point comes from a register map in a device profile. The map states table, address, data type, word order, byte order and a plausible range for each point and, where it applies, the length of a text, a scale and offset, a scale register, a not-available value and a bit mask. Tables, types and orders are spelled as the stack spells them (`holding_register`, `u32`, `low_word_first`), and the driver module runs the stack’s own check of each point at import.

- **Addresses are written one way.** The profile uses zero-based protocol addresses with the table named, and the workspace shows the conventional numbered form beside it. The off-by-one mistake is caught at the keyboard, not on site.
- **Decoding is checked.** A profile entry without a plausible range is flagged. A value outside its range has the quality bad. The stack owns typed decoding: the driver passes the type and the orders and checks the result, and the node writes no decoder of its own.
- **Neither order has a default** (design lead, 2026-12-23). Every entry in a register table states its word order and its byte order, also for a single register, because the stack refuses an entry without them and a guess would be the very mistake that no range catches. An integer without a scale that the contract’s number cannot hold exactly is bad, never rounded; a scaled one is computed in 64-bit floating point.
- **A scale can stand in a register of its own** (design lead, 2026-12-23). Some devices report a raw number and put its power of ten, or a current transformer ratio, in another register. The entry names that register, in the same unit as its point, and its kind.
  - **What counts as a scale.** A power of ten is a whole number from -10 to 10. A multiplier is finite, above 0 and inside the range that the entry gives the register; an entry for a multiplier without that range is flagged like one without a plausible range. The driver decodes the scale register as a point of its own before the stack applies it, so a scale that was not read, that the entry marks as not available or that breaks these limits makes the point bad with the cause “no valid scale”. An older scale is never used.
  - **One refresh.** The value and its scale are read in the same refresh, in one request where the limits allow it. Where they come in two, a scale that differs from the last refresh makes the point bad for this one, since the device may have moved it in between. The value is read first and its scale after it. Where the grouping cannot give that order, the scale register is read once more at the end, and that reading counts. The other way round, a scale that moves between the two would leave a value that is wrong by a power of ten and looks good. The first refresh after a start counts as one that differs.
  - **A multiplier is a fact that a person accepts** (build lead’s recommendation, 2026-12-23). The accepted value is part of the point (`point_modbus`), so it holds across a restart. Until a person has accepted one, the field is empty and the point is bad with the cause “no multiplier accepted yet”, with the value read shown. The review reads the register once, where the device answers. An agent may enable the point with the field empty; a draft that sets or changes the field, also on a new point, is a person’s to publish ([configuration-identity.md](configuration-identity.md), “Change classes”). While the register holds another value the point is bad with the cause “the multiplier changed”, with both values shown, until the register holds the accepted one again or a person accepts the new one through a draft like any change of a point. Anyone on the network can write a holding register, so a changed ratio must never reach a sequence as a number that looks right. Any publish that changes the accepted value, a rollback included, ends the sensor check and starts a new series epoch; the change in the register alone does neither, so a forged write cannot undo a check. A change of the scale register’s table, address, type, orders or kind empties the field, unless the same draft sets it. Two multipliers are the same when they differ by less than one part in a million (a guess), always measured against the accepted one, because 1.2 in a 32-bit register is not exactly 1.2.
  - **A power of ten may move**, because some devices move it in normal operation. The range and, for a running total, the highest plausible rate stand behind it. A change is counted and shown at the point and ends no sensor check.
  - A point scaled this way is in engineering units, so its binding records that the source’s multiplier is already applied ([metering-energy-emissions.md](metering-energy-emissions.md), “Multiplier, raw or applied”).
- **“Not available” is not a reading** (design lead, 2026-12-23). Many maps set one value aside for a quantity that the device does not measure. The entry names it as the raw number in the entry’s data type, compared after both orders and before mask, scale and offset; with a mask, the whole register is compared. That value makes the point bad with the cause “the device gives no value”. A floating-point value that is not a number is bad in the same way and needs no entry. The number is kept as text, as the map writes it, because the largest 64-bit numbers fit neither SQLite’s integer nor a JSON number that is read as a float.
- **A bit mask** is one run of neighbouring bits in one unsigned register. The stack also takes a mask over two or four registers. The profile does not, and a run that crosses from one register into the next is not supported; no map of ours has one, and a later masked write covers one register only.
- **A counter needs more than a range.** A running total read with its words swapped can still look like a total. Two checks catch it. The first is the sensor check of [engineering-commissioning.md](engineering-commissioning.md) (“Sensor checks”), with the meter’s own display as the instrument: the same record (`sk_`), right, local session and fresh read, and a tolerance for meter registers. There is no second mechanism. The second is the meter’s highest plausible rate, which bounds every rise. The energy ledger takes a register read over Modbus only when both are in place ([metering-energy-emissions.md](metering-energy-emissions.md), “A register read over Modbus”).
- **Gateways and serial lines.** A TCP gateway or a serial line is one network with one request at a time and a pause between requests set on the network row. Unit ids behind it are devices: 1 to 247, or 255 for a device that answers at its own IP address, and never 0, the broadcast address. The first release reads through TCP gateways and devices only; a serial line wired to the node comes later (owner, 2026-12-21).
- **Writes** come after the first release, which only reads Modbus (owner, 2026-12-21). Until then a Modbus point has no write half and nobody is offered a command on it; “Read only by structure” below says what holds that. When they come, command authority’s rules for a virtual array apply: write the resolved value only if the register holds one of the node’s values, fall to the next slot or the relinquish default on release, never replay after a timeout. A register with no read function cannot be made commandable. More rules come from the protocol and from the stack as it is (design lead, 2026-12-23; AIO-866):
  - **The stack never resends a write for the node.** It does not resend after a timeout, but with retries on it resends a write that the device refused with exception 6 (busy). So its retries are off and each write also carries the stack’s own “never repeat” mark. A second attempt is a new checked write that passes the gate again.
  - **“Not sent” is told apart from “no answer”.** A write whose sending never began is not sent, and the stack says so. A frame that the gate stopped was not sent either, whatever the stack says, because the stack counts an attempt from the moment it hands out the frame. A write that began and has no answer is unconfirmed: the node reads on the new connection and looks once more a little later. Until that second look no other value is written to the register ([command-authority.md](command-authority.md), “A write with no answer is unconfirmed, not failed, at first”). A gateway can hold the request for its serial line, so the second look waits longer than a gateway may hold one; AIO-866 sets that time.
  - **An exception is not always a refusal.** 1, 2, 3, 6 and 10 say that nothing was done. After 4, 5, 11 or any other code the write may have landed: it is unconfirmed, like one with no answer.
  - **A connection with an unanswered write is aborted, not closed.** After an ordinary close the operating system goes on delivering what was handed to it. In a test, a write was reported as timed out, the connection was closed, the network came back 2 seconds later and the device then received the write; with an abort it received nothing. So the shared base turns the abort on before it hands a write to the link, and off when the device’s answer has come; a timeout, a mismatch or a cancelled request is no answer. Set that early, it also holds when the task is cancelled or the process ends. **It takes back only what has not left the node.** A frame on its way, or held by a gateway, can still land, so the write stays unconfirmed until the second look. After a read the close is an ordinary one, because an abort that is lost leaves the device holding a dead connection. The same can happen after a write: until the device lets go of it, the claim stays unconfirmed or ending, and health says “the device took no connection”.
  - **A point with a scale register cannot be commanded** until AIO-866 says how its scale is held: the stack encodes with the scale that it read, so a forged one would make the node write a wrong number.
- **Discovery** is limited to probing a stated range of unit ids with one harmless read each. There is no point discovery.

**Read only by structure.** Five things hold it, the same way SNMP is held ([snmp-driver.md](snmp-driver.md)), so a mistake in one does not open a write:

- The Modbus manifest declares write model “none”, so no write half exists and conformance scenario 9 applies ([driver-model.md](driver-model.md)). It becomes “virtual array” in the change that adds writes.
- Only the driver module names the stack’s crates, and only an allowed list of their items, kept by a source check, which joins the hygiene part of `.agents/gate.sh` with the driver crate (AIO-863). The list names the client core, the registers crate, the `types` crate, and of the codec the four read requests, the device identification request and the answers to those five. The driver’s tests may also name the server core. The list leaves out every other request, the Tokio client, the pool and the transports.
- The client core has no write call to forbid: it sends the bytes it is given (tried at 28d8ce3, where it took a write request like any other). So one function in the driver module builds every request, from a closed type with those five kinds, and the codec’s write requests are disallowed in the root `clippy.toml`. The Tokio client, the pool and the transports are banned as dependencies in `deny.toml`. The TCP transport is allowed only under the stack’s server crate, for the bench, because its simulator uses it and `cargo deny` reads the dependencies of tests too. AIO-862 sets the names at the release it takes in.
- Only function codes 1 to 4 and the device identification read (43, type 14) leave the node. A manifest test proves the write model, and a bench test records every frame a simulated device receives through scan, enable, polling, errors and restart, and fails on any other code.
- The frame gate of the shared driver base decodes every request before it goes on the connection and refuses any other function code ([driver-model.md](driver-model.md), “The shared driver base”). It and the manifest’s “none” also hold when Modbus is tried as a plugin; the source checks do not.

**What a hostile or broken device can do.** Modbus TCP has no authentication, so a device, a gateway or anyone on its network can answer anything. The driver bounds what that costs:

- **Requests** ask for at most 125 registers or 2,000 bits, the protocol’s own limits; a profile may set a lower limit, never a higher one. Import refuses an entry whose length does not fit its data type, a bit mask on more than one register, and a profile over 256 KiB or 2,000 entries (guesses).
- **Answers** are checked against the request for transaction id, unit id, function code and exact byte count. An answer that fails one is dropped and counted in the network’s health, and never decoded. The stack’s client core makes these checks in its strict mode, which the driver always sets, and the driver’s tests prove them, so a later pin cannot lose one unseen. An answer with a transaction id that nobody waits for is dropped and counted, and the request under way goes on waiting inside its own timeout (design lead, 2026-12-23, as the stack does it). More than 16 such answers since the last good one (a guess) close the connection like any mismatch, also between two polls, so a device cannot keep the node decoding for nothing. The count is per connection and starts at 0 on each. A timeout during which one came counts as a mismatch for the three in a row below. Any other mismatch is handled like a timeout: the connection is closed and opened again under the rules below, because what follows on it cannot be trusted to line up. On a gateway the other units lose that moment and nothing else. Three mismatches in a row on one endpoint show “answers do not match the requests” in its health, with the unit that was asked.
- **Timeouts and late answers.** Each request has a timeout, 1 second by default, and the driver owns retries: the stack is set to one request in flight, its retries off and strict mode on. The timeout runs from the moment the frame was handed to the link. A read is not tried again inside its refresh; the next refresh is the retry. An answer that comes after its timeout must never be taken for the next request’s, so a timeout closes the connection, and the next request goes out on a new one after the pause plus one more timeout. One risk stays: a gateway that hands an old serial answer to the new connection, for the same unit and length and with a transaction id that matches. It can match because the stack’s client counts from 1 again on every connection; a start number that the host sets is asked for. A gateway that puts the new request’s id on an old answer would still pass. Only the range, the display check and the highest plausible rate stand behind that case.
- **Connections.** One per endpoint, opened again after 1 second, doubling to 5 minutes. Only a refused or lost connection doubles the wait, never one that the driver closed ([driver-model.md](driver-model.md), “A driver that closes its connection has not failed”). Many meters take only one or two connections, and a building management system (BMS) may hold them. “The device took no connection” is its own health reason, and the node never opens a second connection to win a place.
- **One silent unit must not take the gateway.** A timeout costs about 2 seconds of the endpoint’s time, 40 % of a 5 second poll. So after one timeout the driver skips that unit’s other requests until the next refresh. After three missed refreshes the unit is tried with one read every 30 seconds, or at its own poll class where that is slower, doubling to every 5 minutes, until it answers. Its points are down by then, by the ordinary staleness rule, and the other units keep their refresh.
- **What a gateway says about a unit.** Exception 6 (busy) is a missed refresh. Exceptions 10 (no path) and 11 (the target did not respond) are a miss of that unit, counted like a timeout with the gateway named as the witness. None of the three closes the connection, because the request was answered.
- **One missing register must not take its neighbours** (design lead, 2026-12-23). Some devices refuse a whole request that touches an address they do not have. The largest gap of a profile is 0 where it names none, so nothing that nobody asked for is read.
  - **Only exceptions 2 and 3 split a group.** 6, 10 and 11 never do, and any other is a miss of that group.
  - **A refused group is halved** between two points, and so on, until each part is read or is one point. The next halving goes out when the endpoint’s budget has room, at the latest at the next refresh. One missing register among 125 costs about 7 more requests in each refresh, not 124. Parts that were read stay as they are, and a value is never read in two requests. The split stays until it ends by the rule below, the points or the profile change or the driver starts again.
  - **A point refused alone** is down with the cause “the device refuses this address” and is asked again every 5 minutes. Until its part is read, a point keeps its last value and goes stale by the ordinary rule.
  - **A split ends by itself,** because a device may refuse everything while it starts. When a point that was refused alone is read again, the split of its group ends, and the next refresh asks for the whole group. When no part of a group could be read, its points are down and only the whole group is asked, every 5 minutes. When all parts are read, as after a start in the middle of the halving, the whole group is asked once every 5 minutes: an answer ends the split, and after another refusal the parts stay as they are, because some devices refuse only the size.
  - The plan counts whole groups. What a split adds is live load, like a timeout: health shows it, and it never refuses a publish. Where it takes the endpoint’s share above 100 %, the slowest class is stretched first and health says so, with the refused addresses (“The node’s own failures”, overload).
- **Budget.** The cost of a Modbus plan is time on the wire, because a gateway does one thing at a time: each request’s round trip plus the pause, over its refresh, summed as a share of the endpoint’s time. Until round trips are measured, the plan estimates them from the serial line speed set on the network row, or 300 ms where none is given (a guess); the default pause is 50 ms (a guess). The plan also sets aside one silent unit at 30 seconds, about 7 % of the endpoint’s time, and live timeouts are charged to the same share, so health shows what they cost. The 85 % warning and the refusal above 100 % apply to that share ([driver-model.md](driver-model.md), “Requests, budgets and time”).

Tests: truncated, oversized, wrong-unit and wrong-function answers; an answer after its timeout, with the next request asking for the same length; a mismatch on a gateway, with the other units read again on the new connection; a hostile profile; a device that takes no connection; one unit of three that goes silent, with the others’ refresh held; the three gateway exceptions; a group of 125 with one missing register, with the number of requests counted and the endpoint’s other units kept fresh; a device that refuses everything while it starts and then answers, from the first request on and in the middle of the halving, which is back at whole groups within 5 minutes; a device that refuses only the size of a group; a split that takes the share above 100 % while an unrelated change is published; a scale register that is not read, not available, 0, negative, out of its range, and moved between two requests, in both orders; a multiplier that nobody has accepted, one accepted as 1.2 and read as a 32-bit number, a rollback of an accepted one, and an agent’s draft that sets one on a new point, refused; a multiplier that changes while the driver runs, that changed while it was stopped, and that returns; a power of ten that moves; a not-available value; an entry with no order; an answer with an unknown transaction id, with the right one after it; 17 such answers during a request and between two polls, after which the next connection opens without a longer wait; a device that always answers with a wrong id; plans at 84 %, 85 % and 101 % through a gateway; and a counter with swapped words, failed by the sensor check and, with that check waived, caught at its first implausible rise. The well-behaved device needs no network: the stack’s server core answers a request in one call, so the conformance kit can run it on the paused clock. The hostile answers come from a scripted TCP peer of our own: a dev-only crate beside `kelva-bench-device` that sends exactly the bytes a test gives it and names no stack crate (AIO-863). Suite S8 uses the same peer.

## Options rejected

| Option | Why not |
| --- | --- |
| A new BACnet polling and subscription engine in the node | `bacnet-ops` already has one with restart, move and refusal handling and tests. Rebuilding it would copy its bugs back in |
| Drivers as separate processes on a message bus | One binary and no bus are decided. VOLTTRON’s process-per-agent model is the cautionary case |
| Points stored as tag dictionaries | Typed tables are decided. Tag blobs hide kind and unit errors until run time |
| Protocol address as the point’s identity | A re-exported BMS or a moved device would break every binding and split every history |
| Trusting COV alone | A silent subscription is indistinguishable from a steady value |
| Poll every imported point | A BMS export can hold thousands of objects; polling all of them by default loads the site for values nobody uses |
| Normalising every value to one unit system at ingest | It destroys what the device said and makes a wrong conversion invisible. Conversion at the binding keeps both |
| Letting the runtime ask a driver for a fresh value | It would put network time inside a control frame and break the one write path’s mirror on the read side |

## What this asks of the engine, library and drivers

These were filed on 2026-12-19 after the owner’s answers. Issues in `RB`, `OCE` and `OCL` are public and carry technical content only.

| Where | Ask | Status |
| --- | --- | --- |
| rusty-bacnet | Read who holds each priority slot (Value\_Source\_Array, Current\_Command\_Priority) through `bacnet-ops`, with guidance on releasing only one’s own value | Filed: RB-3123 |
| rusty-bacnet | An optional periodic read of subscribed points in the watch hub, reported as its own kind of sample | RB-3124, merged on its dev on 2026-12-21; reaches the node with the pin move of AIO-766 |
| rusty-bacnet | A cap on subscriptions taken per device, and a client COV increment for property subscriptions | RB-3125, merged on its dev on 2026-12-21; reaches the node with the pin move of AIO-766 |
| rusty-bacnet | One object that never answers, or a request too large for a device, must not stop the watch hub’s values for the other points of that request | Filed as #3188 (RB-3170); AIO-767 waits on it |
| rusty-bacnet | A point that names an address and an instance, with a value only when this instance is proven to have answered | Filed as #3234, not built on 2026-12-27; AIO-767 waits on it |
| rusty-bacnet | The first reads of polled points go in batches, as polls do | Planned as #3254, before #3234; AIO-397 waits on it |
| rusty-bacnet | Keep a host that supplies the I/O as a named user of the client core and COV upkeep | Comment on RB-2995 |
| rusty-modbus | Everything Modbus | “What Kelva needs from rusty-modbus” below is the one list |
| rusty-haystack | A client that takes a host-supplied HTTP client, with `reqwest` and `tokio-tungstenite` left out then (their certificate bundles fail the node's licence rule). The `Transport` trait of 0.10.1 is not enough: it works on whole grids, so the host would write sign-in, encoding and status handling again, and both libraries are still built in | The driver needs it (AIO-193). Sent to the stack’s design lead on 2026-12-23. Its [design note](https://github.com/jscott3201/rusty-haystack/blob/92d8048e579e3dcefa3fda255f6fa8e1d0e44f80/docs/design/host-http-client.md) was merged the same day, and it fits this driver. The note plans the errors, which say whether a request may have arrived, for its 0.11.0. The client itself is planned for 0.12.0, by the plan that the stack sent on 2026-12-23. Neither has a date. A host’s client must make five promises, or it gets plain reads only: no watches, no writes and no HTTP Basic sign-in. The node’s client is to make them ([threat-model.md](threat-model.md), F6) |
| rusty-haystack | Watch calls that follow Haystack 4: `watchDis`, a `lease` that is a number with a unit and `refresh` (H1 to H3 in [haxall-bench.md](haxall-bench.md)), then adding points to a watch and closing one over HTTP | The driver needs it (AIO-193). Sent on 2026-12-23 |
| rusty-haystack | An error that says what the server refused (today every error grid gives the same text); an ordinary `hisRead` reply in bounded batches; an ARM Linux test run; before Haystack writes, a `pointWrite` that takes `who` and `duration` (0.10.1 sends neither, and without the name another writer cannot see that the node holds the level), and a typed read of the write array with `val` and `who` | Wanted; the two write asks are needed before Haystack writes are built. Sent on 2026-12-23 |
| Engine | Binder decisions for outputs | Filed: OCE-1222 |
| Site model note | Binder request built from the site model, including how manual bindings and rebinding are stored | Filed: AIO-61 |
| All three stacks | One Rust toolchain floor for the node: the highest of the set. rusty-modbus needs 1.100 since its 0.2.0, above the node’s 1.99.1 | The node’s toolchain moves with the intake of rusty-modbus (AIO-862) |

The owner expects the Haystack stack to get a technical refresh, to match the work in rusty-bacnet. The Haystack asks above are inputs to that refresh, not separate work ahead of it, and the driver contract is the target the refresh can aim at. The refresh of rusty-modbus is under way.

The asks on RB-2995 and rusty-modbus #153 come from the plugin design pass of 2026-12-19: each stack’s client logic drivable by a host that supplies datagrams, streams and timers.

### What Kelva needs from rusty-modbus

This is the one list, with the reason for each need, so that the two projects can steer by it (design lead, 2026-12-23, AIO-862; the owner asked to check and track the changes of that project against our use case). A design pass or an issue that finds a new need adds a row here and nowhere else. Checked against `dev` at 28d8ce3 on 2026-12-23, by reading and with small tests against its crates.

| What we do with it | What it needs from the stack | State at 28d8ce3 |
| --- | --- | --- |
| Read energy meters, directly or behind a TCP gateway (v0.11.1) | Typed decoding with stated orders, a scale from another register, a not-available value, grouping ([#152](https://github.com/jscott3201/rusty-modbus/issues/152)) | On `dev` in `rusty-modbus-registers`, unreleased. Tried: it fits. It gives one “not available” for a marked value and for a missing or invalid scale, so the driver decodes the scale register by itself |
| Run the driver as one step function, with the node’s own connection, clock and frame gate | A client core with no I/O that checks every answer strictly, keeps one request in flight with a pause, and leaves retries to the host ([#153](https://github.com/jscott3201/rusty-modbus/issues/153)) | On `dev` in `rusty-modbus-core`, unreleased. Tried: it fits |
| The same, on a network where answers come late | A start for the transaction ids that the host sets, so that a new connection does not count from 1 again | Open ask. The driver works without it |
| Never send a write from a node that only reads | Requests of the client core that can only be reads. The planned read-only type is one of the Tokio client | Open ask. Until then our own closed type and the frame gate hold it |
| Read coils and discrete inputs of devices that fill a byte carelessly | The bits, with a mark, when the unused bits of the last byte are not zero. Today that answer is refused every time, so such points could never be read | Open ask, low: no such device is known to us yet |
| Prove the driver on the bench | A device double with several units that goes silent, answers slowly, returns exceptions, restarts and swaps its word order, on a paused clock ([#154](https://github.com/jscott3201/rusty-modbus/issues/154)) | In progress. At this commit a simulator serves one unit; several units behind one address are in the stack’s server crate |
| Pin one build | A release with the core and registers crates in it | Planned as 0.3.0, with no date. The node builds nothing for Modbus before v0.11.1, so nothing of ours waits today |
| Command a register, after the first release (AIO-866) | No resend of a write that the host did not ask for, and a plain answer to whether sending had begun | Both are there |
| The same, when the frame gate stops a frame | A way to give a frame back that the core handed out and that never left. Today the core counts it as begun, and the only call for it closes the connection | Open ask, for the writes. Until then the driver keeps its own mark |
| A serial line wired to the node, later | Framing from the pending request, a quiet time after a bad frame, adapters that echo, and a test on a real RS-485 line | Framing and quiet time are on `dev`; echo and hardware are planned after 0.3.0 |
| Toolbox tools and a tap, later (AIO-867) | Decoding of any frame, serial diagnostics limited to the sub-functions that only return data | The codec decodes them. Serial diagnostics also need a rule of their own in the frame gate, which today passes function codes 1 to 4 and 43/14 only. Tap, counters, outcome hook, probe and pool of its Tokio client are of no use to the node, whose base has its own; the owner dropped the ask for the outcome hook on 2026-12-23 (AIO-317) |

**What this means for their order of work.** The driver takes `types`, `codec`, `core` and `registers`. Of what 0.3.0 still lacks, only the controls of the device double and the release itself are ours. The changes to the Tokio client neither help nor hold us.

**What is not asked for.** Types that some meters use and no map of ours needs yet, such as decimal digits packed in a register or registers that count to 9,999, wait until a real register map needs one. Modbus over TLS and Modbus ASCII are in no plan of ours.

## Owner decisions needed

Each question went to the owner as one decision card with the recommendation, one at a time, in this order. All six are answered.

| # | Question | Recommendation | Status |
| --- | --- | --- | --- |
| 1 | At a site with a BMS, does the node read and command controllers directly, or through the BMS? | Directly wherever the controller is reachable on BACnet; through the BMS only for points that exist only there | Decided 2026-12-19, as recommended |
| 2 | Does the first release join MS/TP trunks itself? | No. Reach MS/TP through the routers on site; a serial port on a trunk comes later, after a passive listen and a person’s go-ahead | Decided 2026-12-19, as recommended |
| 3 | Is every imported point collected, or only the ones enabled? | Only enabled points. Import records everything a device offers; profiles and filters enable in bulk | Decided 2026-12-19, as recommended |
| 4 | When a device is replaced, do its bindings and automation writes carry on? | No. Bindings and automation writes are suspended until a person confirms the device. When another device answers at the known address, its points are down and every write is refused; when the same instance has a new vendor or model, reads continue and are flagged | Decided 2026-12-19, as recommended. Changed by the owner on the evening of 2026-12-19 for another device at the address; reads continued there before. Changed again on 2026-12-27: when the known device is back, its bindings act again by themselves, and only automation writes wait for a person |
| 5 | Does the node serve its own points as BACnet objects in the first release? | No. A minimal Device object only. A read-only mirror is designed with the BMS coexistence note (AIO-19) | Decided 2026-12-19, as recommended |
| 6 | How do other people add a driver in the first release? | As a Rust crate compiled into the node, with a simulator. Anything else connects from outside through the API. No plugin loader yet | Decided 2026-12-19: compiled-in crates in the first release, and the driver contract is designed now so that sandboxed plugins can follow. Added 2026-12-23: how they follow is decided in [driver-plugins.md](driver-plugins.md) |

## Amendments after the cross-feature reviews

Made on 2026-12-19, in place in the text above, by owner decision (fold the review corrections into the accepted notes). Sources: the command and safety review (C), the data flow review (DF) and the boundary items both reviews agreed. No owner decision of this note was changed.

1. pt\_ ids are minted at import; enable is a flag (DF4; AIO-109, AIO-201).
2. Three point source kinds in one id space: field, published (AIO-194) and writable node-held (AIO-165). Host outputs and host-provided inputs are published points (boundary items; DF13).
3. The quality state is “bad” with its cause; “fault” is kept for fault rules and cases; flags stay apart from quality (DF6, DF9; AIO-179).
4. Each sample carries the node’s receive time, the start counter and a sequence number; device time is for logs only (DF10; AIO-118).
5. Readers that judge state re-read the latest-value table after a stream overflow and record the gap (DF15; AIO-81, AIO-179).
6. Stored numbers tied to a point are in the point’s unit; display units only at the edge (DF11).
7. The binding range narrows the point range and never widens it; the host’s gate is the one gate (DF7).
8. Bindings cite the program key (SHA-256 of the CXF source); a binding revision is a minted, immutable bn\_ id; suspension and rebinding are runtime state (DF1, DF2; AIO-203).
9. Device actions (the list is the rights register's, “Each device action”) join the write half, held only by command authority, off by default and off at a site with a BMS unless enabled per device (C3; AIO-85, AIO-192). The note’s “a later feature brings its own design note” is met by command authority’s device action entry.
10. Fault rule frame periods also include 150, 180 and 300 s (AIO-7 amendment).
11. The binding carries what the device’s fault flag and out of service do to an input (design lead, 2026-12-19; AIO-7, AIO-69). A sequence’s binding may pass the fault flag too.
12. Another device at the known address takes the points down (owner, 2026-12-19; AIO-68), and no write goes to it, a person’s included (design lead; AIO-71). A change of the object list alone no longer counts as a replacement (design lead). How fresh a fault rule’s inputs must be is checked when the binding is made (AIO-189, AIO-208).

### Amendments after the engine team’s review

Made on 2026-12-19 from the engine lead’s review, checked against engine `707105d9` and library `86cc2ac`.

- **Bind request rows.** Engine #1237 is done (merged as #1254): an `oce/bind/v1` source row is now `[id, path, digest]`, and the earlier row with a commit is refused as malformed. The library’s pin (`2fc24871`, engine 0.12.0) predates it, so the node sees the new row only after the advance to the library release that carries engine 0.13.0 (AIO-283). Engine #1245 (schema and valid and invalid fixtures for a host-written request) is next in the engine queue; the node does not write its request encoder until it lands, then tests against those fixtures (AIO-204). How a host-provided input with no building point appears in a request is still open on the engine side.
- **Mapping confirmation.** Library #297 merged the procedure for confirming mappings one family at a time. At library `37b6f1f4`, 41 of its 137 rules have an eligible binding plan, up from 22 at `15707e3`. Each step changes bundle digests but not content ids; after a library advance the node re-runs the binder, and where a hand binding now has a binder plan it shows both for a person to choose. It never swaps a hand binding silently.
- **Occupancy.** Library review: AHU-0018 and AHU-0026 expect the host-evaluated schedule, not Brick’s effective occupied command (which includes overrides), so that input stays provisional and is bound to the node’s schedule point by hand. Time to next occupied stays positive while occupied (owner decision on AIO-56).

## Sources, and what was not checked

Read in code on 2026-12-19: `rusty-bacnet` at commit `f7b6df9` (0.16.0, MIT, toolchain 1.99.0) and `rusty-modbus` at commit `70c8e50` of `dev`. Nothing was compiled or run then. Read again on 2026-12-23 at `dev` 28d8ce3 (0.2.0 and what follows it; MIT OR Apache-2.0, Rust 1.100), and this time tried with small tests: the strict client core (timeout, wrong unit, function and length, unknown transaction id, exceptions, resending after exception 6), the registers crate (orders, scale register, not-available value, mask) and a `wasm32` build. The late write after a close was shown on Linux with a scripted peer and a network that dropped packets for 3 seconds.

Verified in `bacnet-ops`: discovery scopes (local, one network, global, directed, instance range) and router discovery; the inventory record’s fields; the watch hub’s lifetime (default 300 s, at most 28,800 s), default poll interval of 10 s with a floor of 1 s, the 4,096 point cap per watch, polling fallback on refusal and on a full table, renewal after a device restart, moved and replaced device handling, and its own subscriber process identifier range; request limits (global rate, one outstanding request per device, per-network rates, which are not always kept, see “Request budgets”); `write`, `relinquish`, `priority_array` and `preview_write`. A receive-only B/IP socket and a receive-only MS/TP serial mode exist in `bacnet-transport`.

Verified in `rusty-modbus` at 28d8ce3: what the list “What Kelva needs from rusty-modbus” says of each row. It has no poll scheduler, and none is asked for.

Verified in `rusty-haystack-client` 0.10.1 on 2026-12-23, by reading and with small tests against a local stub: what the grids of its watch and `pointWrite` calls hold, that an error grid gives one fixed text, and that `his_read_stream` refuses an ordinary reply. `point_write` always sends a level, so reading the write array takes the raw `call`. Nothing was run against a Haystack server.

Taken from earlier notes and not read again: the engine binder’s rules (sequence deployment note), command authority’s write and release rules.

Not checked:

- At f7b6df9 the watch hub’s settings showed no per-device subscription cap, client COV increment or periodic read of subscribed points. RB-3124 and RB-3125 added them; read in code at d43b24073 on 2026-12-23, not run. Which rusty-bacnet test suites run on ARM Linux was not read; its workflows do name ARM runners.
- How a real Haystack server answers a write, and a read of the write array.
- Foreign device registration from `bacnet-ops` end to end; the codec and core support it.
- How a BMS assigns and changes object identifiers in its BACnet export. The note’s caution comes from field experience and should be confirmed on a real BMS.
- Subscription table sizes of real field controllers. The default of 16 is a guess to be replaced by measurements at real sites.
- The poll class defaults (5 s, 30 s, 5 min) against a real site’s request budget.
- The text of the BACnet standard. Clause numbers quoted in the stack’s comments were not compared with it.
- For driver plugins: what was measured and what was not is in [driver-plugins.md](driver-plugins.md). The details of a BMS’s driver framework were not checked beyond what the earlier product study recorded.

Related notes: [command authority](command-authority.md), [sequence deployment](sequence-deployment.md), rusty-haystack review, platform outline, ideas from archived prior work.

# Kelva design note: driver plugins (AIO-8)

Design note written on 2026-12-23 from a design pass on plugins for drivers, routines and the other services. Status:
the owner answered its seven questions on 2026-12-23, each as recommended. Design only: no loader is built, and none has
a date. It replaces the section "Driver plugins: a design pass" of [`driver-binding.md`](driver-binding.md), which put
the plugin inside the node binary. The base that the built-in drivers share, which is built first, is in
[`driver-model.md`](driver-model.md), "The shared driver base".

## Summary and recommendation

People will want to add to the node without forking it. Most of what they add is data or a program outside the node, and
needs no plugin at all. The one kind that needs code inside the system before 1.0 is a driver for a protocol that this
project will never write.

1. **A driver plugin is a decoder with no hands.** One signed WebAssembly file turns events into actions through one
   function. It owns no socket, no address, no clock and no file.
2. **It runs in a separate locked process beside the node,** never inside the node binary (owner, 2026-12-23).
3. **Every frame passes a gate in the node.** The node owns every channel and checks each frame before it leaves.
4. **Command authority alone decides a write.** At first a plugin only reads. Later it writes only where the node has a
   gate for the protocol and builds the frame itself.
5. **BACnet and Modbus stay compiled in** (owner, 2026-12-23), on a base they share. Modbus is the first to be tried in the
   loader, and is written in the plugin's shape at v0.11.1 for that (design lead).
6. **The loader has no date** (owner, 2026-12-23). Work starts after the first release when three organisations need it, one of
   which has to keep its driver private, and it ships when its exit tests pass. A driver that can be public joins the
   repository instead ("Upstream first").

## Decisions this note respects

| Decision | What it means here |
| --- | --- |
| Nothing writes to equipment except through the command path (standing rule 5) | A plugin has no write call of its own |
| In the first release a driver is a Rust crate compiled into the node (owner, 2026-12-19, AIO-8) | Unchanged. Until the loader exists, an outside driver joins the repository when it passes the conformance kit and has a named maintainer (owner, 2026-12-21, AIO-313) |
| The node is one process; parsers of imported files run in a child (owner, 2026-12-20, AIO-537) | The plugin runner is a second kind of process beside the node ([`supervision-recovery.md`](supervision-recovery.md), "Untrusted heavy work") |
| Block modules, if they come, follow driver plugins (owner, 2026-12-21, AIO-886) | See "What else the runner can carry": they share signing and installing, and need a timing test of their own |
| No application plugins inside the node, no scripts stored and run by it (AIO-18) | Unchanged. This note is about drivers |
| Formats stay at revision 1 until 1.0 and freeze per minor version from the first candidate of v0.12 (standing rule 10) | See "The step contract" |

## What people build, and the form it takes

| Kind | Form | Where it runs | When |
| --- | --- | --- | --- |
| Device profiles and register maps | Data file | Read by the node when it is imported | A public folder from v0.5.1, v0.11.1 as one file between sites, v0.16 in a pack |
| Sequences, fault rules, equipment templates, naming rules | Data file | Read by the node, promoted or accepted by a person | As each service lands; packs at v0.16 |
| Exporters, notifiers, tenant and maintenance apps | API client | Outside the node | From the developer preview, v0.5.1 |
| Data from an odd system, read only | API client that pushes points to an API-fed network | Outside the node | v0.10 |
| A driver for a protocol the project will not write | Signed WebAssembly file | The locked runner beside the node | The loader, no date |
| Control blocks | Signed WebAssembly file | To be designed | After 1.0 and after driver plugins (AIO-886) |

A routine needs no sandbox. The engine runs it as a checked graph of known blocks, it cannot open a socket or loop for
ever, and it reaches equipment only through command authority after a person promotes it.

## Upstream first

The owner wants joining in to be easy, code to come back to the project, and a modular way to add to the system
(2026-12-23). So the public way has to be the better one, and the loader is for those who cannot take it (design lead,
2026-12-23):

- **A driver that can be public joins the repository.** It passes the conformance kit against its own simulator and has
  a named maintainer (owner, 2026-12-21, AIO-313). It is reviewed, it ships in every release, and it can grow a write
  half, which a plugin of a private publisher cannot do at first.
- **Adding one changes no code of another crate.** It is a crate of its own, `kelva-driver-<protocol>`, with its entry
  in the crate table, one line in `kelva-node`'s manifest and one in the node's list of drivers. It names
  `kelva-drivers` and `kelva-base` only, and only `kelva-node` names it. Its addresses go into the table that plugins
  would use ("Points, limits and failure"), so it needs no change to the store. This is not possible yet: the contract
  names BACnet only, and AIO-1108 opens it before the template driver (AIO-957), which lives with the bench.
- **A merged driver is core code.** It runs on the node's core workers, where a decoder that loops takes the worker. So
  the review asks for a fuzz target for its decoder, and from v0.11.1 the conformance kit bounds the time of one step.
  It only reads until the frame gate (AIO-1103) and the template's write half (AIO-1106) are there.
- **A device profile needs no code at all.** From the developer preview, v0.5.1, the repository has a public folder of
  profiles that anyone can offer one to, and a maintainer reviews each (owner, 2026-12-23, AIO-1107): BACnet first,
  Modbus register maps from v0.11.1. The gate reads each one with the node's own reader. What a profile was tried on
  stands beside it, in a file that only the gate reads: device, firmware, date, what was checked, and the maintainer's
  account name. The node never fetches a profile. What one proposes goes through a draft, and a class only a person
  accepts. [`driver-binding.md`](driver-binding.md), "Device profiles", says what one can set and how it reaches a site.
- **Whoever changes the profile's schema changes the profiles in the folder** in the same pull request. From the first
  frozen layout on, that layout's one conversion does it. A site takes a profile from the release of its node's version,
  because an older node refuses a newer layout.
- **Whoever changes the contract carries the merged drivers along,** in the same pull request, because the gate builds
  them and runs the kit on them. A driver kept outside is its author's to move. The contract does change: the shared
  base and the step function arrive at v0.11.1, after the preview opens at v0.5.1, and the guide says so.
- **When a maintainer leaves,** the driver is marked as without one and looks for another. It is removed only at a minor
  version, after one release that said so.

## The step contract

A plugin exports one function, `step(now, event) -> actions`, and imports nothing. The table is a sketch
(design lead, 2026-12-23). AIO-1103 settles it before the Modbus driver, its first real user, starts (AIO-863).

| Events in | Actions out |
| --- | --- |
| `opened(channel)`, `closed(channel, why)`, `refused(channel, why)`: what became of a connection | `close(channel, why, wait)`: end this connection; the node opens a new one after its own pause and this wait, and aborts a stream of its own that has an unanswered write |
| `watch(points)`, `unwatch(points)`: these points, each with its number, address and type, are yours from now on, or are gone | `sample(point, value or reason, flags)`: what the device said |
| `ask(id, cause, what)`: poll these points, read them now, probe this device, scan this scope, or identify this device | `send(channel, id, octets)`: one whole frame for this ask |
| `sent(id)`: the frame was handed to the link; an answer's time limit starts here | `found(id, row)`: something that a scan or an identification found |
| `stopped(id, why)`: the gate refused this frame, or its connection was gone before it left; nothing went out | `wake-in(duration)`: call me again after this long |
| `received(channel, octets)`: a frame came in on this connection | `done(id, device, outcome)`: this ask has ended, and how |
| `woke`: the time asked for has passed | `fault(device, reason)`: this device cannot be read, and why |

- `now` counts from the start of the plugin and never goes back. It is no wall clock.
- **A channel and a device are two things.** A gateway has one connection and many units behind it, so a frame arrives
  from a channel, and only the decoded frame says which device it is about. Both are numbers that the node gives. The
  core never sees an address of the network, a socket or a credential.
- **`close` is no failure of the network.** A protocol such as Modbus closes a connection after a timeout as a matter of
  course. No point goes down for it and the back-off does not grow. Only a refused or lost connection counts for the
  back-off, whose longest wait the driver sets.
- The node opens each channel from the network row a person set up: UDP on one interface, TCP or TLS to a listed host,
  one serial line, or requests to one web server, where the node adds the credentials.
- **The node paces and keeps the exchange log.** It hands out an `ask` when the budget of its cause has room, charges
  every frame to that ask, and measures the round trip itself, from the hand-over to the answer. The function adds only
  the outcome.
- It writes no log. What it has to tell goes through `done` and `fault`, and the node counts and logs the rest.
- It runs on a paused clock like any driver, so the conformance kit runs it twice with the same trace.
- **Still open in the sketch,** for AIO-1103 to settle: an ask that comes before `opened`, and asks under way when a
  channel closes; who holds back a second ask on a gateway that takes one request at a time; `done` for a poll over
  several units and for a scan; `received` on a stream, where a part of a frame or several can arrive; a number for each
  connection, so that a late frame of the old one is dropped; whether a new `wake-in` replaces the one before; and the
  ask for a write, which AIO-1106 adds.
- Any language that compiles to a WebAssembly module without imports will do. Rust is the supported path first.

The contract stays inside the repository until the loader is built. Before it is published, three unlike protocols
should have passed the conformance kit on it: Modbus, BACnet reads, and one that uses a serial line or talks without
being asked (design lead; no issue builds the third yet). A contract that was shaped by one protocol would be published
wrong. What an outside author can use before that is the manifest and the kit. The written form of the contract's types
belongs to the loader's work too.

Until 1.0 a node runs only the current revision of the contract. The revision changes only at the first candidate of a
minor version, and the kit for it ships with that candidate. Before an update is installed, its check names each plugin
that would stop and the points that would go down, so nobody finds out afterwards.

The file comes with its manifest, the same one that every driver has ([`driver-model.md`](driver-model.md), "The driver
manifest"), and with a simulator that plays a device for the conformance kit.

## The runner

One runner process per network that uses a plugin. It is a mode of the installed node build, so node and runner are
always the same version. It is started for the network, takes the plugin and its events over one local
connection, and answers over the same one.

Two fences hold it, because either may be missing or have a hole:

- **It is another system user** with no network, no home, no access to the data directory and no process of the node in
  its reach. The candidate is a templated systemd unit behind a socket unit (`Accept=yes`, `DynamicUser=`,
  `PrivateNetwork=`). Nobody has tried it yet.
- **It locks itself before it reads the first byte of the plugin:** no new privileges, a limit on its address space, a
  system call filter that allows what it needs and ends it on anything else, and Landlock where the kernel has it. Once
  the plugin is compiled, it also gives up making new memory executable.

The two are both needed. The board maker's kernel on the edge reference board has no Landlock (checked in its
6.12 and 6.18 configurations on 2026-12-23), and a process of the same user could still lower the node's limits or read
its memory there.

Further rules:

- The plugin is compiled in the runner from its signed file at every start. Loading machine code that was compiled
  earlier is faster, but it needs `unsafe`, which standing rule 3 forbids.
- wasmtime is pinned on its long-term support line, and an advisory for it is handled like one for the node.
- The memory and time of one step are bounded. Past either, the runner ends.
- When memory runs short, a runner is ended before the node.
- A runner ends with the node: it ends itself when its connection closes. A new start of either gets a new start number,
  and a frame or a sample that carries an earlier one is dropped and counted.
- The loss of a runner is the loss of one network: its points go down by the ordinary rules, it starts again with the
  driver's back-off, and past the restart limit it is parked until a person with the Administer node right unparks it, or
  the node restarts. It is never a core fault, and it never counts towards the
  unclean ends that lead to a restricted start.
- A plugin that does not fit the memory planned for drivers ([`performance-budget.md`](performance-budget.md)) is
  refused when it is installed, with the numbers.

### Why a separate process

WebAssembly alone is not a wall that this node can rest on. wasmtime published critical escapes from its sandbox in
April, October and December 2026 (the last is GHSA-wpp4-fx5c-2pjv of 4 December), some of them on arm64, which the edge
reference board uses. Inside the node, one escape reaches
the claim ledger, the keys and every network, and one plain crash ends the core. In a process with no network, both end
at one connection. The earlier reason for one process, no bus and one file to install, still holds: the runner is the same
file, and it talks to nobody but the node.

### What was measured

On 2026-12-23, on one x86-64 cloud machine with simulated devices and wasmtime 48. One exchange is 60 values asked for
and decoded.

| Measure | Inside the node | Locked runner |
| --- | --- | --- |
| Modbus exchange, median and 99th percentile | 4 µs and 5 µs | 66 µs and 119 µs |
| Start, compiling included | 36 ms to compile | 45 ms for Modbus, 310 ms for a BACnet reader |
| Private memory | 4 MB | 11 MB for Modbus, 28 MB for a BACnet reader |

Memory is the limit and not speed: 64 MB are planned for all drivers, and the built-in ones share them. Two to five
plugins would fill all of it, so a small box holds fewer. An
endless loop, a memory bomb and a crash each ended the runner alone. Fourteen acts that escaped code might try each
ended the runner, with Landlock turned off. Nothing ran on arm64, on the edge reference board's own kernel or under a systemd unit,
and no real exploit was used.

## Rules for every driver plugin

1. **Every frame passes a gate in the node, which refuses by default.** A sandbox does not stop a driver from sending a
   write and calling it a read. For a protocol that the node knows, the node decodes the frame itself and lets through
   only what changes nothing on a device. In the trial, a Modbus gate held a write that was hidden behind a read, and 5 million damaged frames
   got no write past it.
2. **A protocol that the node does not know is never called read only.** Its gate compares frames with the read shapes
   that the author declared in the manifest. That catches a mistake and not a dishonest author, so the screen says that
   Kelva cannot confirm that this driver only reads. Its write model is "none". It reaches only the hosts a person
   listed or one serial line of its own, it cannot broadcast, and it is refused on a network segment that BACnet uses.
3. **A write needs the gate, the encoder and the decoder of the read before and after it in the node.** A release first
   reads whether the device still holds our value, and reads back after it. With all three the node can release every
   value without the plugin. A
   plugin that dies while its values are in equipment is the worst case, and this rule is what takes it away. For a
   protocol the node does not know, that means a frame rule that was reviewed in the public repository.
4. **One step closes a plugin's channel.** Anyone who may trip Stop all automation may take it. The network goes down and the
   readings with it, which is the safe side. What the node itself sends to release a value still goes out. Opening it again needs the right to administer the node. A closed
   channel stays closed across a restart, a new version of the plugin or the node, and a restore.
5. **A read back through a plugin is the plugin's own word.** Command authority still compares it with the claim, but it
   proves less than it does for a built-in driver, and the point's page says so.

A plugin gets no file, no general network, no point but its own, no other driver and no call to command authority. The
node keeps the request budget of every channel, so a plugin that asks for too much is slowed like any driver.

## Trust, installing and removing

- **A person installs a plugin.** It takes an Administrator, a fresh sign-in for every version, and a screen that names
  the publisher, the protocol, the hosts and the points. There is no automatic update. An agent never installs, updates
  or accepts a plugin or a publisher.
- **The signature covers the module, the manifest and the simulator,** and the installed version is pinned by digest.
  The project's own plugins and those of public publishers are signed as releases are
  ([`node-lifecycle-security.md`](node-lifecycle-security.md)).
- **A site may accept a private publisher's key** (owner, 2026-12-23). The Administrator accepts it from a local session only, as
  any trust anchor is ([`certificates-and-keys.md`](certificates-and-keys.md)), with no review by this project, and every plugin signed with it is shown as not reviewed by Kelva. Such plugins are read only at first.
- **A signature never expires while the plugin runs.** A site that is cut off from the outside does not lose a network
  because of a date. It is checked when a version is installed, and the digest at every start.
- **An unsigned plugin runs only in development mode,** which every status page shows and which refuses any device that
  is not on loopback.
- **Removing or updating a plugin that may write** goes in one order: no new claims on its points, release every claim,
  read back, then stop or swap. If the release cannot be confirmed, the node says which points and waits for a person.

A signature says who published a plugin. It does not say that the plugin is right or safe, and no screen may suggest it.

## Points, limits and failure

- **Address.** The manifest declares the point address as a schema. The points of all plugins and of all contributed
  drivers are in one table,
  `point_document`, with the address as a document that is checked against that schema at every write. Everything else about
  a point stays in the typed `point` table, so a consumer sees no difference.
- **Samples** go through the one intake. A sample for a point the network does not own is dropped and counted.
- **Misbehaviour.** A plugin that keeps asking for frames the gate refuses, sends samples for points it does not own or
  passes its sample rate is parked, with the reason on its network and an alarm.
- **Acceptance.** A plugin passes the same conformance kit as a built-in driver
  ([`driver-model.md`](driver-model.md), "Conformance kit") against the simulator it ships. A simulator from the same
  author shares that author's mistakes, so a pass says that the plugin behaves well and not that it reads the real
  device rightly.

## BACnet and Modbus

| | BACnet | Modbus |
| --- | --- | --- |
| Today | Built, reads and writes | Reads planned for v0.11.1 |
| What a move would cost | A client without network code in the stack, 28 MB, and weaker write guarantees | Little, when it is written in this shape from the start |
| What it would buy | Isolation of our own safe Rust, which already restarts alone | Proof that the loader works on a real protocol |
| Decided (owner, 2026-12-23) | Stays compiled in, on the shared base | Compiled in, on the shared base, then the loader's first test |

Two guarantees of the BACnet write path decide it. The driver asks its last safety question when the frame is handed to
the link, and "not sent" means that nothing went out. Across a process boundary the answer is older, and a third outcome
appears: unknown. A node that restarts would also need its runner before it could release a value.

## What else the runner can carry

| Service | Fit | Why |
| --- | --- | --- |
| Readers of imported files (BMS exports, device lists, register maps) and of utility bills, tariffs and meter files | Good | Hostile files, no network, no equipment. The same fences as the parser child planned for v0.4 (AIO-544); a reader as a plugin could follow the driver loader |
| Haystack, SNMP and MQTT drivers | The shape only | Compiled in. Each note says how its driver meets the shared base and its gate before the driver is built; today none does |
| Notifications, exporters, reports | Outside | Webhooks and the API serve them |
| Workspace screens | As data | Page templates; no outside script in an operator's browser |
| Control blocks (AIO-886) | Its own test | A block runs inside a control frame, so a slow or lost runner would stall control. It can share signing and installing, and not simply this loader |
| Command authority, stop switches, alarms, histories, schedules, the node store | Never | The node must tell the truth and let go of equipment without anybody's plugin |

## Stages

Nothing here moves the first release, and each stage is of use even if the next never comes.

| Stage | When | What is built | What opens the next |
| --- | --- | --- | --- |
| 1. Base | v0.3 to v0.5.1 | The conformance kit, usable from outside the repository; the manifest; the template driver; a form where preview users name the protocol they need | Nothing; stages 2 and 3 are planned releases |
| 2. Shape | Before and at v0.11.1 | The shared driver base and its gate, Modbus on the step contract, a profile as one file | Nothing; stage 3 does not wait for it |
| 3. Demand test | From v0.10 | An example that runs a step-shaped core outside the node and pushes read-only points | Three organisations run such a driver or are blocked without one, at least one of them because it has to keep its driver private (owner, 2026-12-23) |
| 4. Read-only loader | After the first release, no date | The runner, signing, the install screen, the published contract once three unlike protocols pass the kit on it (design lead) | The exit tests below |
| 5. Writes and file readers | Later | Writes where the node has the gate, the encoder and the decoder of the read back | A removal drill for each gate, and an observed test write on a real device |

If the demand is not there a year after the developer preview opens, the loader is dropped. Data files, drivers merged
into the repository and programs outside the node stay.

**Exit tests of the read-only loader.** All four pass before it ships:

1. The hostile set passes on the edge reference board with its own kernel: a write during a read, a flood, a hang, a memory leak and
   false values.
2. A runner that is ended at every step of an exchange disturbs no other network.
3. The 30-day load run planned for v0.12, repeated with plugins, shows no growth in the node.
4. One plugin by an author outside the project reads a real device.

## Owner decisions

| # | Question | Decision |
| --- | --- | --- |
| 1 | Do driver plugins run in a separate locked process? | Decided 2026-12-23: yes. This changes "inside the node binary" of 2026-12-19 |
| 2 | Do BACnet and Modbus stay compiled in, on a shared base that moves out of the BACnet driver before Modbus is built? | Decided 2026-12-23: yes |
| 3 | Does the loader start on demand and ship on exit tests, with no date? | Decided 2026-12-23: yes |
| 4 | May a site's Administrator accept a private publisher's key without a review by this project? | Decided 2026-12-23: yes, read only at first |
| 5 | Can a device profile be shared as one file at v0.11.1? | Decided 2026-12-23: yes ([`driver-binding.md`](driver-binding.md), "Device profiles") |
| 6 | Must one of the three organisations need to keep its driver private? | Decided 2026-12-23: yes. Three that would publish are served by joining the repository. The owner also asks for an easy way in for developers that brings code upstream, and is open to changes of this design for it |
| 7 | Is there a public folder of device profiles in the repository? | Decided 2026-12-23: yes, with the developer preview at v0.5.1 |

## Open until the loader is designed

- Writes for a private protocol. Rule 3 asks for a public frame rule, which a protocol under a non-disclosure agreement
  can never have. It is looked at again after a year of private read-only drivers at real sites, or when a site with a
  signed need asks. The option then is a private frame rule that the Administrator accepts, with frames the node builds
  and an on-site test write.
- What happens to running plugins when a site takes a publisher off its list.
- Whether the runner's unit works as sketched, how it reaches a box that is already installed, and what it costs on
  arm64.
- What a restore on another box does with the plugins that the bundle names.
- The bounds of one step, in time and in memory.
- How a plugin's network is parked and unparked. Today only services are.
- The right that installs a plugin in the rights register, and its settings.
- Whether a plugin may serve a protocol as well as speak one.

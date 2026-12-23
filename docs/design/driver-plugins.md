# Kelva design note: driver plugins (AIO-8)

Design note written on 2026-12-23 from a design pass on plugins for drivers, routines and the other services. Status:
the owner answered its five questions on 2026-12-23, each as recommended. Design only: no loader is built, and none has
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
5. **BACnet and Modbus stay compiled in** (owner, 2026-12-23), on a base they share. Modbus is written in the plugin's
   shape at v0.11.1 and is the first to be tried in the loader.
6. **The loader has no date** (owner, 2026-12-23). Work starts after the pilot when the demand is there, and it ships
   when its exit tests pass.

## Decisions this note respects

| Decision | What it means here |
| --- | --- |
| Nothing writes to equipment except through the command path (standing rule 5) | A plugin has no write call of its own |
| In the first release a driver is a Rust crate compiled into the node (owner, 2026-12-19, AIO-8) | Unchanged. Until the loader exists, an outside driver joins the repository when it passes the conformance kit and has a named maintainer (owner, 2026-12-21, AIO-313) |
| The node is one process; parsers of imported files run in a child (owner, 2026-12-20, AIO-537) | The plugin runner is a second kind of child ([`supervision-recovery.md`](supervision-recovery.md), "Untrusted heavy work") |
| Block modules, if they come, follow driver plugins (owner, 2026-12-21, AIO-886) | See "What else the runner can carry": they share signing and installing, and need a timing test of their own |
| No application plugins inside the node, no scripts stored and run by it (AIO-18) | Unchanged. This note is about drivers |
| Formats stay at revision 1 until 1.0 and freeze per minor version from the pilot (standing rule 10) | See "The step contract" |

## What people build, and the form it takes

| Kind | Form | Where it runs | When |
| --- | --- | --- | --- |
| Device profiles and register maps | Data file | Read by a driver | v0.11.1 as one file, v0.15 in a pack |
| Sequences, fault rules, equipment templates, naming rules | Data file | Read by the node, promoted or accepted by a person | As each service lands; packs at v0.15 |
| Exporters, notifiers, tenant and maintenance apps | API client | Outside the node | From the developer preview, v0.5.1 |
| Data from an odd system, read only | API client that pushes points to an API-fed network | Outside the node | v0.10 |
| A driver for a protocol the project will not write | Signed WebAssembly file | The locked runner beside the node | The loader, no date |
| Control blocks | Signed WebAssembly file | To be designed | After 1.0 and after driver plugins (AIO-886) |

A routine needs no sandbox. The engine runs it as a checked graph of known blocks, it cannot open a socket or loop for
ever, and it reaches equipment only through command authority after a person promotes it.

## The step contract

A plugin exports one function, `step(now, event) -> actions`, and imports nothing.

| Events in | Actions out |
| --- | --- |
| `refresh(points)`: these points are due | `send(device, octets)`: put these octets on this device's channel |
| `received(device, octets)`: a frame came from this device | `wake-in(duration)`: call me again after this long |
| `woke`: the time asked for has passed | `sample(point, value or reason, flags)`: what the device said |
| | `fault(device, reason)`: this device cannot be read, and why |

- `now` counts from the start of the plugin and never goes back. It is no wall clock.
- A device is a number that the node gives. The core never sees an address, a socket or a credential.
- Behind a device number is a channel that the node opened from the network row a person set up: UDP on one interface,
  TCP or TLS to a listed host, one serial line, or requests to one web server, where the node adds the credentials.
- It writes no log. What it has to tell goes through `fault`, and the node counts and logs the rest.
- It runs on a paused clock like any driver, so the conformance kit runs it twice with the same trace.
- Any language that compiles to a WebAssembly module without imports will do. Rust is the supported path first.

The contract stays inside the repository until three unlike protocols have passed the conformance kit on it: Modbus,
BACnet reads, and one that uses a serial line or talks without being asked. A contract that was shaped by one protocol
would be published wrong. What an outside author can use before that is the manifest and the kit.

Before the pilot the project writes down only the types that any shape needs: the address, the sample, the reason for no
value, health, the inventory and the cause. A test in the gate sends each through its written form and back.

Until 1.0 a node runs only the current revision of the contract. The revision changes only at the first candidate of a
minor version, and the kit for it ships with that candidate. Before an update is installed, its check names each plugin
that would stop and the points that would go down, so nobody finds out afterwards.

The file comes with its manifest, the same one that every driver has ([`driver-model.md`](driver-model.md), "The driver
manifest"), and with a simulator that plays a device for the conformance kit.

## The runner

One runner process per network that uses a plugin. It is a mode of the installed node build, so node and runner are
always the same version. It is started for the network, takes the plugin and its events over one pipe, and answers over
another.

Two fences hold it, because either may be missing or have a hole:

- **It is another system user** with no network, no home, no access to the data directory and no process of the node in
  its reach. The candidate is a templated systemd unit behind a socket unit (`Accept=yes`, `DynamicUser=`,
  `PrivateNetwork=`). Nobody has tried it yet.
- **It locks itself before it reads the first byte of the plugin:** no new privileges, a limit on its address space, a
  system call filter that allows what it needs and ends it on anything else, and Landlock where the kernel has it. Once
  the plugin is compiled, it also gives up making new memory executable.

The two are both needed. The kernel that the Raspberry Pi project ships for the base box has no Landlock (checked in its
6.12 and 6.18 configurations on 2026-12-23), and a process of the same user could still lower the node's limits or read
its memory there.

Further rules:

- The plugin is compiled in the runner from its signed file at every start. Loading machine code that was compiled
  earlier is faster, but it needs `unsafe`, which standing rule 3 forbids.
- wasmtime is pinned on its long-term support line, and an advisory for it is handled like one for the node.
- The memory and time of one step are bounded. Past either, the runner ends.
- When memory runs short, a runner is ended before the node.
- The loss of a runner is the loss of one network: its points go down by the ordinary rules, it starts again with the
  driver's back-off, and past the restart limit it is parked. It is never a core fault, and it never counts towards the
  unclean ends that lead to a restricted start.
- A plugin that does not fit the memory planned for drivers ([`performance-budget.md`](performance-budget.md)) is
  refused when it is installed, with the numbers.

### Why a separate process

WebAssembly alone is not a wall that this node can rest on. wasmtime published critical escapes from its sandbox in
April, October and December 2026, some of them on arm64, which the base box uses. Inside the node, one escape reaches
the claim ledger, the keys and every network, and one plain crash ends the core. In a process with no network, both end
at one pipe. The earlier reason for one process, no bus and one file to install, still holds: the runner is the same
file, and it talks to nobody but the node.

### What was measured

On 2026-12-23, on one x86-64 cloud machine with simulated devices and wasmtime 48. One exchange is 60 values asked for
and decoded.

| Measure | Inside the node | Locked runner |
| --- | --- | --- |
| Modbus exchange, median and 99th percentile | 4 µs and 5 µs | 66 µs and 119 µs |
| Start, compiling included | 36 ms to compile | 45 ms for Modbus, 310 ms for a BACnet reader |
| Private memory | 4 MB | 11 MB for Modbus, 28 MB for a BACnet reader |

Memory is the limit and not speed: 64 MB are planned for all drivers, so a small box holds two to five plugins. An
endless loop, a memory bomb and a crash each ended the runner alone. Fourteen acts that escaped code might try each
ended the runner, with Landlock turned off. Nothing ran on arm64, on the base box's own kernel or under a systemd unit,
and no real exploit was used.

## Rules for every driver plugin

1. **Every frame passes a gate in the node, which refuses by default.** A sandbox does not stop a driver from sending a
   write and calling it a read. For a protocol that the node knows, the node decodes the frame itself and lets only
   reads through. In the trial, a Modbus gate held a write that was hidden behind a read, and 5 million damaged frames
   got no write past it.
2. **A protocol that the node does not know is never called read only.** Its gate compares frames with the read shapes
   that the author declared in the manifest. That catches a mistake and not a dishonest author, so the screen says that
   Kelva cannot confirm that this driver only reads. Its write model is "none". It reaches only the hosts a person
   listed or one serial line of its own, it cannot broadcast, and it is refused on a network segment that BACnet uses.
3. **A write needs the gate and the encoder in the node.** Then the node can release every value without the plugin. A
   plugin that dies while its values are in equipment is the worst case, and this rule is what takes it away. For a
   protocol the node does not know, that means a frame rule that was reviewed in the public repository.
4. **One step closes a plugin's channel.** Anyone who may trip a stop switch may take it. The network goes down and the
   readings with it, which is the safe side. What the node itself sends to release a value still goes out. Opening it again needs the right to administer the node.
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
- **A site may accept a private publisher's key** (owner, 2026-12-23). The Administrator accepts it, with no review by
  this project, and every plugin signed with it is shown as not reviewed by Kelva. Such plugins are read only at first.
- **A signature never expires while the plugin runs.** A site that is cut off from the outside does not lose a network
  because of a date. It is checked when a version is installed, and the digest at every start.
- **An unsigned plugin runs only in development mode,** which every status page shows and which refuses any device that
  is not on loopback.
- **Removing or updating a plugin that may write** goes in one order: no new claims on its points, release every claim,
  read back, then stop or swap. If the release cannot be confirmed, the node says which points and waits for a person.

A signature says who published a plugin. It does not say that the plugin is right or safe, and no screen may suggest it.

## Points, limits and failure

- **Address.** The manifest declares the point address as a schema. The points of all plugins are in one table,
  `point_plugin`, with the address as a document that is checked against that schema at every write. Everything else about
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
| Decided (owner, 2026-12-23) | Stays compiled in | Compiled in at v0.11.1, then the loader's first test |

Two guarantees of the BACnet write path decide it. The driver asks its last safety question when the frame is handed to
the link, and "not sent" means that nothing went out. Across a process boundary the answer is older, and a third outcome
appears: unknown. A node that restarts would also need its runner before it could release a value.

## What else the runner can carry

| Service | Fit | Why |
| --- | --- | --- |
| Readers of imported files (BMS exports, device lists, register maps) and of utility bills, tariffs and meter files | Good | Hostile files, no network, no equipment. The same fences as the parser child planned for v0.4 (AIO-544); a reader as a plugin could follow the driver loader |
| Haystack, SNMP and MQTT drivers | The shape only | Compiled in, on the shared driver base and its gate |
| Notifications, exporters, reports | Outside | Webhooks and the API serve them |
| Workspace screens | As data | Page templates; no outside script in an operator's browser |
| Control blocks (AIO-886) | Its own test | A block runs inside a control frame, so a slow or lost runner would stall control. It can share signing and installing, and not simply this loader |
| Command authority, stop switches, alarms, histories, schedules, the node store | Never | The node must tell the truth and let go of equipment without anybody's plugin |

## Stages

Nothing here moves the pilot, and each stage is of use even if the next never comes.

| Stage | When | What is built | What opens the next |
| --- | --- | --- | --- |
| 1. Base | v0.3 to v0.5.1 | The conformance kit, usable from outside the repository; the manifest; the template driver; a form where preview users name the protocol they need | Planned work with small additions |
| 2. Shape | Before and at v0.11.1 | The shared driver base and its gate, Modbus on the step contract, a profile as one file | Three unlike protocols pass the kit |
| 3. Demand test | From v0.10 | An example that runs a step-shaped core outside the node and pushes read-only points | Three organisations run such a driver or are blocked without one, at least one of them privately |
| 4. Read-only loader | After the pilot, no date | The runner, signing, the install screen, the published contract | The exit tests below |
| 5. Writes and file readers | Later | Writes where the node has the gate and the encoder | A removal drill for each gate, and an observed test write on a real device |

If the demand is not there a year after the developer preview opens, the loader is dropped. Data files, drivers merged
into the repository and programs outside the node stay.

**Exit tests of the read-only loader.** All four pass before it ships:

1. The hostile set passes on the base box with its own kernel: a write during a read, a flood, a hang, a memory leak and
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

## Open until the loader is designed

- Writes for a private protocol. Rule 3 asks for a public frame rule, which a protocol under a non-disclosure agreement
  can never have. It is looked at again after a year of private read-only drivers at real sites, or when a site with a
  signed need asks. The option then is a private frame rule that the Administrator accepts, with frames the node builds
  and an on-site test write.
- What happens to running plugins when a site takes a publisher off its list.
- Whether the runner's unit works as sketched, and what it costs on arm64.
- The right that installs a plugin in the rights register, and its settings.
- Whether a plugin may serve a protocol as well as speak one.

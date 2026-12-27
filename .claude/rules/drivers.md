---
paths:
  - "crates/kelva-drivers/**"
  - "crates/kelva-driver-*/**"
---

# kelva-drivers: the driver contract and drivers

Source: [`docs/design/driver-binding.md`](../../docs/design/driver-binding.md) (AIO-8),
[`driver-model.md`](../../docs/design/driver-model.md),
[`bms-coexistence.md`](../../docs/design/bms-coexistence.md) (AIO-19),
[`troubleshooting-toolbox.md`](../../docs/design/troubleshooting-toolbox.md) and the owner decisions
recorded on them. If a rule here disagrees with the note or a later decision, the note
wins: tell the lead so this file is corrected.

- One shape: network, device, point. One supervised tokio task per network.
- The trait has a read half (scan, inventory, watch, unwatch, read now, health) and a write half
  (apply, release, inspect, one one-shot call per device action of the rights register's list, and the
  engineering write). Device actions and engineering writes are off until enabled for the device.
  Only command authority holds the write half; a driver never offers a write that goes around it.
- Write models: slotted (BACnet, Haystack: write at the slot, inspect returns every slot, the
  relinquish default and each slot's writer where reported), virtual array (OPC UA, readable KNX,
  Modbus once its writes are built, Sparkplug, MQTT with a state topic, a BACnet property with no
  array: write the value command authority resolved, only if the device holds one of the node's values), none. A point is exactly its
  registers or bits: refuse a block write that touches one off the allow list; packed bits by mask
  write. The priority array itself lives in `kelva-points`, never in a driver (AIO-780).
- Drivers push samples to the latest-value table; the runtime pulls at frame start and never calls
  a driver. The way a point is collected gives its stale-after; a binding may only tighten it,
  and is refused when the driver cannot meet the freshness it asks for.
- Conversion and units happen at the binding in `kelva-points`, never in a driver.
- Import is scan, record, review, enable. Only enabled points are collected. Device profiles are
  schema-checked text and required for Modbus. A person with Capture starts a scan; an agent only
  proposes a scan plan for a person to approve. Accepting a device and enabling a point are drafted
  changes that need Publish, and a point is collected from the publish that enables it. A device row
  may carry a physical place; a BACnet point row may name the Trend Log that logs it, proposed from the inventory and accepted by a person
  (`device-onboarding.md`). From v0.11.1 a profile travels as one file, read as hostile input into a draft.
- Every poll of a present value asks for the status flags and, where the object type has Units, the
  unit: a number counts only with the unit that the device says.
- Poll classes (candidate 5 s, 30 s, 5 min; floor 1 s). COV with a check read (two disagreeing reads in a row
  make a silence) and a per-device subscription budget over all classes: the driver picks the points, because the
  hub's cap counts for one hub. Never write COV_Increment.
- What the hub says of a point is mapped by the note's table "What the watch hub tells". An unknown state or
  reason never reads as good. One silent object is down alone; its device stays online.
- MS/TP is reached through routers only in the first release.
- A network collects many devices from v0.3, local or behind a router, on the watch hub. Each device
  is its configured address (network number and MAC for a routed one) on a pinned handle, never an
  instance alone. One device's state never changes another's; across hubs the worst state wins. The
  write gate holds one opening per device, names the field port, and checks each write frame's
  destination against the order's device (a local device's frame carries no destination network).
  No known router, or a Reject-Message-To-Network with reason 1 or 2, is `NoRoute`. The driver's
  client learns routes only on the field port and shares no table with the routing-session router.
  The link is opened again only when the last request to every device went unanswered. Until AIO-768 a moved device
  reads as offline or replaced; then the driver searches for it on its own network, follows after two looks that agree,
  tells a person, and automation writes wait until the address is published. It goes back after two looks that agree, and
  automation still waits. Nothing found or released at a followed address ends a claim written at the configured one.
- On each network behind a router one confirmed request is out at a time, for all devices there. Offline after 9 s and
  "asked again within the longest wait" hold on the node's own network only, and when few fall silent at once. One order
  and one search at a time for each remote network; the driver adds no confirmed request of its own to a device there
  that is known to be silent, but for the search once another address has answered. A release that is due is an order
  and is still tried.
- An unreachable point means that its device does not answer, whatever reason it keeps, but for "not for this point",
  "no way known", and a failed renewal, which leaves the device as it was until a poll goes unanswered.
- A crash, a failed link or an ended receive side marks the points down, `DriverFailed`; only a hang leaves them to go stale.
- A replaced or changed device suspends its bindings and automation writes until a person confirms. When the known
  device is back, its bindings act again by themselves and automation writes still wait for a person (owner, 2026-12-27);
  the mark is on the device's row and outlives a start. Where two states fit, the stricter rule counts. While
  another device answers at the address, every point is down and every write is refused, a person's included. A changed one, or the known one
  that is back, is confirmed by a call, a replaced one by publishing its instance.
- Beside an existing building management system (BMS): talk directly to controllers, use the BMS only for BMS-only
  points, a checked unique device instance (a clash stops serving, not reading; a start beside another node of the site waits), foreign device rather than BBMD, paced requests, scoped
  scans, no configuration writes outside device actions and engineering writes, both off unless enabled
  for that device, duplicate sources flagged.
- The node serves only a minimal BACnet Device object in v1.
- Modbus in v0.11.1 is TCP and read only ([`driver-binding.md`](../../docs/design/driver-binding.md),
  "Modbus"): write model "none", no write half; only the driver module names the stack, from an allowed
  list: its client core, registers and the five read requests of its codec, never its Tokio client. One
  function builds every request from a closed type; only function codes 1 to 4 and 43/14 leave the node.
  The core runs strict, with one request in flight and its retries off. Transaction id, unit id,
  function code and exact byte count are checked and a mismatch is never decoded. A timeout or a
  mismatch closes the connection; an answer with an unknown transaction id is dropped and counted, and
  more than 16 since the last good one close it too. Only a refused or lost connection lengthens the
  back-off. The budget is the endpoint's wire time. The stack decodes types; write no decoder here. Word
  and byte order have no default. A scale register is read in the same refresh as its point and after
  it, or the point is bad. A multiplier other than the accepted one, or with none accepted yet, makes
  the point bad until a person accepts it, never an agent; a power of ten may move. The not-available
  value is bad too. Exceptions 2 and 3 alone split a group, by halves, never point by point, and the
  split ends by itself; the plan counts whole groups. No retry inside a refresh; a silent unit backs off
  from 30 s to 5 minutes. A meter's counter is proven by a sensor check against its display (`sk_`),
  never by a second mechanism.
- SNMP ([`snmp-driver.md`](../../docs/design/snmp-driver.md), after Modbus) is read only: no write half,
  write model "none"; the stack's `set`, `set_many`, `send_trap`, `send_v1_trap`, `send_inform` and
  `pdu::RequestPdu::set` are disallowed methods, and only the driver module names `async_snmp`, never
  its `pdu` or `message` encoders. Every client is built with the strict policies the note lists. Values come
  only from polls; OID maps are device profiles, never MIB files parsed on the node. Only the
  `crypto-rustcrypto` feature of `async-snmp` in a node crate.
  The notification listener (UDP 162) is off by default, field interfaces only, configured devices
  only, filtered and rate-limited before decoding, and a notification only brings a poll forward
  within the class floor; it never sets a value (owner, 2026-12-21). Informs wait on the node's
  engine id, which needs Kelva's private enterprise number.
- Drivers are compiled-in Rust, BACnet and Modbus included. Plugins ([`driver-plugins.md`](../../docs/design/driver-plugins.md))
  run in a locked process beside the node; the loader has no date, so build nothing for it.
- Before Modbus, the board, the network task, pacing and the frame gate move out of `bacnet/` into the shared
  driver base (`driver-model.md`, "The shared driver base"), with no behaviour changed. The gate refuses by default,
  and BACnet and Modbus send through it. A source check refuses `std::net`, `tokio::net` and `socket2` in a driver
  module; a stack's transport is built at one named place per driver. Pacing comes before the gate, and nothing waits
  between the gate and the link. No Tokio type in `contract/`. Modbus is one function, `step(now, event) -> actions`.
  The base aborts a stream of its own that has an unanswered write, so that the operating system does not
  deliver it later. That takes back only what has not left the node: the write stays unconfirmed until the
  second look (`command-authority.md`), and no other value is written before it. Any other close is ordinary. A need from rusty-modbus goes into the one list in `driver-binding.md`.
- A contributed driver is a crate of its own, `crates/kelva-driver-<protocol>`, that names `kelva-drivers` and
  `kelva-base` only; only `kelva-node` names it. Its addresses go into `point_document`. It only reads until the frame
  gate and the template's write half are there (`driver-plugins.md`, "Upstream first"; AIO-1108 opens the contract).
- A device profile has a closed schema: no field for the allow list, a level, a budget, a timeout or a network.
- Device-supplied text is untrusted: bounded, cleaned, never executed or used as an id.
- Tests use Tokio's paused clock and simulated devices; never a real network. One exception: the
  SNMP stack's v3 timeliness code reads `std::time::Instant`, so those paths are covered by short
  real-time tests against a simulated device on loopback (snmp-driver.md, "Time").
- The outcome of a write that timed out is unknown, which is not failed. Never send it again: read
  the point to find out, and while that read times out too the outcome stays unknown. Test both
  cases against `kelva-bench-device`. `lose_answers` lets the write land and loses the answer.
  `stop_answering` loses the write; let it time out before `resume_answering`, or it may still land.

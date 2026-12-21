# Design note: a read-only SNMP driver

Status: proposed 2026-12-21 for AIO-812. Owner question 1 is answered: the driver opens a
notification listener, off by default and only a hint to poll now (owner, 2026-12-21). Design only: nothing here is built, and every count and timing is
a starting value for the bench to confirm. It changes nothing before v0.12 First release: SNMP comes
after the Modbus driver (AIO-317), which comes after the first release (owner, 2026-12-20).

Uninterruptible power supplies (UPS), power distribution units (PDU) and liquid cooling units often
report their state, their alarms and their measurements over SNMP first, and BACnet or Modbus second
or not at all. The SNMP driver reads them, as the common driver model's next protocol after Modbus
([driver-model.md](driver-model.md), "How a new protocol slots in").

- **Read only, by construction.** The driver has no write half, its points have write model "none",
  and nothing in the node can send an SNMP SET (below). Command authority therefore never offers a
  command on an SNMP point.
- **Polling is the source of every value.** Values come from GET and GETBULK on the poll classes.
  A notification, through the listener a site may turn on, is only a reason to poll a device now; it
  never sets a value.
- **No MIB parser on the node.** An OID map is a device profile: schema-checked text, as a Modbus
  register map is ([driver-binding.md](driver-binding.md), "Device profiles").
- **Stack: `async-snmp`,** a Rust crate under MIT OR Apache-2.0, pinned to one version, with only the
  client and the RustCrypto backend built in. No new stack repository.

## The stack

Read on crates.io and in the published source on 2026-12-21; nothing was compiled.

| Crate | Licence | What it offers | Verdict |
| --- | --- | --- | --- |
| `async-snmp` 0.19.1 | MIT OR Apache-2.0 | v1, v2c and v3 (USM) client; GET, GETNEXT, GETBULK, walks; SHA-1 to SHA-512 authentication, AES-128 to 256 privacy; trap and inform receiving through a processor that owns no socket and needs no runtime; custom request transports; an optional agent behind a feature; RustCrypto or FIPS backends; tests against a reference SNMP agent, property tests and known-answer tests | **Chosen** |
| `snmp2` 0.5.3 | MIT OR Apache-2.0 | v1, v2c and v3 client, traps; MIB names through a crate that wraps a C SNMP library | Smaller, but a synchronous core with an async wrapper, and its MIB route is C |
| `rasn-snmp` 0.30.0, `snmp-parser` 0.11.0 | MIT OR Apache-2.0 | Types and a parser only, no USM, no client | A stack would still have to be written around them |
| A new stack repository | Ours | Sans-IO like rusty-bacnet and rusty-modbus | Not worth it for a read-only driver while a permissive, tested client exists; revisit only if the review below fails |

How it is taken in:

- **Features.** `default-features = false`, then `crypto-rustcrypto` only. Never `agent`, `mib` or
  `cli` in a node crate. The bench's simulated SNMP device may use `agent` (bench crates only).
- **Pinned** to one version in the root `Cargo.toml`, with `cargo deny` as for any dependency (Kelva
  rule 12). Its dependencies (Tokio, `bytes`, the RustCrypto crates, `libc`, `nix`, `socket2`) are all MIT or Apache-2.0 licensed, which `deny.toml` allows as written; the first child runs `cargo deny` to confirm.
- **Review before adoption,** in the first child: the crate is pre-1.0 and changes its API often (22
  releases in 2026); `#![deny(unsafe_code)]` with one allowed module, its UDP responder, which uses
  `libc` for the destination address of received datagrams; time mostly from Tokio's clock, with
  `std::time::Instant` in its v3 timeliness code, which the paused-clock tests must cover. If the
  review finds a defect we cannot carry, we write a pull request upstream or fall back to a stack of
  our own; that fallback is the one route that needs the owner again.
- **No SET can be sent.** The driver module is the only place that names the crate. A `clippy.toml`
  `disallowed-methods` entry refuses `async_snmp::Client::set` and `set_many` in every node crate, and
  a test asserts the driver's manifest declares write model "none" and no write half. The diagnose
  half offers no SET tool either.

## Shape: network, device, point

| Level | What it is | Holds |
| --- | --- | --- |
| Network | One SNMP network on a field interface | Version (v2c or v3), default security, poll pacing, the request budget |
| Device | One agent at an address and port (default UDP 161) | Its credentials, its learned engine id, `sysObjectID`, the profile it uses |
| Point | One object instance, or one column of a table at one index | OID, expected SMI type, decoding, unit, plausible range, poll class |

- **Versions.** v3 with authentication and privacy is the default security level. v2c is allowed per
  network and shown as weak in the posture view, because its community string travels in clear and
  its answers carry no integrity. v1 is not offered.
- **v3 algorithms.** SHA-256 or stronger with AES-128 or stronger by default. SHA-1 is allowed; MD5
  and DES are refused unless the network's "legacy algorithms" setting is on, which the posture view
  shows. These are entries in the settings register ([settings-and-rights.md](settings-and-rights.md)).
- **Credentials** are secrets held by the configuration service under the data key, as Haystack
  credentials are (AIO-17), and never in point tables, logs or the exchange log, which redacts
  community strings and keys. The install guide tells integrators to give the node a read-only
  community or a v3 user with a read-only view on the device.
- **Identity.** At first contact the driver reads `snmpEngineID` (v3 discovery, or
  `1.3.6.1.6.3.10.2.1.1.0` over v2c where the agent serves it) and `sysObjectID`, and the device row
  keeps them. A different engine id or `sysObjectID` at the same address is a replaced device: its
  points go down until a person confirms, as for BACnet (AIO-8, owner question 4).
- **Restarts.** `sysUpTime` is read in every poll cycle. When it goes backwards the device restarted:
  every counter point on it is marked reset, which the metering note's rollover rule needs
  ([metering-energy-emissions.md](metering-energy-emissions.md)).

## Collection, silence and quality

- **Poll only.** Scalars are read with GET, up to 32 OIDs a request; table rows with GETBULK (25
  repetitions). One request outstanding per device, a 2 s timeout and one retry, a 5 s class floor:
  network cards on UPS and PDU units are slow. All are settings with these defaults.
- **Silence:** stale after three missed refreshes, as for any polled point (driver-model.md,
  "Collection modes and silence").
- **Quality** from the answer, through the manifest's status mapping:

| Answer | Quality and reason |
| --- | --- |
| A value of the expected type within the plausible range | ok |
| Wrong SMI type, or outside the plausible range | fault, "bad value" |
| `noSuchObject` or `noSuchInstance` | fault, "not on device" (an outlet or a sensor removed) |
| No answer within the timeout and retry | stale on the silence rule, then down |
| A v3 report of an unknown user, a wrong digest or a decryption error | the device down, "credentials refused"; requests back off, never retried at the poll rate |
| `tooBig` | the stack splits the request; if one OID alone is too big, that point is fault |

- **Decoding.** Integer32, Gauge32 and Unsigned32 are numbers with the profile's scale (many UPS
  objects are in tenths); Counter32 and Counter64 are counters with their modulus; TimeTicks are
  seconds; an enumerated INTEGER is a multistate point with the profile's state text; an OCTET STRING
  is text, at most 255 octets, cleaned as untrusted device text. Units and conversion stay at the
  binding in `kelva-points` (AIO-8).
- **Bounded input.** Messages up to the stack's receive limit, set to 8 KiB; at most 64 varbinds an
  answer; a table walk stops at 4,096 varbinds and at an OID outside the table. The stack's decoder
  is not ours, so the node adds a fuzz target that drives it with hostile bytes under S2's memory and
  time bounds ([threat-model.md](threat-model.md)).

## Profiles: how MIBs become points

A MIB is not read on the node. A device profile carries what the driver needs, and nothing a MIB
file would add is used at run time.

- **Required for SNMP,** as for Modbus: SNMP names its objects only in MIB files.
- **Each entry** gives the numeric OID, the symbolic name and the MIB module it came from (as text,
  for people), the expected SMI type, scale, unit, state text for an enumeration, plausible range and
  poll class.
- **Tables** are declared once: the index column and a template of columns. Import walks the index
  and proposes one point per row through the usual review; a row that appears later is a candidate,
  a row that goes is "not on device". Renumbered indexes are a difference a person reviews, never a
  silent rematch (driver-binding.md, "Scanning again").
- **Selection.** A profile names the `sysObjectID` prefixes it fits; import proposes the matching
  profile and a person accepts.

Where the profiles live:

| Profile | Where | Why |
| --- | --- | --- |
| Standard MIBs: UPS-MIB (RFC 1628, `1.3.6.1.2.1.33`) and ENTITY-SENSOR-MIB (RFC 3433, `entPhySensorTable`) | Shipped with Kelva as data in `kelva-drivers`, checked by the same schema; a site copies one to change it | IETF objects are public facts; written from the RFCs, no MIB file is copied |
| A vendor's private MIB | The site's configuration, carried between sites in integrator file packs ([engineering-commissioning.md](engineering-commissioning.md)) | Vendor MIB files carry their own licences, and Kelva names no other company's product (rule 13) |
| Generated from a MIB file | An offline `kelva` command on the integrator's machine (a later child), using `mib-rs` (MIT OR Apache-2.0) | Keeps the MIB parser off the node; its output is a profile that passes the same schema check and review |

Most PDUs and cooling units publish only private MIBs, so the offline generator is what makes them
quick to bring in; until it exists, an integrator writes the profile by hand or through CSV import
(driver-model.md, "Planned devices and points").

## Discovery and diagnostics

- **No sweep by default.** A person enters device addresses, or imports a plan. A scoped probe of a
  stated range, at most 256 addresses a job and paced, sends one GET of `sysObjectID`, `sysUpTime` and
  `sysName` per address (and v3 engine discovery where the network is v3), and records what answered.
- **Diagnose half:** get, bounded walk, and engine discovery as typed tools of the probe class
  ([troubleshooting-toolbox.md](troubleshooting-toolbox.md)); no SET tool. Requests carry their cause
  and principal and count against the network's diagnose share.

## Notifications (owner question 1, answered)

A trap or inform from a UPS ("on battery") arrives sooner than the next poll. Receiving them needs a
listener on UDP 162, which the node does not open unless a site turns it on
([node-lifecycle-security.md](node-lifecycle-security.md), "What listens"). The owner allowed it
(2026-12-21) on these terms:

- **Off by default,** a site setting; field interfaces only; bound the way the HTTPS listener binds
  its privileged port. While on, it is a row of the exposure statement and the firewall profile.
- **A hint, never a value.** An accepted notification makes the driver poll that device now, and is
  journaled as an event naming the notification OID. Values still come only from the poll, so a forged
  trap can at most cause a read.
- **Only from configured devices.** A notification from an address that is no SNMP device of the site
  is dropped and counted. v3 notifications must authenticate as that device's user and engine id. v2c
  traps are accepted only where the network allows v2c, since they are trivial to forge.
- **Bounded:** at most one poll-now per device a second, at most 64 notifications a second on the
  listener, larger datagrams than 8 KiB dropped. An inform from a configured device is acknowledged
  after authentication; nothing else is sent.

Without the listener, alarm objects such as `upsAlarmsPresent` and `upsOutputSource` are polled on the
fast class (5 s), which bounds the delay at the price of a few reads a second per site.

## Work, once AIO-812 is scheduled

The parent states the outcome; these children are cut when it gets a milestone (one promise each).

1. **Stack adoption and the read half:** the review above, network, device and point types, polling,
   identity, restarts, quality mapping, the no-SET guards, the fuzz target, and a simulated SNMP
   device in `bench/crates/` that the conformance kit runs against.
2. **Shipped profiles** for UPS-MIB and ENTITY-SENSOR-MIB, with tables and `sysObjectID` selection.
3. **Discovery probe and diagnose tools.**
4. **Notification listener** (owner question 1, answered yes): off by default, as above.
5. **Offline profile generator** from MIB files in the `kelva` tool.
6. **`alarms.mirror`** from the UPS-MIB alarm table, later and only if alarm rules on polled points
   prove too coarse.

## Owner decisions

| # | Question | Recommendation | Status |
| --- | --- | --- | --- |
| 1 | Should the SNMP driver open a listener for traps and informs? | Yes, as the fourth child: off by default, field interfaces only, configured devices only, a hint to poll now and never a value | Answered as recommended (owner, 2026-12-21) |

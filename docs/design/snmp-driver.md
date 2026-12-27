# Design note: a read-only SNMP driver

Status: accepted 2026-12-21 for AIO-812, not scheduled. Its one owner question is answered: the
driver opens a notification listener, off by default and only a hint to poll now (owner, 2026-12-21). The build
lead's review of the same day (stack source read at 0.19.1) is taken in: the SET and notification
guards, strict stack policies, the node's own engine for informs, flood limits, restart detection,
sensor tables and request sizing. Design only: nothing here is built, and every count and timing is
a starting value for the bench to confirm. It changes nothing before v0.12 First release: SNMP comes
after the first release (owner, 2026-12-20). Modbus reads moved before the first release on 2026-12-21 (AIO-317);
SNMP did not move with them.

Uninterruptible power supplies (UPS), power distribution units (PDU) and liquid cooling units often
report their state, their alarms and their measurements over SNMP first, and BACnet or Modbus second
or not at all. The SNMP driver reads them, as the common driver model's next protocol after Modbus
([driver-model.md](driver-model.md), "How a new protocol slots in").

- **Read only, by construction.** The driver has no write half, its points have write model "none",
  and no node code may build or send a SET or a notification through the stack, which clippy and a
  source check enforce (below). The device's read-only view or community is the backstop. Command
  authority therefore never offers a command on an SNMP point.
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
  `std::time::Instant` in its v3 timeliness code (see "Time" below). If the
  review finds a defect we cannot carry, we write a pull request upstream or fall back to a stack of
  our own; that fallback is the one route that needs the owner again.
- **No SET and no notification is sent.** The first child adds a `clippy.toml` (the gate already runs
  clippy with `-D warnings`) whose `disallowed-methods` refuse, by their defining paths, every route
  the stack offers to a SET or an unasked message: `async_snmp::client::Client::set`, `set_many`,
  `send_trap`, `send_v1_trap` and `send_inform`, and `async_snmp::pdu::RequestPdu::set`. The PDU,
  BER and message encoders and the raw transports are public, and the crate root re-exports the PDU
  types (`Pdu`, `PduBody`, `PduType`, `RequestPdu`, `NotificationPdu`, `OutboundPdu`,
  `StandardPduType`), so a SET could still be built and sent on a plain socket without naming
  `async_snmp::pdu`. The hygiene check is therefore an **allow list**: `async_snmp` may be named only
  inside the driver's module, and there only the items on a list the check holds, by name, whatever
  path or re-export reaches them. The list starts with the client and its builder, `Auth`, `Retry`
  and the walk options (`async_snmp::client`); `Oid`, `Value`, `VarBind`, `Version` and `Community`;
  the policy types (`DecodeConfig`, `ResponseShapePolicy`, `CommunityResponsePolicy`,
  `NotificationVarbindValidation`); the v3 user, protocol, engine and engine-cache types
  (`async_snmp::v3`); the notification receiver and processor types (`async_snmp::notification`);
  the error types; and the transport items two of this note's designs need. Binding a client to the
  field interface goes through `UdpEndpoint`, `UdpEndpointBuilder`, `UdpHandle`, `RunningUdpEndpoint`
  and `UdpControl` (the client builder has no bind option; the driver builds each client with
  `TargetClientBuilder::build_with(&endpoint)`, which also applies `strict_source` to the handle it
  builds, so the configuration test sees it). Filtering notifications before they are decoded means the node owns the listener socket
  and hands accepted datagrams to the processor, which takes `ProcessingInput`, `ReceivedPacket`,
  `ReceivedMessageInfo` and `ProcessingLimits`. Because a transport handle can send raw bytes,
  `disallowed-methods` also refuses `async_snmp::transport::RequestTransport::send`,
  `send_with_timeout` and `request_with`: only the client sends on it. Everything else is refused, the PDU types, `ber`,
  `message`, the other `transport` items, `agent`, `handler` and `prelude` included, and so are glob
  imports and renaming imports of the crate. Adding an item to the list is a reviewed change to
  the check. A test asserts the driver's manifest declares write
  model "none" and no write half, and the diagnose half offers no SET tool. This is what is enforced;
  the device's read-only view or community is the backstop if it ever fails (B19).
- **Strict stack policies.** The stack's defaults favour odd agents over safety, so the driver sets
  every client explicitly, and a test asserts the built configuration: `DecodeConfig::STRICT` (no
  trailing bytes, no truncated out-of-range INTEGER or Unsigned32, no empty Counter64 read as zero);
  `ResponseShapePolicy::Strict` (a reply with the wrong count or the wrong OIDs is refused);
  `strict_source(true)` (a reply from any address but the device's is dropped, counted per device
  and raised as a device health alarm, as a BACnet answer from a new address is; F2);
  `CommunityResponsePolicy::Exact`; `allow_unauthenticated_v3_time_correction(false)`; and, on the
  listener, `NotificationVarbindValidation::Strict`. Any decode or shape anomaly makes the points of
  that request fault, "bad value", never a value delivered as good.
- **Time.** The stack's v3 timeliness code reads `std::time::Instant`, which Tokio's paused clock does
  not pause. That is an accepted deviation from the clock-port rule of the conformance kit
  ([driver-model.md](driver-model.md)) and from the drivers path rule's paused-clock line, for those
  code paths only, covered by short real-time tests against a simulated device on loopback;
  the first child also asks upstream for an injectable clock.

## Shape: network, device, point

| Level | What it is | Holds |
| --- | --- | --- |
| Network | One SNMP network on a field interface | Version (v2c or v3), default security, poll pacing, the request budget |
| Device | One agent at an address and port (default UDP 161) | Its credentials, its learned engine id and message size, `sysObjectID`, the profile it uses |
| Point | One object instance, or one column of a table at one index | OID, expected SMI type, decoding, unit, plausible range, poll class |

- **Versions.** v3 with authentication and privacy is the default security level. v2c is allowed per
  network and shown as weak in the posture view, because its community string travels in clear and
  its answers carry no integrity. v1 is not offered.
- **v3 algorithms.** SHA-256 or stronger with AES-128 or stronger by default. SHA-1 is allowed; MD5
  and DES are refused unless the network's "legacy algorithms" setting is on, which the posture view
  shows. These are entries in the settings register ([settings-and-rights.md](settings-and-rights.md)).
- **Credentials** are secrets held by the configuration service under the data key, as Haystack
  credentials are (AIO-17), and never in point tables, logs or the exchange log, which redacts
  community strings and keys. v3 passphrases are stored, since a confirmed replacement device needs
  its keys localized again; localized keys are derived in memory and never stored. The install guide
  tells integrators to give the node a read-only community or a v3 user with a read-only view on the
  device: many UPS network cards ship a community that can write, and objects such as
  `upsShutdownAfterDelay` are writable. The posture view shows, for every SNMP device, that the node
  cannot check this and the integrator must.
- **Addresses.** A device address is an IP literal; no name is resolved. The client binds to the
  address of the field interface its network names, so polls never leave by the management side.
- **Identity.** At first contact the driver reads `snmpEngineID` (v3 discovery, or
  `1.3.6.1.6.3.10.2.1.1.0` over v2c where the agent serves it) and `sysObjectID`, and the device row
  keeps them. After that the driver pins the identity: it seeds the stack's engine cache from the
  device row (`EngineCache::insert_discovered` with the stored engine id and message size), sets the
  cache's lifetime longer than any client lives, and builds a client only after seeding, so a client
  never discovers on its own. Discovery is one unauthenticated exchange, after which the request goes
  out authenticated with keys localized to whatever id came back; a compare made afterwards could not
  keep that first message off an id an attacker chose, so pinning has to come first. The driver
  discovers again only through `rediscover_engine()`, after a person confirms. As a second line of
  defence, the stack itself refuses an authenticated reply whose engine id differs from the client's,
  and the driver compares the cached engine (`EngineCache::get` for the device's address) with the
  device row after every poll cycle; a mismatch is treated as a replaced device, below, never as a refresh. A different
  engine id or `sysObjectID` at the same address is a replaced device: its points go down until the
  known one answers again or a person confirms, as for BACnet (AIO-8, owner question 4), and only a
  confirmation has the new engine id discovered and the keys localized to it.
- **Restarts.** Under v3 a restart is a change in `snmpEngineBoots`, which every authenticated
  message carries. Over v2c, `sysUpTime` is read in every poll cycle, and a drop marks a restart
  unless it falls from within 1% of 2^32: TimeTicks wrap after about 497 days, and that is a wrap,
  not a restart. `sysUpTime` times only the network card, so a restart never says the meter reset:
  it marks every counter point on the device "possibly reset", and the mark clears at that
  counter's first reading after the restart. If that reading is lower than the last one, it is a
  reset: the interval breaks and a person decides, as
  the metering note's rule says for a reset ([metering-energy-emissions.md](metering-energy-emissions.md)).
  The one exception is a previous reading within one expected increment of the counter's modulus
  (2^32 or 2^64), which is a rollover. A drop on a counter not so marked follows the metering
  note's rule unchanged.

## Collection, silence and quality

- **Poll only.** Scalars are read with GET, up to 32 OIDs a request; table rows with GETBULK, with
  max-repetitions equal to 64 divided by the number of columns read, rounded down and at least 1, so
  an answer stays within the 64-varbind cap. After a reply dropped as oversize, or a GETBULK that
  timed out while GETs to the same device were answered, the driver halves the repetitions for that
  device and keeps the smaller value. One request outstanding per device, a 2 s timeout and one retry, a 5 s class floor:
  network cards on UPS and PDU units are slow. All are settings with these defaults.
- **Silence:** stale after three missed refreshes, as for any polled point (driver-model.md,
  "Collection modes and silence").
- **Quality** from the answer, through the manifest's status mapping:

| Answer | Quality and reason |
| --- | --- |
| A value of the expected type within the plausible range | ok |
| Wrong SMI type, or outside the plausible range | fault, "bad value" |
| `noSuchObject` or `noSuchInstance` | down, "missing", as driver-binding names an object that is gone (an outlet or a sensor removed) |
| No answer within the timeout and retry | stale on the silence rule, then down |
| A v3 report of an unknown user, a wrong digest or a decryption error | after three such reports on three consecutive polls (one forged report is not enough), the device down, "credentials refused"; requests back off from 30 s, doubling, to at most 15 min |
| `tooBig` | the stack splits the request; if one OID alone is too big, that point is fault |

- **Decoding.** Integer32, Gauge32 and Unsigned32 are numbers with the profile's scale (many UPS
  objects are in tenths); Counter32 and Counter64 are counters with their modulus; TimeTicks are
  hundredths of a second, converted to seconds; an enumerated INTEGER is a multistate point with the profile's state text; an OCTET STRING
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
  poll class. Where the device states the scale itself, an entry takes its scale, precision and
  status from sibling columns of the same row instead of a fixed scale: for ENTITY-SENSOR-MIB,
  `entPhySensorScale` and `entPhySensorPrecision` give the scale, and the value is used only while
  `entPhySensorOperStatus` is ok, else the point is fault, "sensor unavailable". `entPhySensorType`
  is read with them and must agree with the profile entry's unit, else the point is fault, "wrong
  sensor". The siblings are read
  in the same request as the value, so a value is never scaled by another poll's columns.
- **Tables** are declared once: the index column, an identity column and a template of columns.
  Import walks the index and proposes one point per row through the usual review; a row that appears
  later is a candidate, a row that goes is "missing". Agents may reassign indexes after a restart, so
  the identity column (for ENTITY-SENSOR-MIB, `entPhysicalName` of the same index) is read again after
  every restart and whenever `entLastChangeTime` changes; a row whose identity no longer matches marks
  its points "moved", not ok, until a person reviews them. An empty identity cannot be checked: the
  row's points say "identity unchecked" on the device page and are kept, and a person can bind them
  to the index alone. Renumbered indexes are a difference a person reviews, never a
  silent rematch (driver-binding.md, "Scanning again").
- **Selection.** A profile names the `sysObjectID` prefixes it fits; import proposes the matching
  profile and a person accepts.

Where the profiles live:

| Profile | Where | Why |
| --- | --- | --- |
| Standard MIBs: UPS-MIB (RFC 1628, `1.3.6.1.2.1.33`) and ENTITY-SENSOR-MIB (RFC 3433, `entPhySensorTable`) | Shipped with Kelva as data in `kelva-drivers`, checked by the same schema; a site copies one to change it | IETF objects are public facts; written from the RFCs, no MIB file is copied |
| A vendor's private MIB | The site's configuration, or the public folder of profiles (AIO-1107); carried between sites as one file or in file packs ([engineering-commissioning.md](engineering-commissioning.md)) | A profile is written from what the device answers. No MIB file is copied: vendor MIB files carry their own licences |
| Generated from a MIB file | An offline `kelva` command on the integrator's machine (a later child), using `mib-rs` (MIT OR Apache-2.0) | Keeps the MIB parser off the node; its output is a profile that passes the same schema check and review |

Most PDUs and cooling units publish only private MIBs, so the offline generator is what makes them
quick to bring in; until it exists, an integrator writes the profile by hand or through CSV import
(driver-model.md, "Planned devices and points").

## Discovery and diagnostics

- **No sweep by default.** A person enters device addresses, or imports a plan. A scoped probe of a
  stated range is the Survey class of the driver model (by explicit choice, at most once a minute per
  network, and a person's act beside a BMS): at most 256 addresses a job and paced, it sends one GET of `sysObjectID`, `sysUpTime` and
  `sysName` per address (and v3 engine discovery where the network is v3), and records what answered.
- **Diagnose half:** get, bounded walk, and engine discovery as typed tools of the probe class
  ([troubleshooting-toolbox.md](troubleshooting-toolbox.md)); no SET tool. Requests carry their cause
  and principal and count against the network's diagnose share.

## Notifications (owner question 1, answered)

A trap or inform from a UPS ("on battery") arrives sooner than the next poll. Receiving them needs a
listener on UDP 162, which the node does not open unless a site turns it on
([node-lifecycle-security.md](node-lifecycle-security.md), "What listens"). The owner allowed it
(2026-12-21) on these terms:

- **Off by default.** Its switch and its port are in the node settings file, changed on the box only
  and never a store setting, like every listener ([settings-and-rights.md](settings-and-rights.md),
  “Three homes”; design lead, 2026-12-22, AIO-896). So no remote session and no restore can open it.
  It binds to field interfaces only, the way the HTTPS listener binds its privileged port. While on, it is a row of the exposure statement and the
  firewall profile. On a box with one interface, field and management share it, as for BACnet/IP, and
  the exposure statement says so.
- **Filtered before it is decoded.** A datagram from an address that is no SNMP device of the site is
  dropped and counted before any decoding or v3 digest check. Each configured source is rate-limited
  to 4 datagrams a second and the listener to 64 a second. Both count every datagram that passed the
  source filter, accepted or not, so datagrams from unknown addresses never use the site's budget.
  Datagrams over 8 KiB are dropped.
- **Authenticated as the device.** v3 notifications must authenticate as that device's user and
  engine id. A v2c trap is accepted only where the network allows v2c and only with the device's own
  community.
- **A hint, never a value.** An accepted notification only brings that device's next fast-class poll
  forward. It merges with a poll already pending, never makes a device poll sooner than the class
  floor (5 s) after its last poll, and is charged to the network's collection account like any poll.
  Values still come only from the poll, so a forged trap can at most move a read forward. The
  journal records notifications merged per device per minute, naming the notification OIDs.

**Informs make the node an engine.** For an inform the node is the authoritative SNMP engine, and
the stack answers on its behalf: with a Response, with unauthenticated Reports during discovery and
on security failures (a Report carries the node's engine id), and with `tooBig`. So:

- **The node's engine id** is generated once, when the listener is first turned on, in the
  administratively assigned format of RFC 3411 under Kelva's private enterprise number. The number is
  the one the syslog SD-ID waits on (AIO-806): until it is assigned, the listener accepts traps only
  and refuses to enable informs. That wait is a choice: RFC 3411 recommends the enterprise-number
  layout but does not require it, and the stack's `generate_engine_id()` makes random ids. A stable,
  recognisable id is worth the wait because integrators type it into each device. The engine id and
  its boot count are a record in the node store, at format revision 1, and go into the backup
  bundle. The bundle keeps the old engine id only so that a restored node can name it: the restore
  never reuses it (next point).
- **The boot count** (`snmpEngineBoots`) is stored and increases at every listener start. A restore
  or a replacement box cannot prove that no inform was answered after the bundle was made, so it
  generates a new engine id; the device page then lists the devices whose inform target still names
  the old one.
- **The integrator enters the node's engine id on each device** that sends informs; the device page
  shows it, with the user to configure.
- **Replies go only to configured devices,** at most one Report or `tooBig` per device every 10 s and
  16 a second in all, with a burst of 3 per device so that a discovery and its retry are both
  answered. Nothing is sent to any other address.

Without the listener, alarm objects such as `upsAlarmsPresent` and `upsOutputSource` are polled on the
fast class (5 s), which bounds the delay at the price of a few reads a second per site.

## Settings

The SNMP settings join the register in these groups: the network's version (choosing v2c) and the
legacy algorithms setting in Certificates and cryptography, each a looser change; poll classes,
request sizes, timeouts and retries in Collection; the notification listener's rate limits in
Integration: per source 4 datagrams a second by default, 1 to 16, and in total 64 a second by default,
8 to 256. Lower is the safer direction of both, so raising one is a looser change. The source filter is no setting: it
is the site's configured SNMP devices. The listener's switch and port are in the node settings file.

## Work, once AIO-812 is scheduled

The parent states the outcome; these children are cut when it gets a milestone (one promise each).

1. **Stack adoption and the guards:** the review above, `cargo deny`, the client configuration and its
   test, the `clippy.toml` entries and the source check, and the decoder fuzz target.
2. **The read half:** network, device and point types, polling and request sizing, identity, restarts,
   quality mapping and credentials.
3. **A simulated SNMP device** in `bench/crates/` that the conformance kit runs against, with forging,
   index reassignment and counter wrap among its controls.
4. **Shipped profiles** for UPS-MIB and ENTITY-SENSOR-MIB, with tables and `sysObjectID` selection.
5. **Discovery probe and diagnose tools.**
6. **Notification listener** (owner question 1, answered yes): traps first; informs once the enterprise number is assigned.
7. **Offline profile generator** from MIB files in the `kelva` tool.
8. **`alarms.mirror`** from the UPS-MIB alarm table, later and only if alarm rules on polled points
   prove too coarse.

## Owner decisions

| # | Question | Recommendation | Status |
| --- | --- | --- | --- |
| 1 | Should the SNMP driver open a listener for traps and informs? | Yes, as its own child: off by default, field interfaces only, configured devices only, a hint to poll now and never a value | Answered as recommended (owner, 2026-12-21) |

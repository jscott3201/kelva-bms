# Design note: the BACnet/SC integration hub

Status: all five owner questions answered on 2026-12-20; the owner accepted the note the same day and,
in the build lead's first review, amended question 5: the hub relays nothing between peers. The
stack state of each ask was added the same day. Design only: nothing here is built, and every count
and timing is a starting value for the bench to confirm. It changes nothing before v0.12 First
release.

A BACnet/SC network in the node either **joins** a hub the site already runs (AIO-277, v0.17
Integrate) or, after v0.12 First release, **hosts** one. A hosted hub is an **integration hub**: a
small hub on the field interface that admits only the peers an Administrator enrolled, each of which
reaches the node and nothing else. Its main use is a BACnet/SC capable building management system
(BMS): the BMS adds one SC port whose primary hub is the node, and the node then reaches the BMS and
every network the BMS routes to.

- **Not the site's SC hub, yet.** Field controllers keep the hub they have. A hub that every
  controller depends on needs failover, so the owner decided (2026-12-20, question 1) that the site
  hub is designed later, with the standby pair (supervision note).
- **A node outage cuts only the peers that chose it.** The BMS loses its link to Kelva; its own
  controllers and networks run on.
- **Each peer reaches only the node** (owner, question 5 as amended). The hub never relays a frame
  from one peer to another, so the node carries no traffic between outside systems and standing rule
  5 holds: nothing reaches equipment through the node except the command path.
- **Enrolment, not trust in an issuer.** Each peer is enrolled by its Device UUID, its VMACs and the
  digests of its leaf certificates, so an authority that signed a whole fleet admits only the one
  device enrolled. Enrolment bounds who connects, not who sends: see "What the BMS's routing
  changes".
- **The BMS's existing hub and wiring stay as they are**, but the BMS becomes a router to one more
  BACnet network, the hosted one.
- **Reads, and the node's own writes, use the existing driver and command path.** BMS-only points
  stay read-only ([bms-coexistence.md](bms-coexistence.md), "Writing through the BMS"), and devices
  behind the BMS fall under that note's rules 1 to 4. Nothing outside the node writes to the node's
  own device over the hosted network.

## What this note builds on

| Settled | Where |
| --- | --- |
| BACnet/SC in v0.17 Integrate (moved from v0.12, owner, 2026-12-22) as a node that joins the site's hub; no hub and no direct-connect listener before then | AIO-277 (owner, 2026-12-19) |
| The node as a site SC hub is rejected for v1: it makes the node infrastructure, with failover, before the standby question is settled | [node-lifecycle-security.md](node-lifecycle-security.md), "Options rejected" |
| The site authority's own BACnet/SC issuing CA, the node never signs for others, 90-day leaves, revocation lists, rollover of an issuing CA | [certificates-and-keys.md](certificates-and-keys.md) |
| Standby pair after v0.12 First release; service-class parts restart in place; a restart loop ends in a restricted start | [supervision-recovery.md](supervision-recovery.md) |
| Listeners and ports are node settings in `node.json`, console only; adding a trust anchor is a looser change, local only (case 66) | [settings-and-rights.md](settings-and-rights.md) |
| The node's own BACnet device refuses every write, DeviceCommunicationControl and ReinitializeDevice (F5); a served Load Control object is off by default (B7) | [threat-model.md](threat-model.md), [demand-response.md](demand-response.md) |
| Routes are learned on the port and the write gate checks the router MAC it holds | [driver-binding.md](driver-binding.md) |
| `kelva authority sign` batches, crypto profiles, the key register | [certificate-tooling.md](certificate-tooling.md) |

## What the stack offers

rusty-bacnet already has a standalone hub (`bacnet-transport`, `sc_hub`), read at `dev` f7b6df9:

| Piece | State at f7b6df9 |
| --- | --- |
| Relay | Connect-Request and Accept, heartbeats, relay of NPDUs, address resolution, advertisements and permitted Results between every connected peer; duplicate UUID and VMAC rules of Annex AB (AB.6.2.3). No mode that limits relay to one destination |
| TLS | TLS 1.3 with the stack's key exchange policies, `prefer-hybrid` by default |
| Admission limits | Registered clients, handshakes in progress, and a per-source share of handshakes that applies only once half the handshake slots are taken |
| Admission callback | Synchronous, under the registry lock, before registration; sees the source address, claimed VMAC and UUID, lengths, and whether the client certificate verified |
| Certificate bindings | Per peer: a UUID, its allowed VMACs and SHA-256 digests of its exact leaf certificates. Fixed when the hub starts: nonempty, no overlapping UUID, VMAC or digest, checked only at Connect-Request. No rebind or evict |
| Broadcast budget | Drops broadcasts over budget and counts them; never closes the sender. Unicast relay has no budget |
| Status and sessions | Counts and per-session facts, including the key exchange group; no certificates or keys |

## How it works

1. **An SC network that hosts.** An Administrator adds an SC network of kind "hosts a hub": its
   BACnet network number, its crypto policy, its certificate path (below) and at least one
   enrolment. The node never routes between its networks.
2. **Listener, in `node.json`.** Whether the hub listens, and on which port, are node settings, like
   every listener: console only, never a store setting. The interface must have the field role;
   management, service and remote roles are refused. Default port 443. On a one-interface box whose
   role is both field and management, 443 is the HTTPS listener's, so the console refuses 443 for the
   hub there and offers 8443. The hub accepts any WebSocket path, because some BMS products put a
   path after the hub's address, and requires the BACnet/SC hub subprotocol.
3. **Enrolment.** An enrolment (`pe_`) is one row: a name, the peer's Device UUID, its allowed VMACs,
   up to two leaf digests (current and successor), and the BACnet networks that peer may route to the
   node. Saving refuses a UUID, VMAC or digest already in another enrolment, and a VMAC equal to the
   node's own on that network, because the stack refuses each of those at start. A hosted network
   with no enrolment does not start; its page says so.
4. **Peer to node only.** The hub delivers a peer's unicast only when it is addressed to the node's
   own VMAC, and a peer's broadcast only to the node; it drops everything else and counts it per
   peer. The node's own frames go to their addressed peer, and its broadcasts to every peer. Until the
   stack offers that relay policy (Ask 7, rusty-bacnet #3179), a hosted network admits **one** enrolled peer: with one
   peer there is no one to relay to, and the hub's own relay cannot carry anything between outside
   systems. Saving a second enrolment is refused until Ask 7 lands.
5. **An enrolment change restarts the hub.** The stack's bindings are fixed at start, so adding,
   changing or removing an enrolment restarts the hosted hub: the peer reconnects, and a removed peer
   is refused at its next Connect-Request. The restart is a planned one and does not count toward the
   park limit. Ask 6 (rusty-bacnet #3178) would make it a live replacement that closes only sessions no longer allowed.
6. **Caps.** Default 8 registered clients (ceiling 32) once Ask 7 lands, 1 before it; 16
   handshakes. The stack's per-source share applies only past half the handshake slots, so one source
   can hold 8 of 16. The broadcast budget is on: it drops a flooding peer's broadcasts, never its
   session. Unicast from a peer to the node gets its own budget per peer (part of Ask 7), on top of
   the node server's request limits.
7. **The node's own port** is attached to its own hub inside the process (Ask 1), never by dialling
   itself over loopback. Its Network Port object then serves the hub function rows. There is no
   loopback fallback, so the hosted hub cannot ship before Ask 1 (rusty-bacnet #3176) lands. The hosted network
   accepts no direct connections and advertises no direct-connect URIs: a direct connection would
   bypass the hub's enrolment check, and it is no path for writes either, since the node's device
   refuses them (point 9).
8. **Over the hub.** The BMS, and every device on a network an enrolment lists, is a device on this
   network for the driver, under its discovery bounds, reads, watches and health. The driver takes a
   route (I-Am-Router-To-Network) only from the VMAC of the enrolment that lists that network, and
   alarms on any other, so no peer can answer for networks it was not enrolled for and move the router
   MAC the write gate holds. The node's own writes go through the command path, within the rules
   above.
9. **The node's own device refuses writes on this network** (owner question 4). A server policy
   refuses every mutation, DeviceCommunicationControl and ReinitializeDevice arriving over the hosted
   network's port, routed or not, with a test. The policy knows the port from an ingress port id the
   stack adds to its policy contexts (Ask 8, rusty-bacnet #863): today the mutation context carries the source MAC, the source
   network, the provenance and the trust, and a request relayed by the node's own hub has the same
   provenance as one relayed by a hub the node joins, while a 6-byte VMAC looks like a 6-byte
   BACnet/IP MAC. Like Ask 1, Ask 8 must land before the hosted hub ships. This includes a served Load Control object: a BMS shed
   request reaches the node over a BACnet/IP network, under B7, until the later note below. Write
   rights for enrolled peers wait for Ask 2 and a design note of their own, which defines the
   principal kind, the level, the claim and the audit row. Ask 2 alone names only the peer that
   handed the hub a frame: a request the BMS routes onto the hosted network would carry the BMS's
   identity, not its source's, so that note must refuse or separately authenticate routed origins.
10. **Failover.** The node is the primary hub of the BMS's port. The BMS may name its own hub as
    failover, or none. The node offers a failover hub only with the standby pair.

The peer-to-node rule departs from Annex AB, under which a hub relays between all its connected
nodes. A conformance listing of the hub function would test relay between peers, so the hosted hub
does not claim one. The node's Network Port rows still say what it is.

## What the BMS's routing changes

- The BMS announces the hosted network on its other networks, so every device the BMS routes can send
  to the node's SC port through the BMS. Enrolment bounds who connects, not who sends; the node's
  device refuses writes from all of them (point 9).
- If the BMS also routes the node's BACnet/IP field network, the node may hear its own I-Am come back
  through the BMS. The duplicate-instance alarms (B4, F2) then fire. The exposure statement names the
  hosted network and the networks each enrolment lists. Bench item below.

## Certificates

The hosted network has its own key and leaf, separate from any network the node joins, with TLS
server and client use. Two paths:

| Path | Signs the node's hub certificate | Signs the BMS's certificate | Trust added on the node | The BMS imports | Use when |
| --- | --- | --- | --- | --- | --- |
| A, the BMS's authority (default, owner question 3) | The BMS's SC authority, from the node's signing request | Its own authority, as today | The BMS's SC CA, as a trust anchor for this network only: local only (case 66) | Nothing beyond the hub address | The BMS already runs SC or has its own authority |
| B, the site authority | `kelva authority`, BACnet/SC issuing CA | `kelva authority`, from the BMS's signing request: a person first enrols the Device UUID (a `pe_` row with no digest), `kelva certs request` takes the BMS's request into the next node-signed batch, `sign` issues it because the UUID is listed, and the person adds the issued leaf's digest locally ([certificates-and-keys.md](certificates-and-keys.md)) | None beyond the site chain | The site's BACnet/SC issuing CA, into a free issuer slot | The BMS has no SC authority, or the site wants one authority |

- **`kelva certs sc-kit <network>`** exports what the BMS side needs: the hub address and any
  failover, the node's signing request on path A or the issuing CA on path B, and fingerprints to
  compare. Public material only, never a key. [certificate-tooling.md](certificate-tooling.md) defines it, with the
  `sc hub peer` purpose and the crypto profile row for a hosted hub.
- **Peer digests in the key register.** A digest of a peer's leaf is neither a key (`ky_`) nor a
  certificate (`ce_`), so enrolments are their own row kind: the enrolment (`pe_`), whose leaf digests
  are trusted key digests ([certificates-and-keys.md](certificates-and-keys.md), “Two words, two senses”), of the purpose
  `sc hub peer` that the key register gains in v0.4 Serve ([certificate-tooling.md](certificate-tooling.md)).
  Source: entered by a person, or read from a certificate the person uploads. Life: until removed.
  Rotation: add the successor digest, then remove the old one after the switch. No renewal loop: the
  peer's authority renews its leaf, and the node alarms before the enrolled leaf ends (Ask 5).
- **Removal** restarts the hub (How it works, point 5); lists apply on top once the stack checks them
  on the accept side (Ask 3).
- **A peer leaf that expires mid-session.** Once Ask 5 gives the end date, the node restarts the hub
  at that time so the expired peer is refused, until Ask 6 lets it close one session.
- Under a profile that requires hybrid key exchange, a hosted hub goes `hybrid-required` only once
  every enrolled peer's session shows a hybrid group (settings case 83).

## Rights, settings and origin

| Item | Where | Right | Change from a remote session |
| --- | --- | --- | --- |
| Hub listens, port | `node.json` | Console | Never (listeners are console only) |
| Add an enrolment, a digest, or a routed network to one | Store, Certificates and cryptography | Administrator, that group's Change settings right and Administer access, with a fresh sign-in and a reason, people only | Refused: `setting_remote_cannot_widen` (case 75) |
| Remove an enrolment, a digest or a routed network | Store, Certificates and cryptography | Administrator, that group's Change settings right and Administer access, with a fresh sign-in and a reason | Allowed (case 76) |
| Path A trust anchor | Store, Certificates and cryptography | Administrator, Manage certificates | Refused (case 66) |
| Client cap, handshake cap, broadcast budget | Store, Collection (the hosted network's settings) | Engineer to lower; raising also needs Administer access | Raising refused (case 77) |
| Absent-peer alarm delay | Store, Collection (the hosted network's settings) | Engineer | Allowed |
| Network number | Store, Collection (the hosted network's settings) | Administrator | Refused: it has no safer direction (case 77) |

## Supervision and health

- The hub is a **service-class** part: it restarts in place, backs off, and is parked after 3
  unplanned ends in 10 minutes. Planned restarts for an enrolment change do not count.
- **A parked hub.** The hosted network goes down with the cause "hub parked", never "no answer".
  Claims on devices behind it follow the release-retry and abandoned-release path of command
  authority. A restricted start brings the hosted hub up with the driver write half, before its
  release sweep, because the hub is that network's transport; if the hub cannot start, those claims
  take the abandoned-release path and their alarm names the cause.
- The hub waits for a trusted clock before it starts, as an SC dial does.
- Health points: hub running, peers connected, refusals by cause (the stack's record per source),
  frames dropped by the peer-to-node rule, broadcasts dropped. Per enrolment: session state, key
  exchange group, leaf end date.
- Alarms at Medium: an enrolled peer absent past a setting (default 10 minutes); a burst of refused
  handshakes; a route offered for a network its enrolment does not list. An enrolled leaf near its end
  raises "certificate near expiry" as the certificates note sets it: Low at 30 days, Medium at 7, on
  the same thresholds setting.

## Threats

Added to the threat model as B12 to B17.

| # | Threat | Answer | Test |
| --- | --- | --- | --- |
| B12 | Anyone on the field network opens TLS to the hub | Handshake caps; no enrolment, no registration; no BACnet traffic before Connect-Accept | S2 (Connect-Request and frame parsers), S8 |
| B13 | An enrolled peer floods broadcasts or requests | Broadcast budget drops broadcasts; a unicast budget per peer toward the node (Ask 7) and the server's request limits; counts per peer | S8 with a flood generator |
| B14 | A peer answers for networks it was not enrolled for and moves the held router MAC | Routes only from the enrolment that lists the network; alarm otherwise | S8 |
| B15 | A write, DeviceCommunicationControl or ReinitializeDevice to the node's device over the hosted network, routed or not | Server policy refuses every mutation on that port, known by the ingress port id (Ask 8) | S8 |
| B16 | The node carries frames between two outside systems, such as a write from one peer to a controller another routes | One enrolled peer until Ask 7; then the peer-to-node rule; dropped frames counted per peer | S8 |
| B17 | An enrolled peer is treated as a principal | It is none of the principal kinds; the authorization matrix gains the enrolled-peer row, refused for every operation | S1 |

## Tests

Standing rule 1 applies to the build: bad input, loss of a peer, restart.

- Bad input: a Connect-Request with an unenrolled UUID, an enrolled UUID with a wrong leaf, a VMAC not in
  its enrolment, a duplicate enrolment at save, a VMAC equal to the node's, zero enrolments, and a
  second enrolment before Ask 7.
- Peer to node: a peer's unicast to another VMAC and its broadcast reach no other peer, once Ask 7
  allows two.
- Loss of a peer: the absent-peer alarm; a peer that returns; a removed peer refused after the
  restart.
- Restart: an enrolment change restarts the hub without counting toward the park limit; three
  unplanned ends park it, the network goes down "hub parked", and claims behind it take the
  abandoned-release path; a restricted start brings the hub up before its sweep.
- Writes: every mutation on the hosted port refused, routed and direct; Load Control refused there.
- Routes: a route for a network the enrolment does not list refused and alarmed; the write gate keeps
  the listed router MAC.

## Asks of rusty-bacnet

The stack's lead checked asks 1 to 5 against its code on 2026-12-20: one is built, two are half
built, one is in an open issue and one is not built. Asks 6 and 7 were filed the same day; Ask 8 came from review and joined #863.

| # | Ask | Why | Stack state (2026-12-20) |
| --- | --- | --- | --- |
| 1 | Attach the device's own SC port to a hub in the same process, with the hub function rows (Y14, Y15, Y17) | No loopback dial; honest Network Port rows | Half built: the rows exist; the attachment is rusty-bacnet #3176, later, after a design note and security review |
| 2 | On an NPDU the hub relays to that attached port, the hub's verified binding (UUID, enrolment, leaf digest) as the request's principal | A first step to per-peer write rights; it names only the peer that handed the hub a frame, never a routed source. Demand response's open ask, to filter Load Control writes by writer (AIO-58), needs the same | Not built; waits on ask 1, part of #3176 |
| 3 | Revocation lists on the hub's accept side | The certificates note's ask 1 (#3167), on the hub side | In #3167's decision, with tests for both sides (0.18.0) |
| 4 | A bounded record of refused requests per source (Y23) | The network page lists refused peers and why | Built: a 16-entry ring per source with cause and time |
| 5 | Session facts with the peer leaf's digest and end date, and the negotiated key exchange group | Renewal alarms; closing an expired peer; the hybrid precondition | Half built: the key exchange group is in `sessions()`; digest and end date are #3177 (0.18.0) |
| 6 | Replace the certificate bindings of a running hub, closing sessions they no longer allow | An enrolment change without dropping every peer | Filed: rusty-bacnet #3178, later |
| 7 | A relay policy that delivers peers' frames only to one destination (the attached local port) and drops the rest, with counts per peer; the local port's frames still reach every peer; and a unicast budget per peer in the peer-to-node direction | Peer-to-node only (owner question 5 as amended); lifts the one-peer limit; B13 | Filed: rusty-bacnet #3179, later |
| 8 | The receiving port (its Network Port identifier, or an id the host maps to one) in every server policy context and in the ReinitializeDevice check | The server policy of point 9 refuses mutations, DeviceCommunicationControl and ReinitializeDevice by port; B15 | Folded into rusty-bacnet #863 (0.17.0 plan, backlog): an unknown port is empty, never guessed |

## Owner questions

| # | Question | Answer |
| --- | --- | --- |
| 1 | An integration hub for enrolled peers, or the site's SC hub for field controllers? | Decided 2026-12-20 (owner): the integration hub first; a site hub is designed later with the standby pair |
| 2 | When? | Decided 2026-12-20 (owner): after v0.12 First release, beside the site link; a stack hub joins the bench earlier for AIO-277 |
| 3 | Default certificate path? | Decided 2026-12-20 (owner): A, the BMS's own authority signs the node's request; B stays an option |
| 4 | May a peer write to the node's served objects? | Decided 2026-12-20 (owner): no, until Ask 2 lands and a note defines the write rights (point 9) |
| 5 | Do enrolled peers relay to each other? | Decided 2026-12-20 (owner), amended the same day in review: no; each peer reaches only the node, so standing rule 5 holds as written |

## Open for the bench

- Whether a BMS supervisor that already runs its own SC network can add a second SC port whose
  primary hub is the node. Most sites run no SC network yet, so the common case is a first SC port.
- Whether the node hears its own I-Am back through a BMS that also routes its BACnet/IP field
  network, and how the duplicate-instance alarms read then.
- The caps, the broadcast budget and the absent-peer delay against a BMS that routes several
  networks.

## Options rejected

| Option | Why not |
| --- | --- |
| The node as the site's SC hub before the standby pair | Every controller would depend on one box with no failover |
| Admitting every certificate an enrolled issuer signed | A BMS authority often signs a whole fleet; enrolment keeps the hub to the devices chosen |
| The node's port dialling its own hub over loopback TLS | A second TLS session for nothing, and the port could not tell peers apart |
| Relay between enrolled peers, as Annex AB's hub does | The node would carry writes to equipment outside the command path (standing rule 5); owner question 5 as amended |
| Direct connections on the hosted network | They bypass the hub's enrolment check |
| One server instance per port, so the hosted port's policy needs no port id | The hosted network would carry a second BACnet device with its own instance and object list, so the node would no longer be one device on its networks |
| A hub run off site that the BMS dials | Puts an off-site service in the field path; the site link keeps everything off site a reader of the node |

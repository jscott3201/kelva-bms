# Design note: the BACnet/SC integration hub

Status: all five owner questions answered on 2026-12-20, each as recommended; the owner accepted the note on 2026-12-20. The stack state of each ask was added the same day. Design only: nothing here is built, and every count
and timing is a starting value for the bench to confirm. It changes nothing in the first release.

A BACnet/SC network in the node either **joins** a hub the site already runs (AIO-277, the first
release) or, after the first release, **hosts** one. A hosted hub is an **integration hub**: a small
hub on the field interface that admits only the peers an Administrator enrolled. Its main use is a
BACnet/SC capable building management system (BMS): the BMS adds one SC port whose primary hub is
the node, and the node then reaches the BMS and every network the BMS routes to, with no change to
the BMS's existing networks.

- **Not the site's SC hub, yet.** Field controllers keep the hub they have. A hub that every
  controller depends on needs failover, so the owner decided (2026-12-20, question 1) that the site
  hub is designed later, with the standby pair (supervision note).
- **A node outage cuts only the peers that chose it.** The BMS loses its link to Kelva; its own
  controllers and networks run on.
- **Enrolment, not trust in an issuer.** Each peer is pinned by its Device UUID, its VMACs and the
  digests of its leaf certificates, so an authority that signed a whole fleet admits only the one
  device enrolled.
- **No new kind of traffic.** The BMS's objects and the devices behind it are read, watched and
  written through the existing driver and command path.

## What this note builds on

| Settled | Where |
| --- | --- |
| BACnet/SC in the first release as a node that joins the site's hub; no hub and no direct-connect listener in the first release | AIO-277 (owner, 2026-12-19) |
| The node as a site SC hub is rejected for v1: it makes the node infrastructure, with failover, before the standby question is settled | [node-lifecycle-security.md](node-lifecycle-security.md), "Options rejected" |
| The site authority's own BACnet/SC issuing CA, the node never signs for others, 90-day leaves, revocation lists, rollover of an issuing CA | [certificates-and-keys.md](certificates-and-keys.md) |
| Standby pair after the first release; service-class parts restart in place | [supervision-recovery.md](supervision-recovery.md) |
| Adding a trust anchor is a looser change, local only (case 48) | [remote-administration.md](remote-administration.md), [settings-and-rights.md](settings-and-rights.md) |
| `kelva certs sc-kit`, `kelva authority sign` batches, the key register | `certificate-tooling.md` (open in its own pull request) |

## What the stack offers

rusty-bacnet already has a standalone hub (`bacnet-transport`, `sc_hub`), read at its `dev` branch
on 2026-12-20:

| Piece | State |
| --- | --- |
| Relay | Connect-Request and Accept, heartbeats, relay of NPDUs, address resolution, advertisements and permitted Results; duplicate UUID and VMAC rules of Annex AB (AB.6.2.3) |
| TLS | TLS 1.3 with the stack's key exchange policies, `prefer-hybrid` by default |
| Admission limits | Registered clients, handshakes in progress, and handshakes per source address while busy; zero is a configuration error |
| Admission callback | Synchronous, under the registry lock, before registration; sees the source address, claimed VMAC and UUID, lengths, and whether the client certificate verified; a deny answers with a NAK and leaves an incumbent alone |
| Certificate bindings | Per peer: a UUID, its allowed VMACs and SHA-256 digests of its exact leaf certificates |
| Broadcast rate policy, graceful stop, handshake deadlines | Built, with counters |
| Status and sessions | Counts and per-session facts, with no certificates or keys |

What it lacks is listed under "Asks".

## How it works

1. **An SC network that hosts.** An Administrator adds an SC network of kind "hosts a hub": its
   BACnet network number, its listener port, its crypto policy and its certificate path (below). A
   node may also have SC networks that join hubs; it never routes between its networks.
2. **Listener.** The hub listens on the field interface role only, on a port setting (default 443;
   8443 where 443 is taken on that interface). Binding it to the management role or to a remote
   road is refused at save. It accepts any WebSocket path, because some BMS products put a path
   after the hub's address, and requires the BACnet/SC hub subprotocol.
3. **Enrolment.** Only enrolled peers get in. An enrolment is one row: a name, the peer's Device
   UUID, its allowed VMACs and up to two leaf digests (current and successor). The rows feed the
   stack's certificate bindings and the admission callback. A certificate that verifies but matches
   no enrolment is refused and counted.
4. **Caps.** Default 8 registered clients (ceiling 32), 16 handshakes, 4 per source address. The
   broadcast rate policy is on, so a routing BMS that floods discovery is cut off at the hub.
5. **The node's own port.** The node's SC port is attached to its own hub inside the process, never
   by dialling itself over loopback. Its Network Port object then serves the hub function rows.
6. **Over the hub.** The BMS, and every device on a network it routes to, is a device on this
   network for the driver, under the driver's discovery bounds, reads, watches and health. Writes
   go through the command path like any other write. The BMS can read the node's own served
   objects over the same hub.
7. **Writes to the node's served objects.** Read-only on a hosted network until the hub's verified
   peer identity reaches the node's port (Ask 2); then each enrolment carries what that peer may
   write, under the northbound serving rules.
8. **Relay between peers.** Enrolled peers reach each other through the hub, as any hub relays.
   Enrolment and the cap keep that set to what an Administrator chose, and the network page lists
   each peer with its traffic counts.
9. **Failover.** The node is the primary hub of the BMS's port. The BMS may name its own hub as
   failover, or none. The node offers a failover hub only with the standby pair.

## Certificates

The hosted network has its own key and leaf, separate from any network the node joins, with TLS
server and client use. Two paths:

| Path | Signs the node's hub certificate | Signs the BMS's certificate | The BMS imports | Use when |
| --- | --- | --- | --- | --- |
| A, the BMS's authority (default) | The BMS's SC authority, from the node's signing request | Its own authority, as today | Nothing beyond the hub address | The BMS already runs SC or has its own authority |
| B, the site authority | `kelva authority`, BACnet/SC issuing CA | `kelva authority`, from the BMS's signing request | The site's BACnet/SC issuing CA, into a free issuer slot | The BMS has no SC authority, or the site wants one authority |

`kelva certs sc-kit <network>` exports what the BMS side needs: the hub address and any failover,
the node's signing request on path A or the issuing CA on path B, and fingerprints to compare.
Public material only, never a key. On path B the BMS's request rides the same `kelva authority sign`
batch and renewal round as field devices: a hosted network is one more enrolled network.

- **Removal is immediate.** Deleting an enrolment refuses the peer at its next handshake and closes
  its session; no revocation list is needed. Lists apply on top once the stack checks them on the
  accept side (Ask 3).
- **Renewal of a peer's leaf** is add then remove: the successor digest is added, the old one
  removed after the switch. The node alarms 30 and 7 days before an enrolled leaf ends (Ask 5).
- **Key register.** Peer pins are rows of their own purpose, `sc hub peer`, so the certificates page,
  `kelva certs doctor` and the profile drift list show them.
- Under a profile that requires hybrid key exchange, a hosted hub goes `hybrid-required` only once
  every enrolled peer's session shows a hybrid group (settings case 64).

## Rights, settings and origin

| Act | Right | Origin |
| --- | --- | --- |
| Turn a hosted hub on, or raise its caps | Administrator, Administer node | Local only: it opens a listener (looser change) |
| Add an enrolment, or a digest to one | Administrator, Manage certificates, people only | Local only, like adding a trust anchor (case 48) |
| Remove an enrolment or a digest; turn the hub off; lower caps | Administrator | Remote allowed, with fresh sign-in |
| Read the network page and sessions | Viewer and above | Any |

Enrolments sit in the "Certificates and cryptography" safety group; hub on, port, caps, broadcast
rate and the absent-peer alarm delay sit with the BACnet network settings.

## Supervision and health

- The hub is a **service-class** part: it restarts in place, backs off, and is parked after 3 ends
  in 10 minutes. Peers see a link loss; the core and other networks run on.
- The hub waits for a trusted clock before it starts, as an SC dial does.
- Health points: hub running, peers connected, refusals by cause. Per enrolment: session state,
  key exchange group, leaf end date.
- Alarms at Medium: an enrolled peer absent past a setting (default 10 minutes); a burst of refused
  handshakes; an enrolled leaf 30 and 7 days from its end.

## Threats

| Threat | Answer |
| --- | --- |
| Anyone on the field network opens TLS to the hub | Handshake caps per source; no enrolment, no registration; no BACnet traffic before Connect-Accept |
| A stolen enrolled leaf | Remove the enrolment; 90-day lives on path B |
| A routing BMS floods broadcasts or discovery | Hub broadcast rate policy, then the driver's own limits |
| A peer writes to the node's served objects | Read-only until peer identity reaches the port (Ask 2) |
| The node carries traffic between two outside systems | Only enrolled peers, cap 8 by default, every peer and its counts on the network page |

## Asks of rusty-bacnet

The stack's lead checked each ask against its code on 2026-12-20; two are built, two half built and
one sits in an open issue.

| # | Ask | Why | Stack state (2026-12-20) |
| --- | --- | --- | --- |
| 1 | Attach the device's own SC port to a hub in the same process, with the hub function rows (Y14, Y15, Y17) | No loopback dial; honest Network Port rows | Half built: the rows exist; the in-process attachment is rusty-bacnet #3176, later, after a design note and security review |
| 2 | On an NPDU the hub relays to that attached port, the hub's verified binding (UUID, enrolment, leaf digest) as the request's principal | Per-peer authorization of writes to served objects; today a relayed request carries none | Not built. Waits on ask 1, because over TLS a hub has no standard way to say who sent a frame; part of #3176 |
| 3 | Revocation lists on the hub's accept side, with the policies already agreed for the dialling side | One chain rule on both sides | In #3167's decision, with tests for both sides (0.18.0) |
| 4 | A bounded record of refused requests per source (Y23) | The network page lists refused peers and why | Built: a 16-entry ring per source with cause and time, read as the port property or through a public trait |
| 5 | Session facts with the peer leaf's digest and end date, and the negotiated key exchange group | Renewal alarms; the hybrid precondition | Half built: the key exchange group is in `sessions()`; digest and end date are #3177 (0.18.0), which also tests that a path after the hub address keeps working |

Because ask 2 waits on ask 1, served objects stay read-only on a hosted network (owner question 4)
until #3176 lands.

## Owner questions

| # | Question | Answer |
| --- | --- | --- |
| 1 | An integration hub for enrolled peers, or the site's SC hub for field controllers? | Decided 2026-12-20 (owner): the integration hub first; a site hub is designed later with the standby pair |
| 2 | When? | Decided 2026-12-20 (owner): after the first release, beside the site link; a stack hub joins the bench earlier for AIO-277 |
| 3 | Default certificate path? | Decided 2026-12-20 (owner): A, the BMS's own authority signs the node's request; B stays an option |
| 4 | May a peer write to the node's served objects? | Decided 2026-12-20 (owner): read-only until Ask 2 lands, then per-enrolment write rights |
| 5 | Do enrolled peers relay to each other? | Decided 2026-12-20 (owner): yes, as any hub does, within enrolment and the cap |

## Open for the bench

- Whether a BMS supervisor that already runs its own SC network can add a second SC port whose
  primary hub is the node. Most sites run no SC network yet, so the common case is a first SC port.
- The caps and the absent-peer delay against a BMS that routes several networks.

## Options rejected

| Option | Why not |
| --- | --- |
| The node as the site's SC hub before the standby pair | Every controller would depend on one box with no failover |
| Admitting every certificate an enrolled issuer signed | A BMS authority often signs a whole fleet; pins keep the hub to the devices chosen |
| The node's port dialling its own hub over loopback TLS | A second TLS session for nothing, and the port could not tell peers apart |
| A hub that relays only to and from the node | Not a hub as Annex AB defines one; enrolment already bounds who is there |
| A hub run off site that the BMS dials | Puts an off-site service in the field path; the site link keeps everything off site a reader of the node |

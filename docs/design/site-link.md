# Design note: the site link

Status: all seven owner questions answered on 2026-12-20, each as recommended; the owner accepted the note on 2026-12-20. Design only: nothing here is built or
measured, and every timing and count is a starting value for the bench to confirm.

The site link lets people, agents and services off site reach a node without a VPN and without an
inbound port. It is one outbound connection from the node to a relay. Everything that crosses it is
an ordinary client of the node's own HTTPS listener, with end-to-end TLS through a relay that sees
only ciphertext. It ships after the first release (decided 2026-12-20); remote work before then
runs over the VPN roads of `remote-administration.md`, under the same
rules.

- **No new surface.** The link carries the API, the event stream, `/mcp` and the workspace, and
  nothing else listens behind it.
- **Data out is a pull by cursor.** Anything off site reads the journal, the stream and sealed
  history files through the link and resumes from its own cursor. The node keeps every record
  durably, so an outage only grows the reader's lag.
- **Control in stays inside command authority.** Writes through the link are a site setting, off by
  default. When on, they pass every check a remote write passes.
- **Post-quantum key exchange from the first build**, and a link key of its own, made at pairing on
  site.

## What this note builds on

| Settled | Where |
| --- | --- |
| The outbound site link and a self-hosted relay are open; a hosted relay is a separate service | AIO-51 |
| QUIC first on UDP 443 with a required WebSocket over TLS fallback on TCP 443; a bench spike chooses the QUIC library and may drop QUIC if its burden outweighs its use | AIO-51, AIO-356 |
| A blind relay with end-to-end TLS to the node; the node holds a certificate for its relay name, obtained by a delegated ACME DNS challenge, and watches Certificate Transparency for it | AIO-381 |
| Writes through the site link are a site setting, off by default; Emergency and restore stay local | [command-authority.md](command-authority.md), owner question 8; [configuration-identity.md](configuration-identity.md), case 35 |
| Requirements L1 to L7 | [threat-model.md](threat-model.md), section 6 |
| Origin remote, road `site-link`; the remote flag on grants; access windows for outside parties | `remote-administration.md` |
| History off the node is a manifest cursor and a fetch by digest | [histories.md](histories.md) |
| The event stream resumes from the node's one journal by sequence number | [api-agent-interface.md](api-agent-interface.md) |
| Agent writes carry a lease of at most 60 minutes, released by the node when not renewed | command-authority.md, Leases |
| `/mcp` admits agent principals only; remote calls need the remote flag | `agent-experience.md` |

## Two layers

| Layer | Ends | Authenticated by | Carries |
| --- | --- | --- | --- |
| Outer tunnel | Node and relay | Node: the site-link key. Relay: the key the node pinned at pairing, and its public certificate | Streams, keepalives, and the relay's note of each client's address (recorded, never trusted) |
| Inner session | Client and node | Node: its relay-name certificate. Client: sign-in, agent credential or service credential | HTTPS API, event stream, `/mcp`, workspace, history files |

1. **The node dials out.** The link task opens one QUIC connection to the relay name it was paired
   with, on UDP 443, and both ends authenticate.
2. **A client dials the relay name.** A browser, an agent host or a service opens TLS to the
   node's name under the relay's domain on TCP 443. The relay reads only the server name in the
   client hello.
3. **The relay opens a stream** on the node's tunnel for each client connection and copies bytes
   both ways. It never holds a session key.
4. **The node terminates** the client's TLS on its site-link listener, the third listener of
   [node-lifecycle-security.md](node-lifecycle-security.md), with origin remote and road
   `site-link`. Sign-in, the second factor, the remote flag, access windows and every Cedar check
   apply as for any remote session.
5. **When UDP is blocked**, the node carries the same QUIC packets over one WebSocket to the relay
   on TCP 443 (decided 2026-12-20, owner question 2). Nothing above step 1 changes.

The relay can route, count and drop. It cannot read a session, forge a command or sign in as anyone
(requirement L2).

## Transports

QUIC gives streams with their own flow control and priority, connection migration across an address
change, and one handshake for many sessions. The rest were weighed and set aside:

| Option | Why not the link |
| --- | --- |
| A message broker (MQTT) | The broker terminates TLS and sees every message, which breaks the blind relay. MQTT stays a protocol driver for later |
| gRPC | A second API beside the HTTP API, and the node would be the gRPC client for a call that starts off site |
| WebTransport | Built for a browser talking to a server; no browser talks to the node over the tunnel itself, and its HTTP/2 form is still a draft |
| HTTP reverse tunnels, MASQUE | Drafts with no maintained Rust implementation yet |
| A VPN | Already a remote road (`host-vpn`, `site-vpn`); the link exists so a site need not run one |

The spike (AIO-356) chooses between quinn with our own relay and iroh with a self-hosted relay, and
measures the WebSocket path at 2% loss and behind a TLS-inspecting proxy. Enterprise proxies often
block UDP 443, so the WebSocket path will be the normal path at many commercial buildings, not an
edge case.

## Pairing and keys

**The site-link key** is a key record of its own (`ky_`, purpose "site link"): an Ed25519 and
ML-DSA-65 pair, with no certificate from the site authority. The node signing key never signs a
live challenge, so it signs one statement that binds the site-link key to the node, and a verifier
can chain the link key to the node's published keys. Rotating the link key is a re-pair.

**Pairing** (decided 2026-12-20, owner question 3):

1. The relay's operator issues a one-time pairing code (`kelva-relay pair` on a self-hosted relay).
2. An Administrator on site, at the console or in a site-network session, enters the relay name and
   the code. Pairing from a remote session is refused, like every other widening
   ([settings-and-rights.md](settings-and-rights.md), case 48).
3. The node makes the site-link key, sends its public keys and the signed statement, and pins the
   key the relay returns.
4. The relay's public certificate for its name must also validate, and its key must match the pin,
   so a mis-issued public certificate alone cannot impersonate the relay (requirement L6). A
   self-hosted relay meets the same checks (L7).
5. Unpairing narrows, so it is allowed remotely with a fresh second factor. Pairing again is local.

**Mutual authentication through an inspecting proxy.** After the outer TLS handshake, node and relay
each sign the other's fresh challenge with their pinned keys, Ed25519 and ML-DSA-65, and both
signatures are checked. A site whose proxy inspects TLS adds the proxy's authority as a trust
anchor with purpose "site link, outer tunnel only", under the Manage certificates right: added
locally only, removable remotely. The inner sessions never consult it, so the proxy sees tunnel
framing and still-encrypted sessions.

**Key exchange policy** (decided 2026-12-20, owner question 5), a per-surface setting in the safety group "Certificates
and cryptography":

| Surface | Default | Setting |
| --- | --- | --- |
| Outer tunnel | TLS 1.3, prefer hybrid X25519MLKEM768 | May be tightened to hybrid required |
| Inner session, our own clients (agent hosts, services) | TLS 1.3, hybrid required | Fixed |
| Inner session, browsers | As the management listener: TLS 1.3, hybrid first | As the management listener |

The relay-name certificate carries classical signatures until public authorities issue ML-DSA; the
challenge layer above is post-quantum already. The node names its key exchange groups explicitly
and never relies on a library default.

## Data out

Anything off site that holds a copy of a node's data is a reader with a cursor, not a destination
the node pushes to (decided 2026-12-20, owner question 1). One API, one set of rights, and no further outbox.

| Data | Read through the link as | Resumes by |
| --- | --- | --- |
| Live values | The event stream or `kelva_watch` | Snapshot, then changes since the cursor |
| Alarms, cases, claims, deployments, audit | The event stream from the journal | Last sequence number seen |
| History | The sealed-file manifest after a cursor; each file by digest | Manifest cursor; a half-fetched file restarts by byte range |
| Site model, settings, reports | Ordinary read operations | Revision numbers |

A reader states its cursor on each read. The node keeps three health points for the link (AIO-382):
link state, path (QUIC or TCP), and, per paired off-site reader, how far its copy lags. A Node alarm
warns when a lag nears the retention of the hot store, so nothing is pruned before the reader has
it. Store-and-forward needs nothing more: journal, history and audit are already durable on the
node.

## Control in

A write through the link is a write from origin remote, road `site-link`.

- Refused unless the site setting allows writes through the link. The floors of
  `remote-administration.md` stay: no Emergency, no restore, node settings and recovery at the
  console.
- Every check of [command-authority.md](command-authority.md) applies: right, level, bounds, write
  budget, qualification and both stop switches.
- An agent's write rides its lease. When the link drops the agent cannot renew, and the node
  releases the point by itself.
- A person's override placed through the link keeps its own end date when the link drops (decided
  2026-12-20, owner question 4). The node never releases a person's deliberate act because a network blinked.

## Behaviour on a bad network

The link task is supervised like a driver: it may fail, and it never holds up a scan thread, a store
writer or a release.

| Behaviour | Starting value | Why |
| --- | --- | --- |
| First try | QUIC; if no handshake within 500 ms, start the WebSocket path too and keep the first to finish | A blocked UDP path costs half a second, not a timeout |
| Back to QUIC | Retry QUIC every 10 minutes while on TCP; move only between sessions | TCP-only sites pay nothing |
| Keepalive | Every 15 s | Many small routers drop an idle UDP mapping after about 30 s |
| Idle timeout | 45 s without a packet | Three missed keepalives |
| Reconnect | 1 s, doubling to 5 minutes, with full jitter | A relay restart brings no thundering herd |
| Address change | QUIC connection migration; on TCP, reconnect | A DHCP renewal or a failover uplink keeps sessions on QUIC |
| 0-RTT | Off | Replayable early data has no place on a path that carries commands |
| Streams accepted | 64 at once, 8 per client address the relay reports | One noisy client cannot crowd out the rest |
| Priority | Sessions and `/mcp`, then the event stream, then history files | A backfill never delays a click or a release |
| Bulk rate | Capped by a site setting, 25% of the measured path by default | The link shares the building's uplink |

QUIC's own flow control works per stream and per connection, so a slow reader stalls only its own
stream. On the WebSocket path the same flow control rides inside, with TCP's head-of-line blocking
across streams; the spike measures that cost. The link's memory counts in the performance budget's
async edge.

## Agents over the link

The link adds no MCP surface. A remote agent host reaches the node's own `/mcp` through the relay
name as an inner session, origin remote and road `site-link`, and its grant needs the remote flag.
An agent that serves many sites is a standalone agent at each site, created by that site's
administrator with its own credential and grant; it never holds one credential across sites.
Watching is `kelva_watch` resumed by cursor, and a site whose link is down reads as unknown. See
`agent-experience.md`, "Signing in" and "Agents off the site network".

## The self-hosted relay

The relay is open: a `kelva-relay` binary in this repository (decided 2026-12-20, owner question 7), the same code any
operator runs. It holds no site data and no session keys. It keeps a pairing record per node, routes
client connections by server name, and emits QUIC connection ids that a load balancer can route by
(the IETF QUIC-LB layout), so a site owner can run more than one behind a balancer.

## Exposure and the threat model

The exposure statement gains one outbound row: the relay name on UDP 443 and TCP 443. The host
firewall profile allows exactly that. The threat model's section 6 requirements are met as follows:

| # | Met by |
| --- | --- |
| L1 | One outbound connection from the link task; no listener faces the internet |
| L2 | The relay copies streams and never terminates a client's TLS |
| L3 | The site-link listener, origin remote, road `site-link` |
| L4 | A second factor on every remote sign-in, already required |
| L5 | Unpaired by default; the remote flag and access windows of `remote-administration.md` |
| L6 | The pinned relay key and the signed challenges in both directions |
| L7 | `kelva-relay` meets the same checks |

## When it is built

After the first release (decided 2026-12-20). The spike (AIO-356) runs during v0.5 Commission, so the
relay can be built and measured before the node side starts (decided 2026-12-20, owner question 6). Build issues are cut
when the link is scheduled: the link task and pairing, the site-link listener and origin,
`kelva-relay`, the link health points (AIO-382) and the off-site lag alarm.

## Owner questions

| # | Question | Recommendation | Decision |
| --- | --- | --- | --- |
| 1 | How does data reach a copy off site? | The reader pulls through the link by cursor; the node reports the lag | Decided 2026-12-20, as recommended |
| 2 | What does the TCP fallback carry? | The same QUIC packets over one WebSocket; the spike confirms | Decided 2026-12-20, as recommended |
| 3 | Who pairs a node with a relay, and from where? | An Administrator on site, with a one-time code; a separate site-link key | Decided 2026-12-20, as recommended |
| 4 | What happens to a person's override placed through the link when it drops? | It keeps its own end date; agent writes release by lease | Decided 2026-12-20, as recommended |
| 5 | How strict is post-quantum key exchange? | Outer tunnel prefers hybrid; inner sessions between our own ends require it | Decided 2026-12-20, as recommended |
| 6 | When is the link built? | After the first release; the spike runs during v0.5 Commission | Decided 2026-12-20, as recommended |
| 7 | Where does the relay's code live? | In this repository, as the open `kelva-relay` binary | Decided 2026-12-20, as recommended |

## Sources

Read on 2026-12-20: quinn 0.11.12 and iroh 1.0.3 on docs.rs; the iroh 1.0 announcement (June
2026); the rustls manual at 0.23.49 and the 0.23.44 release notes (ML-DSA certificates verified by
default with the aws-lc-rs provider); wtransport 0.7; the IETF QUIC-LB draft 22 and the HTTP reverse
tunnel draft; RFC 8441; APNIC, *A QUIC progress report* (June 2025). Accepted notes at
`development` 3fa2233 and the notes of pull requests 72 and 73, still open when this was written; their names become links once they merge.

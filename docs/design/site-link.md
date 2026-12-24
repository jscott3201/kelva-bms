# Design note: the site link

Status: all seven owner questions answered on 2026-12-20, each as recommended; the owner accepted the note on 2026-12-20. Question 8, raised in the build lead's review, was decided the same day.

**Amended by [logging.md](logging.md) (AIO-796, owner, 2026-12-20).** Question 1's pull rule has one scoped exception: log destinations and the journal copy may push, over OpenTelemetry or syslog, from the log store or the journal by the node's own cursor, through the egress guard. Every other copy off site still pulls (a second exception follows, below). The owner confirmed the exception as the industry's practice for logs.

**Amended by the alignment review (AIO-135, owner, 2026-12-20).** A second scoped exception: the node copies sealed history files, and scheduled bundles (added 2026-12-21, owner, AIO-827), to the archive target that the site names, its own or one that somebody else runs for it (a mounted path or an S3-compatible bucket, [histories.md](histories.md), "Archive targets and hosted retention"), verified by digest and through the egress guard. Every other copy off site still pulls. A hosted retention service either reads by cursor or is that one target (owner, 2026-12-24).

**Amended by the building occupants review (AIO-51, owner, 2026-12-21).** Occupant requests may cross the link under a setting of their own, off by default, while every other write stays off ("Control in").

**Amended (AIO-51, 2026-12-24).** The owner decided when: the link is v0.13 Link, straight after v0.12 and
before Savings; the transport trial and the open design points start at once; and the link is built while v0.12
is on its 30-day run ("When it is built"). The owner also decided that a signed list names the relays, up to
two at once ("The relay list"). The design lead settled the rest the same day: how a node follows that list; a
restored box pairs again ("Restoring a box"); relay names are random ("The relay name"); the link comes in
two steps, a read-only one for services first ("Two steps"); and what the relay reads of a client before it
routes it ("What the relay reads").

**Amended after the transport trial (AIO-356, 2026-12-24).** The link uses quinn with our own relay, and the same
QUIC packets over one WebSocket where UDP is blocked. The trial confirmed the shape and corrected starting values in
"Behaviour on a bad network" and rules for the relay ("What the trial showed").

Design only: nothing here is built. A trial with throwaway programs on a simulated network gave the measured values, and
every timing and count stays a starting value for the bench to confirm.

The site link lets people, agents and services off site reach a node without a VPN and without an
inbound port. It is an outbound connection from the node to a relay. Everything that crosses it is
an ordinary client of the node's own HTTPS listener, with end-to-end TLS through a relay that sees
only ciphertext. It ships right after the first release (decided 2026-12-20 and 2026-12-24); remote work before then
runs over the VPN roads of [remote-administration.md](remote-administration.md), under the same
rules.

- **No new surface.** The link carries the API, the event stream, `/mcp` and the workspace, and
  nothing else listens behind it.
- **Data out is a pull by cursor,** with two scoped push exceptions: log destinations with the journal copy, and sealed history files and scheduled bundles to the archive target that the site names, its own or one that somebody else runs for it (amendments above). Anything else off site reads the journal, the stream and sealed
  history files through the link and resumes from its own cursor. The node keeps every record
  durably, so an outage only grows the reader's lag.
- **Control in stays inside command authority.** Writes through the link are a site setting, off by
  default. When on, they pass every check a remote write passes. Occupant requests have a narrower
  setting of their own, also off by default.
- **Post-quantum key exchange from the first build**, and a link key of its own, made at pairing on
  site.

## What this note builds on

| Settled | Where |
| --- | --- |
| The outbound site link and a self-hosted relay are open; a hosted relay is a separate service | AIO-51 |
| QUIC first on UDP 443 with a required WebSocket over TLS fallback on TCP 443; a trial chose the QUIC library and kept QUIC ("Transports") | AIO-51, AIO-356 |
| A blind relay with end-to-end TLS to the node; the node holds a certificate for its relay name, obtained by a delegated ACME DNS challenge, and watches Certificate Transparency for it | AIO-381, AIO-1216 |
| Writes through the site link are a site setting, off by default | Decided by the owner on 2026-12-19 (AIO-51); scoped in "Control in" below |
| Emergency stays local; restore is refused remotely | [command-authority.md](command-authority.md), owner question 8; [configuration-identity.md](configuration-identity.md), case 35 |
| Requirements L1 to L7 | [threat-model.md](threat-model.md), section 6 |
| Origin remote, road `site-link`; the remote flag on grants; access windows for outside parties | [remote-administration.md](remote-administration.md) |
| History off the node is a manifest cursor and a fetch by digest | [histories.md](histories.md) |
| The event stream resumes from the node's one journal by the journal's id and a sequence number | [api-agent-interface.md](api-agent-interface.md) |
| Agent writes carry a lease of at most 60 minutes, released by the node when not renewed | command-authority.md, Leases |
| Several nodes on one campus, seen as one site, are open. How is not designed here: each node pairs by itself | Decided by the owner on 2026-12-24 (AIO-51) |
| `/mcp` admits agent principals only; remote calls need the remote flag | [agent-experience.md](agent-experience.md) |
| The key register (`ky_`), the Manage certificates right, the safety group "Certificates and cryptography", trust anchors by purpose | [certificates-and-keys.md](certificates-and-keys.md) |

## Two layers

| Layer | Ends | Authenticated by | Carries |
| --- | --- | --- | --- |
| Outer tunnel | Node and relay | Node: the site-link key. Relay: its key in the signed relay list, whose operator key the node pinned at pairing, and its public certificate | Streams, keepalives, and the relay's note of each client's address (recorded, never trusted) |
| Inner session | Client and node | Node: its relay-name certificate. Client: sign-in, agent credential or service credential | HTTPS API, event stream, `/mcp`, workspace, history files |

1. **The node dials out.** The link task opens one QUIC connection to each relay it uses, one or two of
   the relay list, on UDP 443, and both ends authenticate.
2. **A client dials the relay name.** A browser, an agent host or a service opens TLS to the
   node's name under the relay's domain on TCP 443. The relay reads only the server name in the
   client hello ("What the relay reads").
3. **The relay opens a stream** on the node's tunnel for each client connection and copies bytes
   both ways. It never holds a session key.
4. **The node terminates** the client's TLS on its site-link listener, which sits beside the two listeners of
   [node-lifecycle-security.md](node-lifecycle-security.md), with origin remote and road
   `site-link`. Sign-in, the second factor, the remote flag, access windows and every Cedar check
   apply as for any remote session.
5. **When UDP is blocked**, the node carries the same QUIC packets over one WebSocket to the relay
   on TCP 443 (decided 2026-12-20, owner question 2). Nothing above step 1 changes.

The relay can route, count and drop. A relay compromise yields no sessions for clients that pin
the node's key, which our own clients do, and is detected through Certificate Transparency for
browsers on a name in the relay's domain ("The relay operator and the node's name", requirement L2).

### What the relay reads

A client hello with a post-quantum key share is larger than one packet, so it often arrives in pieces.

- The relay collects bytes until it can read the server name, at most 16 KiB and 10 seconds, and then
  passes on every byte it collected, unchanged.
- A hello that is too long, too slow, without a server name or for a name with no tunnel gets no answer:
  the relay closes the connection, the same way each time, so the answer does not say which names exist. A
  connection that is closed with unread bytes ends in a reset and not in a normal close, which told a hello that is too
  long from an unknown name in the trial. So the relay makes every one of these closes alike, and a test compares them.
- The relay holds its pairing records locally. When the place it gets them from cannot be reached, it goes on
  with the last ones it had for 24 hours at most, and then closes its tunnels. From the first hour on it warns
  its operator, in its log and in its health answer, with the time at which the tunnels will close. Two relays
  that read one place reach that limit together, so a second relay does not help there. The guide says what the
  limit costs. A single self-hosted relay keeps the records itself and has no such limit.

The link carries only the listener's routes. The remote tunnels of [remote-administration.md](remote-administration.md)
(AIO-568; the BACnet foreign-device tunnel, after the first release) never ride it; carrying them
would be its own decision.

## The relay operator and the node's name

Whoever runs the relay controls the DNS of the relay's domain, so it can pass an ACME DNS challenge
for the node's name itself and end an inner session with a valid public certificate. That would
expose passwords, relayed second-factor codes, and passkeys bound to that name. Watching Certificate
Transparency only finds it afterwards.

- **Our own clients pin the node's key.** The `kelva` tool, the `kelva mcp connect` bridge and agent
  hosts check the listener key against the node's listener key statement (below) and refuse a
  session with any other key, whatever the certificate says.
- **A site may name its node in its own DNS zone**, pointed at the relay. The relay operator then
  cannot pass the challenge for that name, and the exposure closes for browsers too.
- **What remains:** a browser that reaches the node by a name in the relay's domain trusts whoever
  that domain's owner lets a public authority certify. For the hosted relay that is us; for a
  self-hosted relay, the site owner. Browser code cannot read a TLS key, so browsers are the named
  exposure. The node's Certificate Transparency watch is what detects a certificate it did not ask
  for.

The owner accepted that remaining exposure on 2026-12-20 (owner question 8): our own clients pin
the node's key, and a site's own name stays an option, not a requirement.

**The listener key statement.** Each time the node takes a new key for a listener certificate, the
relay-name certificate included, the node signing key signs a statement with both its algorithms:
the node, the listener's public key digest, the names the certificate covers, and a validity that
ends with the certificate. The node signs and publishes the statement before it serves the new
certificate, so during a renewal the old and new statements are both valid.

- **Where clients fetch it.** Every listener serves the node's current statements at
  `/.well-known/kelva/keys` without sign-in. The statement is checked by its signature, so the path
  it travels needs no trust.
- **How a client knows the signing key.** It records the node signing key once, on site or from
  something the node handed it: the `kelva` tool at setup on the console or the site network, an
  agent host from the credential file the workspace issues, which carries the node's signing keys. A
  rotation of the signing key is announced in a statement both old keys sign
  ([certificates-and-keys.md](certificates-and-keys.md)), and clients follow it.
- **Missing or stale.** A client that finds no statement for the key it was shown, or only one whose
  validity has passed, refuses the session, fetches the statements once more, and then reports the
  node as untrusted rather than falling back to the certificate.

## The relay name

The node's name under the relay's domain is random: the relay draws at least 100 random bits at pairing and
writes them as one lowercase DNS label. Public certificates are listed in public Certificate Transparency
logs, and a name in DNS can be seen by others, so a name made from a building, its owner or its address would
publish who uses the relay. The workspace shows the site's own name beside the random one. A new pairing gets a
new name, but for one that replaces a node ("Restoring a box").

**Other sites share the relay's domain.** A browser counts `a.relay.example` and `b.relay.example` as one site
unless the domain is on the public suffix list, and the node does not rely on that list. The site-link
listener keeps the checks that the door of the API has today: the Host must be one of the node's own names, a
foreign Origin is refused, and so is a `Sec-Fetch-Site` other than `same-origin` or `none`, `same-site`
included. The session cookie is bound to the one host already
([node-lifecycle-security.md](node-lifecycle-security.md)).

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
| iroh with a self-hosted relay | Tried. It works and falls back faster, but it adds 11.0 MB to the ARM64 program against 2.2 MB, needs two to three times the relay's memory, and needs a second endpoint beside its relay to route a browser by name |
| One WebSocket alone, with streams of our own on it | Tried. The smallest, but every open session is lost at an address change, and requests are slower at 2% loss |
| NATS, with or without JetStream | Tried. Whoever runs the hub reads the messages, and core NATS has no flow control for one subject. A JetStream server on the node would write about 1.6 GB a day at the edge load (scaled from one minute), over the 1 GB a day that the edge budget allows for everything. Reading by cursor was nearly as fast: 11.2 s against 9.1 s for 60 MB on a 50 Mbit/s line |

The trial (AIO-356, 2026-12-24) chose quinn with our own relay. Enterprise proxies often block UDP 443, so the
WebSocket path will be the normal path at many commercial buildings, not an edge case. The relay routes a
browser's TLS connection by server name onto a stream of the node's tunnel on either path, as the two layers need;
the trial did so with a real browser.

## Pairing and keys

**The site-link key** is a key record of its own (`ky_`, purpose "site link"): an Ed25519 and
ML-DSA-65 pair, with no certificate from the site authority. The node signing key never signs a
live challenge, so it signs one statement that binds the site-link key to the node, with the site id, the node id
and the time of signing, and a verifier can chain the link key to the node's published keys. Rotating the link key is a re-pair.

**Pairing** (decided 2026-12-20, owner question 3):

1. The relay's operator issues a one-time pairing code (`kelva-relay pair` on a self-hosted relay). It carries a
   one-time secret, a digest of the operator key and the counter of the present relay list, so it is long enough
   to be pasted or scanned. It works once and for 24 hours, or for as long as the operator sets, 7 days at most.
2. An Administrator on site, at the console or in a site-network session, enters the relay's
   domain and the code. Pairing from a remote session is refused, like every other widening
   ([settings-and-rights.md](settings-and-rights.md), case 82).
3. The node makes the site-link key, sends its public keys and the signed statement, and pins the
   operator key the relay returns with the relay list that this key signed. The key must match the digest in the
   code, and the list's counter may not be lower than the one in the code, so a relay that was broken into can
   hand over neither a key of its own nor an old list. The screen shows the fingerprint, to
   compare with the one the operator holds, for a code that was itself made on such a relay.
4. The relay's public certificate for its name must also validate, and its key must be the one the list
   gives for that name, so a mis-issued public certificate alone cannot impersonate the relay (requirement
   L6). A self-hosted relay meets the same checks (L7).
5. Unpairing narrows, so it is allowed remotely with a fresh second factor. The node tells the relay first and
   then deletes the private key. It waits 10 seconds for the relay at most, and deletes the key in any case.
   Pairing again is local.

**Ending a pairing at the relay.** The operator can end it too, with `kelva-relay unpair <relay name>`, for a box that
was stolen or that nobody can reach. The relay closes the tunnel, refuses the node's key from then on and never gives
the name to another node. Only a statement signed by the operator key can lift such an end ("The self-hosted relay").
With several relays each does so once it has read the change ("What the relay reads"), and the command says which has
("The self-hosted relay"). The relay keeps the name's site id and signing keys, so a code that replaces a node still
works after this, for the box that takes the place of a stolen one ("Restoring a box").

**Rights.** Pairing and unpairing need the Administer access right and a fresh sign-in; an agent may
never pair or unpair. Both are authority changes, and neither uses the confirm window of
[configuration-identity.md](configuration-identity.md): pairing is made locally and confirmed by the
first tunnel handshake inside 10 minutes, or undone by the link itself, and a start that finds a
pairing with no handshake yet undoes it; unpairing narrows and is applied at once, so the
session that asked for it may end without confirming.

### The relay list

One pinned relay key would make every move to another relay a visit to every site. So the node pins the key
of the relay's operator, an Ed25519 and ML-DSA-65 pair that signs relay lists and its own successor, and
nothing else. A signed list with up to two tunnels at once is in the link's format from the start (owner,
2026-12-24); the rest of this section is the design lead's (2026-12-24). The operator can keep the key off the
relay, so a break-in at a relay does not give it away.

| The list holds | Rule at the node |
| --- | --- |
| The operator and a counter | A list whose counter is lower than the one in use is refused, so an old list cannot be played back. Two different lists with one counter are refused and logged. The operator's tool makes each counter higher than the last one it knows and never lower than the time of signing in seconds, so an operator who restored an old copy does not sign lists that every node refuses |
| One to four relays, each with its name and its public keys, and which of them holds the pairing records | Every name must be under the relay domain the person entered at pairing. A list never opens another destination or port |
| When it was signed and when it ends | 90 days by default, 398 at most; a longer one is refused. The node alarm "relay list out of date" is Medium 14 days before the end and High from the end on, and it names the relay's operator as the one who has to act |

- **A list past its end stays in use,** and a tunnel stays up, because an operator who is late would otherwise
  cut off every site. The alarm says that somebody may be holding back a newer list. What such a person could
  gain is bounded: with the key and the certificate of a relay that was taken out they see names, times and
  client addresses and can stall or drop sessions, but they read no session of a client that pins the node's
  key, and they command nothing.
- **A clock that is not trusted.** The node opens no tunnel then, because the relay's public certificate cannot be
  checked ([certificates-and-keys.md](certificates-and-keys.md), "Clock"). So after a start without a time source the
  site cannot be reached from afar until the clock is trusted, and the health point gives that reason. A tunnel that
  is up when the clock loses its trust stays up. It may also change to a new WebSocket then: the QUIC connection
  inside has proven the relay already, so the node checks the outer certificate without its dates: its key against the
  list, or, behind a proxy that inspects TLS, its chain up to the proxy's authority. The node does not judge the end
  of the list meanwhile; the counter holds without a clock.
- **How it arrives.** Over a working tunnel, or from a relay at the start of a connection, before that relay's own
  key is checked. At the start of a connection the relay's public certificate is checked first. Then the node reads the
  list, at most 32 KiB and for at most 10 seconds, and checks the operator's two signatures and the counter, and
  then the relay's key against that list. A list that is refused there makes the try a failed one, so the next one waits
  as the reconnect row says ("Behaviour on a bad network"). The same limits hold over a working tunnel, where a refused
  list is logged and changes nothing. So a relay whose key was lost or exposed comes back with a new key and a new list, and
  a site with one relay needs no visit either.
- **It takes effect at once.** The node closes each tunnel whose relay or key is not on the new list, and the
  sessions in it end.
- **The firewall follows.** The exposure statement shows the domain that was approved at pairing and the names in
  use now. A new list that changes a name makes the firewall profile anew before the node dials it, is audited,
  and is told to the Administrators, since a site with a firewall of its own must let the new name through.
  Nobody is asked: the list can only move the tunnel between relays of the operator the site paired with.
- **Two tunnels.** With two or more relays on the list the node keeps tunnels to the first two it can reach.
  The relay name points at both, a client reaches the node through either, and relays never forward to each
  other. The limit on streams counts over both tunnels, and while two are up each has at most half of it and of
  its entry places, so that a hostile relay, which also reports the client addresses, cannot use up the other's
  share. Each session records the relay it came through. A session does not move when its relay goes away: the
  client connects again. With one relay on the list there is one tunnel.
- **The operator key** is followed by a successor that it signs with both algorithms; the node re-pins and
  audits it. A node may have been off while the key changed more than once, so each relay keeps the last 16
  statements of a successor. A list names the key that signed it. When that is not the pinned key, the node reads the
  statements in order from the one that its pinned key signed: at most 16 of them, of 16 KiB each, in 30 seconds. A chain
  that is broken or longer is refused, and that node pairs again on site. An operator key that is lost
  or exposed cannot name a successor that a node should trust, and every node it serves pairs again on site.
- **An older store does not bring back an older list.** The operator key, the newest list, its counter and
  whether the pairing was ended are in the node store. A return, a rollback and a restore carry them into the
  incoming store in the step that carries the remote access switch ([node-updater.md](node-updater.md), "Remote
  access stays closed"), read by the build that wrote the store being replaced. When they cannot be read, the
  pairing counts as ended, its private key is deleted, and the node dials no relay and raises a High node alarm, until
  somebody on site pairs it again. The private key is not in the store: it is a file of its own in `/var/lib/kelva/keys/`
  ([certificates-and-keys.md](certificates-and-keys.md)), named by its `ky_` id, which no swap moves. That file is what is deleted
  wherever this note says so, and a pairing without its file counts as ended. Four cases need a rule
  of their own:
  - **The step comes late.** While a carry-over file is there, the node dials no relay.
  - **The older build has no site link,** as when a node goes back from v0.13 to v0.12. Nothing is written into the
    incoming store, which has no table for it. The pairing counts as ended, its private key is deleted, and the site pairs again after the next update. The screen of the rollback says so first.
  - **The pairing is newer than the incoming store.** Such a pairing is not carried over. It counts as ended, its private key is deleted, and a High node alarm says so. An
    older pairing that the incoming store still has was ended when the newer one was made, and is ended there too.
  - **A restore ended it.** The mark says who ended the pairing. An end by the restore itself is not carried back
    ("Restoring a box").
- **A self-hosted relay** makes its operator key with `kelva-relay operator init`, on the relay's own box or on
  another machine. On the relay's box it is simpler, and `kelva-relay` signs a new list by itself once half of the
  list's life is over, 45 days before the end by default; a break-in there then exposes the key too, and the guide says
  so. Where the key is kept elsewhere, `kelva-relay` reminds its operator from that same day on, in its log and in its
  health answer, a month before the first node raises its alarm.

### Restoring a box

**A restored box pairs again, on site** (design lead, 2026-12-24). The private site-link key is the one key that
no bundle carries, so a bundle can never answer as the node. A restore ends the pairing in the restored store,
says so, and leaves the relay settings filled in, so that a person only enters a new code. A restore is local
already, so this adds no visit.

- **The name stays.** The operator issues a code that replaces the node of one relay name, and with it the node keeps
  that name. Passkeys, bookmarks and agent addresses are bound to it and go on working.
- **Only the same node can take it.** The relay keeps the site id and the node's public signing keys from the first pairing. A
  replacement completes only when the statement for the new site-link key names that site id and is signed by those
  signing keys, or by a successor that they announced. The node id does not count, because a restored box gets a new
  one. A full bundle carries the signing keys, so a restored box can do this. A box without them gets a new name with an
  ordinary code, and so does a copy, which has another site id. A refused replacement leaves the pairing that was there as
  it is.
- **A restore that fails keeps its pairing.** On a box that already had the site, the file of the private key stays until
  the restore's 15-minute window has passed. Then it is deleted, and only then does the node take a new code. Until then
  the node does not use it. The mark in the restored store says that the restore ended the pairing, and a return does not
  carry such a mark back, so a return within the window finds the pairing as it was. A return to the displaced store
  after that finds it ended.
- **Unpairing stays possible in the window.** It deletes the private key at once. The end is then a person's, and a
  return carries it. The node has no tunnel in the window and cannot tell the relay, so the screen says that the operator has to
  end the pairing there (`kelva-relay unpair`).
- **A deletion is finished.** The mark that a pairing ended is written before its private key is deleted. A start that
  finds such a mark and still a key, after a power cut, deletes the key first, except in the window of a restore that
  ended the pairing itself.
- **The old box may still run.** The old pairing ends at the first tunnel handshake of the new box and not before, so
  a replacement that comes to nothing within its 10 minutes leaves the old box connected. From that handshake on each relay refuses the old key as soon as it
  has read the change. A relay that cannot read its records goes on with the last ones ("What the relay
  reads"), for 24 hours at most, so for that long an old box could still answer there under the same name. The
  pairing screen lists which relays have confirmed the change, and tells the person to switch the old box off
  first.
- **The replaced node hears of it.** When the old box is connected, or dials again, the relay passes on the statement that the
  new box signed for its site-link key. The old box stops only when its own signing keys, or a successor that they
  announced, signed that statement, for its own site id, for another site-link key and at a later time than its own statement.
  Then it raises a High node alarm that another box has taken its place at the relay, and dials no more, so a
  replacement that nobody at the site expected is noticed there. Anything else counts as a failed try, and the node dials
  again as the reconnect row says. So a relay that was broken into cannot take a node off its link for good with a message
  of its own.
- **Paired off-site readers** keep their registration. They read again when remote access is open: on a clean box
  its switch stays closed until somebody opens it at the console, and a reader of an outside party has lost its
  remote flag ([configuration-identity.md](configuration-identity.md), "Restore"). Then each goes on from its
  cursor by the ordinary rules, or starts from a snapshot where the restore gave the journal a new id.

### Checks at the start of a tunnel

**Mutual authentication through an inspecting proxy.** After the outer TLS handshake, node and relay
each sign the other's fresh challenge, the node with the site-link key and the relay with its key on the list, Ed25519 and ML-DSA-65, and both
signatures are checked. A site whose proxy inspects TLS adds the proxy's authority as a trust
anchor with purpose "site link, outer tunnel only", under the Manage certificates right: added
locally only, removable remotely. The inner sessions never consult it, so the proxy sees tunnel
framing and still-encrypted sessions.

**A proxy that removes the WebSocket upgrade.** A common proxy with TLS inspection and otherwise default settings does so,
and then the link cannot connect until the site allows the upgrade there. The node tells this case apart from the
others: the health point names it, and the guide says what to ask the site's network team for.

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
the node pushes to (decided 2026-12-20, owner question 1). One API, one set of rights, and no further outbox. The two exceptions are log destinations and the journal copy ([logging.md](logging.md)) and the copy of sealed history files and scheduled bundles to the archive target that the site names, its own or one that somebody else runs for it ([histories.md](histories.md)), which push.

| Data | Read through the link as | Resumes by |
| --- | --- | --- |
| Live values | The event stream or `kelva_watch` | Snapshot, then changes since the cursor |
| Alarms, cases, claims, deployments, audit | The event stream from the journal | The journal’s id and the last sequence number seen |
| History | The sealed-file manifest after a cursor; each file by digest | Manifest cursor; a half-fetched file restarts by byte range |
| Site model, settings, reports | Ordinary read operations | Revision numbers |
| Node log | `logs.read` by cursor and `logs.tail` on the event stream ([logging.md](logging.md)) | The log store's cursor |

The size of a page decides how fast a reader catches up: in the trial, pages of 1,000 journal events filled about 60% of a
50 Mbit/s line at a round trip of 40 ms, and pages of 10,000 filled it. The build weighs that against the memory
of a page when it sets the node's cap ([api-agent-interface.md](api-agent-interface.md)).

A reader states its cursor on each read. The node keeps three health points for the link (AIO-382):
link state and path (QUIC or TCP), each per tunnel, and, per paired off-site reader, how far its copy lags. A Node alarm
warns when a lag nears the retention of the hot store, the journal or the audit trail. Retention
still applies: a reader whose cursor falls past it starts again from a snapshot and the sealed files
still on the node, and the gap is recorded. Store-and-forward needs nothing more, since journal,
history and audit are already durable on the node.

**Deliveries are not copies.** A webhook, an alarm email or web push, a work item, an OpenADR report, the heartbeat and the morning brief each carry one event, act or report to a registered receiver: an Administrator registers webhooks, the OpenADR server and shared addresses, and each person registers their own address and browser subscriptions (an OpenADR program is enrolled in the published demand policy). None of them is a copy of node data, so none is a push exception; a receiver that wants a complete copy reads by cursor (AIO-828).

A **paired off-site reader** is a service principal or an agent that an Administrator registers as
an off-site copy of the node's data. The registration names it, the data it copies and its grant;
only registered readers get a lag point and the alarm. The same registration, as a **paired reader**, covers a reader over any road, on site included, such as a sample feed (amended 2026-12-21, AIO-320; [driver-model.md](driver-model.md), "Sample feeds after the first release"); an off-site copy is one kind of paired reader. Registering one needs the Administer access right ([settings-and-rights.md](settings-and-rights.md)).

## Control in

A write through the link is a write from origin remote, road `site-link`.

- **What "writes" covers.** The site setting "Writes through the site link" (settings group Remote
  access, off by default; it widens remote reach, so turning it on from any remote session, the link
  itself included, is refused) covers every act that changes equipment or the site, occupant
  requests apart (next item): point claims and
  overrides, device actions, test writes, drafts, publish and promotion, settings and authority
  changes, updates. With it off, road `site-link` reads what the grant allows, acknowledges, shelves
  and notes, trips a stop switch and ends access (the rights End access and End outside access,
  [settings-and-rights.md](settings-and-rights.md), “Ending access”), since lowering authority is
  never blocked. Unpairing, which narrows reach, also stays allowed. With it on, the
  remote ceiling of [remote-administration.md](remote-administration.md) applies to the road exactly as to the VPN roads, and
  that note's table has a `site-link` line saying so.
- **Occupant requests have their own setting.** "Occupant requests through the site link" (settings
  group Remote access, off by default; it widens remote reach, so it too is refused from any remote
  session) lets a tenant app off site submit and cancel the occupant request types the site has
  defined ([api-agent-interface.md](api-agent-interface.md), "Occupant request actions"), and opens
  no other write (owner, 2026-12-21, AIO-51). The rest of this item is the design lead's call
  (2026-12-21).
  - The app is a service whose grant holds Invoke on those types over named spaces and carries the
    remote flag. The request keeps its bound, its rate limits and the Request level, and Stop
    automation refuses it like any other.
  - The setting does not give the flag. An app run by a tenant or another firm is a service of an
    outside party, so it holds the flag only as
    [remote-administration.md](remote-administration.md), "Remote as a permission", allows an outside
    party. Without it the request is refused, whatever this setting says.
  - Neither setting implies the other: with writes on and this one off, an occupant request through
    the link is refused.
  - A request the node never received is not a request: neither the relay nor the node queues one. A
    request in place keeps its end when the link drops, and when this setting is turned off unless
    somebody with the right ends it ([after-hours-requests.md](after-hours-requests.md)).
  - Cases to test: this setting off while writes are on, refused; this setting turned on from a remote
    session, refused; a grant without the remote flag, refused; app B cancelling app A's request,
    refused for scope; any other write with only this setting on, refused.
- The floors of [remote-administration.md](remote-administration.md) stay whatever the setting: no Emergency, no restore, no
  rollback of an update; node settings, recovery and decommission at the console.
- Every check of [command-authority.md](command-authority.md) applies: right, level, bounds, write
  budget, qualification and both stop switches.
- An agent's write rides its lease. When the link drops the agent cannot renew, and the node
  releases the point by itself.
- A person's override placed through the link keeps its own end date when the link drops (decided
  2026-12-20, owner question 4). The node never releases a person's deliberate act because a network blinked.

## Behaviour on a bad network

The link task is a service in the sense of [supervision-recovery.md](supervision-recovery.md): it runs
on the service runtime, restarts in place after a back-off and is parked past its limit, and the
API's load shedding applies to sessions that arrive through it. The core runs on without it; it never
holds up a scan thread, a store writer, a lease timer or a release.

| Behaviour | Starting value | Why |
| --- | --- | --- |
| First try | QUIC; if no handshake within 250 ms, start the WebSocket path too and keep the first to finish | A blocked UDP path costs a quarter of a second, not a timeout. Over open UDP the trial connected in 61 to 113 ms at a round trip of 40 ms; the 250 ms are a judgement from that and not measured |
| Path that stops working | After 3 s without an answer and at least 3 unanswered packets the node takes the path as dead and sends on the other at once. The sessions stay open | UDP that a network blocks in the middle of a session. The gap was 3.2 s in the trial, and 30 s without this rule |
| Back to QUIC | Retry QUIC every 10 minutes while on TCP, and move with the sessions open | Both paths carry the same QUIC connection, so a move ends nothing. TCP-only sites pay little |
| Keepalive | Every 15 s | Many small routers drop an idle UDP mapping after about 30 s |
| Idle timeout | 45 s without a packet | Three missed keepalives |
| Reconnect | 1 s, doubling to 60 s, with full jitter; back to 1 s only once a tunnel has been up for a minute | A relay restart brings no thundering herd, and a relay that refuses or sends bad lists is not dialled in a loop. After a long outage half the nodes are back in 18 s and all in 58 s (calculated), against 91 s and 295 s with a limit of 5 minutes. 1,000 nodes at once cost the relay 1 to 1.5 s of processor time |
| Address change | QUIC connection migration; on TCP, a new WebSocket that carries the same QUIC connection on | A DHCP renewal or a failover uplink keeps the sessions on either path. The gap was 0.13 s on UDP and 4.2 s on TCP |
| Waiting data on the WebSocket path | At most 16 KiB unsent in TCP and 32 packets in the queue | A click does not wait behind a file. A request during a file took 76 ms and not 226 ms, and at 2% loss 243 ms and not 611 ms |
| 0-RTT | Off on both layers, outer tunnel and inner sessions | Replayable early data has no place on a path that carries commands |
| Streams accepted (amended 2026-12-22, AIO-1055) | 64 at once on the edge class, 128 on an industrial PC, 256 on a server. A quarter of them are entry places, and one client address that the relay reports has at most a quarter without a person's session. When they are full, the four rules of “Places for connections” say who gives way | Each is a connection with buffers of its own, which count in the API's memory ([api-agent-interface.md](api-agent-interface.md), “How the node serves a request”). Over HTTP/2 a browser needs one, so an office behind one NAT fits; one noisy client cannot crowd out the rest |
| Priority | Sessions and `/mcp`, then the event stream, then history files | A backfill never delays a click or a release |
| Bulk rate | Capped by a setting in the Remote access group, 25% of the measured path by default | The link shares the building's uplink |
| Congestion control | The library's default | At 2% loss it gives one file only 2 to 3 Mbit/s. BBR reached 43, but the library marks it as experimental, so the build looks at it again |

QUIC's own flow control works per stream and per connection, so a slow reader stalls only its own
stream. On the WebSocket path the same flow control rides inside, with TCP's head-of-line blocking
across streams, which the limit on waiting data keeps small.

**When a relay of two goes away,** a session does not move to the other one, and the client connects again ("The relay
list"). In one run with a browser, an open page went on through the other relay within about 1.5 s when a relay
stopped. When a relay vanished without a word, an open page needed tens of seconds and a new page about one. The link's memory counts in the line
"API, event stream, TLS, agents' route, web files" of [performance-budget.md](performance-budget.md),
"Edge memory, line by line".

## Agents over the link

The link adds no MCP surface. A remote agent host reaches the node's own `/mcp` through the relay
name as an inner session, origin remote and road `site-link`, and its grant needs the remote flag.
An agent that serves many sites is a standalone agent at each site, created by that site's
administrator with its own credential and grant; it never holds one credential across sites.
Watching is `kelva_watch` resumed by cursor, and a site whose link is down reads as unknown. See
[agent-experience.md](agent-experience.md), "Signing in" and "Agents off the site network".

## The self-hosted relay

The relay is open: a `kelva-relay` binary in this repository (decided 2026-12-20, owner question 7), the same code any
operator runs. It holds no site data and no session keys.

**A restart of the relay.** An orderly one closes its tunnels first, so the nodes start to connect again at once,
spread out by the back-off: in the trial all 1,000 were back in 4.6 s over UDP and in 23.9 s over a WebSocket. After a
crash a node learns that its tunnel is gone from the relay's stateless reset. For that the relay keeps two secrets of
its own across a restart, the key for those resets and the key for its connection ids, and raises the library's limit
of 50 resets a second. In the trial 1,000 nodes were back 15 to 17 s after a crash, against 57 s without this. These
are single runs, so they are starting values and not limits for a test.

- **What they are worth to a thief.** They open no session, prove no identity and name no site. Whoever has the reset
  key and also sees a tunnel's packets can end that tunnel, and the node dials again. Whoever has only the key for the
  ids can make ids that pass, so the relay answers them up to its limit, and nothing more. They are stored as the
  relay's own key is.
- **Each relay has its own.** They are on no list, in no backup and never shared: with one reset key at two relays,
  one could be made to end the tunnels of the other (RFC 9000, section 21.11). For the same reason all sockets of one
  relay belong to one endpoint. When they are missing the relay makes new ones, which costs one slow return of the
  nodes. A relay that gets a new key of its own makes both anew.
- **The connection ids are the relay's own kind.** The library's ids have only 24 random bits and a check that is not
  cryptographic, so a stranger could make ids that pass, and an id could come up twice, with a reset that somebody has
  seen. The build uses ids with at least 64 random bits and a 64-bit keyed check. So the relay answers only for ids
  that it made itself, and nobody can make one up.
- **The limit stays a limit,** 5,000 a second as in the trial. A reset is always smaller than the packet that caused
  it, so nothing is amplified. The limit is one for the whole relay, and a stranger can get a valid id by starting a
  handshake, or repeat one that they saw. So a stranger can use the limit up after a crash, and then the nodes come
  back as slowly as without resets.

The relay keeps a pairing record per node and routes
client connections by server name. The open relay serves one owner's sites. Two relays of one operator on one relay list are
designed ("The relay list"). Running many relays behind a load balancer is not designed here.

**How two relays share their pairing records** (design lead, 2026-12-24). The signed relay list names one of its
relays as the record holder. Codes are made there and nowhere else. The other relay reads the records from it over a
TLS connection of its own, changes every few seconds and everything at a start. Each proves itself with its relay key
on the list, so there is no further secret to hand out. A record holds the relay name, the site id, public keys, the
node's signed statement for its site-link key, and whether the pairing has ended.

- **Who takes a request to pair.** A relay that is not the holder answers with the list, and the node goes to the
  holder that the list names. The first handshake is with the holder too, and the other relay learns of a pairing only
  once it is in force.
- **An end is final for everybody but the operator key.** A pairing is known by its site-link key. An end stops that
  key at once. Each relay keeps the ends for good, and the two exchange them in both directions. No reading, no change
  of the holder and no older copy of the records brings a key back. Whoever pairs again has a new key.
- **What names an end.** The relay where an end is entered gives it a random id of 128 bits, writes down the reason
  (`unpair`, a replacement, or the node itself) and signs it with its relay key. The end keeps all of that at every
  relay. For each key a relay keeps one end that is not lifted from each relay that signed one, and of several from
  one relay the one with the lowest id. So `unpair` adds an end of its own to a key that another relay has ended, and
  a new one after a lift.
- **Which signers count.** An end counts only when the operator has signed a list, the newest or an earlier one, that
  names the key of its signer. So each relay keeps for every relay key one list that names it, and hands these lists
  on with the records. A list signed by an earlier operator key counts through the statements of its successors, which
  every relay keeps. Taking a relay off the list does not undo the ends that it signed before. From another relay, a
  relay reads ends, statements and records only while that relay is on the newest list.
- **Only the operator can lift an end,** with a statement signed by the operator key (`kelva-relay operator lift`).
  This is for a relay that was broken into: it can end every pairing at both relays. The operator first takes that
  relay's key off the list, so that it can add no more ends, and then lifts the false ones. No site needs a visit,
  because a node whose pairing was ended keeps dialling. A statement names pairs of site-link key and id, and holds
  whichever arrives first, the end or the statement. So a later `unpair` of the same key counts again. The relays keep
  and exchange these statements as they do the ends. The tool lists the ends that the relay signed, each with its
  reason and the time it arrived, and the operator leaves out the boxes that really were stolen or replaced. It also
  lists the pairings that were made at that relay, because whoever has a stolen box can make a valid new one there. It
  refuses to lift an end where the name has another pairing in force. An operator key that lay on that relay counts as
  exposed, and then every site pairs again ("The relay list"), so the guide advises to keep it elsewhere.
- **A limit on ends.** A relay takes every end for a key that it has on record. Of keys that it does not know it keeps
  10,000 at most (a starting value), and an end that is lifted frees its place. Past that it takes none and says so in
  its health answer, and such an end stays open at the relay that sent it.
- **An end is done when both relays have it.** `kelva-relay unpair` works at either relay and waits for the other
  one's answer. Without it the command says "ended here only", names the relay that is missing and exits with an
  error, so the operator can run it there too. Until the end is passed on, the relay says so in its health answer. For
  an old box that was replaced, the pairing screen shows it ("Restoring a box").
- **Only the operator moves the holder,** by signing a list that names the other relay. So there are never two by the
  same list, and a relay that was broken into cannot appoint itself. It takes the operator key, which taking a dead
  relay off the list needs as well. Until then the other relay goes on for its 24 hours ("What the relay reads"), and
  an end can be entered there.
- **What the new holder may have missed.** The operator's tool shows when the new holder last read the other's
  records, warns that a pairing ended or made after that is not known there, and asks for a confirmation before it
  signs. A relay takes over with the time in its log.
- **A relay that starts** reads the newest list and the other relay's records before it takes a tunnel. When the other
  one does not answer, it goes on by itself if its own records were in step within the last 24 hours. Otherwise it
  waits until a person confirms that the other one is gone. The health answer asks for that as soon as the other one
  has been away for an hour, so a person can confirm it before a restart needs it. The confirmation holds until the
  other is back, and it is in no backup. A relay that was taken off the list is not waited for. A relay that is not
  the holder keeps its limit of 24 hours all the same. A relay whose records came from a backup always waits for the
  other relay or a person, and shows the time of the backup, also where there is only one relay.
- **An old holder that comes back** makes no codes and drops the ones not used yet, once it has read the newer list.
  It may have paired a site before that. The new holder takes over a pairing that only the old one has, unless its key
  was ended.
- **Two pairings of one name.** Whoever reads a record checks the node's statement in it against the signing keys that
  it already has for that name, or a successor that they announced, whose statement is in the record. It refuses a
  record that does not fit. Where two pairings of one name are then in force, the one made under the list with the
  higher counter stays. Under the same counter the one with the later signed statement stays. The other one is ended.
- **A node that has a newer list than its relay** shows it. The relay checks the operator's signatures and the
  counter, as a node does.
- **What is left.** An end that was reported as open and that nobody followed up, when the relay that has it is lost
  for good. An old holder that still runs, but that neither the operator, nor the other relay, nor a node with the new
  list reaches: the operator takes it off the list and its address out of DNS. A relay that runs on from a snapshot of
  a virtual machine: it cannot see that its records are old, so the guide says to start such a copy only where it
  reaches the other relay, and to restore a single relay from its own backup. And after a break-in the sites whose
  pairings were ended are cut off until the operator has lifted the ends.

**Where the code lives** (design lead, 2026-12-24). Two new crates: `kelva-link` has the messages, their readers and
the tunnel over both paths, and depends on `kelva-base` only. `kelva-relay` is the program, and depends on those two.
The node's link task is in `kelva-node`, and the site-link listener is in `kelva-api`. In the order of the crates,
`kelva-relay` stands beside the binaries, and `kelva-link` has a layer of its own just above the base. The `kelva`
tool needs neither crate: it opens ordinary TLS to the relay name, and the check of a listener key statement is in
`kelva-base`.

## Exposure and the threat model

While a link is paired, the exposure statement gains these outbound rows, and the host firewall
profile allows exactly them, each through the egress guard:

| Destination | Port | Why |
| --- | --- | --- |
| The relay names on the signed relay list, at most four, all under the domain entered at pairing | UDP 443 and TCP 443 | The tunnels |
| The ACME certificate authority the node uses | TCP 443 | Renewing the relay-name certificate |
| The Certificate Transparency monitor the node uses | TCP 443 | Watching for certificates issued for its name |
| The site's explicit web proxy, where one is named | Its port | All of the above when the site sends outbound traffic through a proxy |

A node behind a proxy reaches the authority and the monitor through that proxy. The threat model's section 6 requirements are met as follows:

| # | Met by |
| --- | --- |
| L1 | One or two outbound connections from the link task; no listener faces the internet |
| L2 | The relay copies streams and never terminates a client's TLS; our own clients pin the node's key; for browsers on a relay-domain name a certificate the node did not ask for is detected through Certificate Transparency (owner question 8) |
| L3 | The site-link listener, origin remote, road `site-link` |
| L4 | A second factor on every remote sign-in, already required |
| L5 | Unpaired by default; the remote flag and access windows of [remote-administration.md](remote-administration.md) |
| L6 | The pinned operator key, the relay keys on the list it signed, and the signed challenges in both directions |
| L7 | `kelva-relay` meets the same checks |

## When it is built

At v0.13 Link, straight after v0.12 and before Savings (owner, 2026-12-24, AIO-51). It is a minor version of its own
because its pairing and reader tables need a new store layout, which only a minor version may bring: number 3, after
number 2 of v0.12, with one conversion ([configuration-identity.md](configuration-identity.md), "When store
conversions begin"). It is built while v0.12 is on its 30-day run ([performance-budget.md](performance-budget.md)) and
ships in the release after it. The transport trial (AIO-356) and the points this note left open start at once; the
trial was planned for v0.7.1. No earlier release waits for the link. The trial had its result the same day ("What the
trial showed"), so the build issues were cut that day: 24 for step 1 and 8 for step 2, each with its closing test
among them (AIO-1220, AIO-1221).

How the build keeps clear of the run (design lead, 2026-12-24):

- Faults that the run finds go first. A restart of the run takes the same people.
- No change for the link enters the v0.12 release branch. A fix from the run goes to both branches.
- No building uses the link before somebody outside the project has tested its security, the relay path
  included.

### Two steps

| Step | Who comes through | What it needs |
| --- | --- | --- |
| 1. Read only | Paired off-site readers that are services, with a read grant and the remote flag. The listener refuses everything else but the key statements at `/.well-known/kelva/keys`: sign-in, `/mcp` and every write | The link task, pairing and the relay list, the site-link listener, the listener key statement, the health points (AIO-382) and the lag alarm, `kelva-relay` and the client that dials it |
| 2. People and agents | Everything this note describes | The relay-name certificate, with the node's first ACME client and its DNS challenge, and the Certificate Transparency watch (AIO-381, AIO-1215, AIO-1216), all together, the site settings for writes and for occupant requests, and the workspace's pages |

In step 1 the node needs no public certificate; the relay still has its own ("Pairing and keys", step 4). The
reader checks the key of the node's own certificate against the listener key statement, and not the name in it,
and learned the node's signing key from the credential file that the workspace issued on site. Step 2 follows
in v0.13 too, or in a patch of it. A patch may not change the store layout, so step 1 brings the tables of both, those of step 2
empty. The build compares a digest of every table's statement, so a closed list in a table that gains a value counts
as a change as well. For step 2 that means:

- the ACME account of the relay-name certificate and its orders;
- the relay-name certificate and its key;
- what the Certificate Transparency watch has seen, and how far it has read each log;
- the node's name in the site's own zone, where the site has one;
- the site settings for writes and for occupant requests;
- every value that step 2 adds to a closed list in a table, such as the source of a certificate or the kind of an alarm.

AIO-381 brings the ACME client, whose DNS challenge the relay answers for its own domain; the listener's ACME
source (AIO-789) builds on that client later. How a self-hosted relay gets the record for that challenge into DNS
is still open (AIO-1215).

### Room to leave in earlier releases

- **v0.4 Serve:** the listener takes any stream of bytes with the caller's address and the origin, and not a TCP
  connection alone, so that a stream of the tunnel can be served by the same code (AIO-264).
- **v0.6 Command:** the origin is a type that carries the road, so that `site-link` is one more road (AIO-561).
- Pairing and reader rows are new tables, which v0.13 adds. No stored format of v0.12 has to
  change for the link.

### What the trial showed

The transport trial (AIO-356) ran on 2026-12-24 with throwaway programs, none of which goes into the node: quinn
0.11.12, iroh 1.7.0, a WebSocket with streams of its own, and NATS. They ran on one x86-64 machine with four cores over a
simulated network with address translation, 50 Mbit/s at the site and a round trip of 40 ms. It took the place of a smaller trial of the same day.

| Measured | quinn over UDP | The same over a WebSocket |
| --- | --- | --- |
| Added to an ARM64 program | 2.2 MB | The same program |
| Request at 2% loss each way, median and 95th percentile | 41 and 43 ms | 42 and 91 ms |
| Relay memory with 1,000 nodes | 51 MB | 85 MB |
| Relay processor with 1,000 idle nodes | 1.5% of one core | 1.9% of one core |
| 1,000 nodes connect at once | 1.5 to 2.9 s | 1.8 to 3.8 s |

- An idle tunnel over UDP moves about 1.5 MB a day with its network headers; over the WebSocket this was not measured. The
  keepalive of 15 s held behind address translation that forgets after 30 s.
- The limits on a client hello held, hellos in pieces included, and our own clients agreed on X25519MLKEM768 each time.
- A tunnel over a WebSocket takes about 77 KB of the relay's memory.
- `quinn-proto` had ten security advisories in 2026, all fixed in the version tried. So a relay, which faces the
  internet, needs its updates quickly, and the guide says so.
- **Not measured:** processor time and memory on real ARM64 hardware, and real building networks. The programs were built for
  ARM64 and worked there under emulation. The board tests (AIO-200) take the first.

## Owner questions

| # | Question | Recommendation | Decision |
| --- | --- | --- | --- |
| 1 | How does data reach a copy off site? | The reader pulls through the link by cursor; the node reports the lag | Decided 2026-12-20, as recommended |
| 2 | What does the TCP fallback carry? | The same QUIC packets over one WebSocket; the spike confirms | Decided 2026-12-20, as recommended; confirmed by the trial of 2026-12-24 |
| 3 | Who pairs a node with a relay, and from where? | An Administrator on site, with a one-time code; a separate site-link key | Decided 2026-12-20, as recommended |
| 4 | What happens to a person's override placed through the link when it drops? | It keeps its own end date; agent writes release by lease | Decided 2026-12-20, as recommended |
| 5 | How strict is post-quantum key exchange? | Outer tunnel prefers hybrid; inner sessions between our own ends require it | Decided 2026-12-20, as recommended |
| 6 | When is the link built? | After the first release; the spike runs during v0.7.1 Commission | Decided 2026-12-20, as recommended. Amended 2026-12-24 (owner): v0.13 Link, straight after v0.12, built during its 30-day run, with the trial and the design points started at once |
| 7 | Where does the relay's code live? | In this repository, as the open `kelva-relay` binary | Decided 2026-12-20, as recommended |
| 8 | Is the relay operator's reach over browser sessions on a relay-domain name accepted? | Accept it: our own clients pin the node's key; a site's own name is optional | Decided 2026-12-20, as recommended |
| 9 | How does a node move to another relay? | A relay list that the operator signs, with up to two tunnels at once, in the link's format from the start | Decided 2026-12-24, as recommended |

## Sources

Read on 2026-12-20: quinn 0.11.12 and iroh 1.0.3 on docs.rs; the iroh 1.0 announcement (June
2026); the rustls manual at 0.23.49 and the 0.23.44 release notes (ML-DSA certificates verified by
default with the aws-lc-rs provider); wtransport 0.7; the IETF QUIC-LB draft 22 and the HTTP reverse
tunnel draft; RFC 8441; APNIC, *A QUIC progress report* (June 2025). Accepted notes at
`development` 3fa2233, with remote-administration.md, agent-experience.md and certificates-and-keys.md as merged on 2026-12-20.
The trial's versions of 2026-12-24 are in "What the trial showed".

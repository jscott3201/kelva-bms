# Kelva design note: remote administration (AIO-560)

Status: accepted by the owner on 2026-12-20, with all nine questions and the three field-tool
questions answered, and question 2a added and answered on 2026-12-21 (see Owner decisions). Design only: nothing here is built or measured. Tracked
on AIO-560. Where this note and an earlier accepted note differ, this note wins, and the earlier
note carries a line that points here.

**Amended by [assistant-process.md](assistant-process.md) (AIO-779, owner, 2026-12-20).** The origin table gains a row: site network, road `local-agent`, the agent socket on the box. Only agent principals arrive there, the road binds their credentials, and an agent is never local, so no local-only act opens to it.

**Amended 2026-12-21 (owner, AIO-854).** A site may turn on standing remote access for outside parties, off by default ("Standing remote access for outside parties"). It changes question 2, which gave outside parties access windows only. The limits around it (the flag's own end, the acts kept for an owner administrator, the check on every request) are design-lead calls.

**Amended by the building occupants review (AIO-51, owner, 2026-12-21).** Occupant requests may cross the site link under a site setting of their own, off by default, that opens no other write. The remote ceiling has a row for them.

## Summary

Remote administration is one origin, **remote**, with one set of rules, whatever road a person
takes to reach the node. Before this note, origin knew the console, the site network and the
site link (after the first release). A VPN that lands on the building's management network looked
exactly like a laptop in the plant room, so the local-only rules for the Emergency level, restore
and the remote test-write witness could be met from home.

- **Every road from outside is remote.** A VPN interface on the node's own host gets a new
  interface role, remote. A VPN that ends on the site's router is caught by remote address ranges
  a site declares on its management interfaces. The site link keeps its own listener. All three
  carry origin remote, and the session records which road. Local means console or site network,
  nothing else.
- **Remote is a permission, not a place.** A grant carries a remote flag, off by default. Owner
  staff may hold it standing. An outside party works remotely only inside an access window that
  an owner administrator opens, unless the site turns on standing remote access for outside
  parties (off by default) and an owner administrator flags that party's grant.
- **Seen where every session is seen.** Remote sessions and windows are recorded in the audit trail
  and listed on the administration page. A banner and a remote sign-in
  event exist as site settings, off by default, and a switch at the console closes all remote access.
- **Kelva's own toolbox grows** so that outside tools are rarely needed, and **BACnet routing
  sessions** let a technician's PC on site reach the field through the node, fenced and audited.
  Remote tunnels for outside tools follow the first release.
- **Stronger sign-in where it is possible.** Passkeys whenever the node is reached by a DNS name,
  required then for remote Administrator and Engineer sign-ins. A node may trust up to four
  identity providers, each marked owner or outside party.

Every act on a node is already a typed, attributed, hash-chained operation, so a remote session
needs no screen recording to be fully auditable.

## Decisions this note respects

| Decision | Where |
| --- | --- |
| Origin comes from the listener a request arrived on, never a header; a proxy counts as local only when named in node settings | [configuration-identity.md](configuration-identity.md), Sessions |
| Emergency needs a signed-in person on site or at the console; never the site link, a relay or an agent | [command-authority.md](command-authority.md), owner question 8 |
| Restore of a bundle is refused remotely | configuration-identity.md, case 35 |
| A remote engineer may make test writes while a named person in a local session watches | [engineering-commissioning.md](engineering-commissioning.md), owner question 1 |
| A second factor is required by default for Administrator, Engineer, Security administrator and Owner, and on every remote sign-in whatever the role's setting (a fixed floor) | [threat-model.md](threat-model.md), owner question 1 and L4; settings-and-rights.md |
| An outside party's grant needs an end date, 90 days by default; no hidden administrator | configuration-identity.md, owner question 8 |
| A reachability change reverts unless a new session through the changed path confirms it within 10 minutes | configuration-identity.md, The confirm window |
| Host firewall profile on by default; SSH on management only | threat-model.md, owner question 3 |
| No inbound path from the internet in v1; the site link is outbound only, with requirements L1 to L7 | [node-lifecycle-security.md](node-lifecycle-security.md); threat-model.md, section 6 |
| Site link transport: QUIC first with a required WebSocket fallback on TCP 443, confirmed by a trial (AIO-356) | AIO-51 |
| Node settings, interface roles, recover and decommission stay at the console | node-lifecycle-security.md (AIO-177); settings-and-rights.md |
| Every tunable is a setting in one register; a looser change needs Administrator, a fresh sign-in and a reason; agents change no setting | settings-and-rights.md (AIO-548, kelva pull request 68) |

## Origins

| Origin | How the node knows | Examples |
| --- | --- | --- |
| Console | The console socket | `kelva` at the box |
| Site network | A management interface, from an address outside every declared remote range | A laptop in the plant room; a phone on the building Wi-Fi |
| Site network, road `local-agent` | The agent socket on the box ([assistant-process.md](assistant-process.md)) | The assistant; only agent principals arrive here, and they are never local |
| Remote, road `host-vpn` | An interface whose role is remote | A mesh VPN or tunnel interface on the node's host |
| Remote, road `site-vpn` | A management interface, from an address inside a declared remote range | The site router's VPN pool; a jump host |
| Remote, road `site-link` | The site link listener (after the first release) | A self-hosted or hosted relay |
| None (no HTTPS) | An interface whose role is service | A technician's PC on a spare port; it reaches the field only through a BACnet routing session |

*Diagram (in the design pass): every road from outside the building gets the same remote origin.*

- **Local** means console or site network. Every rule that says "local" or "on site" in another
  note means exactly this.
- **Interface roles** become management, field, both, remote or service (decided 2026-12-20, owner
  questions 1 and 6b). A remote interface serves the HTTPS listener and no BACnet, except the port of
  an open remote tunnel after the first release ("Remote tunnels"); a request on it has origin
  remote, road `host-vpn`. A service interface serves no HTTPS and no sign-in at all:
  only the BACnet routing session's network, while one is open. A one-interface box still gives
  its interface both management and field.
- **Remote ranges** are a list of address ranges per management interface. A request from inside
  one has origin remote, road `site-vpn`. A proxy named in node settings counts as local only for
  requests from outside every remote range.
- **They cannot be changed remotely.** Interface roles live in the node settings file, so they
  change only at the console (AIO-177). Remote ranges are a store setting changed by an
  Administrator from a local session or the console, an authority change that counts at once. On an
  owner-held site only an owner administrator changes them (owner, 2026-12-22): whoever takes the
  range of a VPN away makes everybody on it local, outside parties too. A change does not use the
  confirm window, because undoing a new range would make a remote session local again.
- **What guards against a slip.** The node refuses a range that holds the address of the session that
  publishes it (`remote_range_own_address`); an IPv4 address written as IPv6 is read as IPv4. A
  session through a named proxy cannot change ranges (`remote_range_by_proxy`), because the node sees
  only the proxy's address. The plan names every open session, with its person, that the change would
  make remote, since somebody without the remote flag could then release no override and trip no stop
  switch. Who may change the ranges can always put one right at the console.
- **From a remote session** a range change is refused as a fixed floor (`setting_fixed_floor`); interface
  roles cannot be reached from any session at all. Either would otherwise let a remote session make
  itself local.
- **The honest limit.** The node sees only the address a request comes from. A VPN the site never
  declares still looks local. So does a VPN that translates its users onto an ordinary management
  address, and so does a site VPN user who comes through a named proxy, since the node then sees
  only the proxy's address and never takes origin from a header. Until a site has declared its
  ranges, or stated that it has no VPN onto the management network, the posture view shows "remote
  ranges not declared"; the guide tells a site with a VPN to give its pool its own range and keep
  it off the proxy.
- **Origin is decided per request**, from the listener and source address of that request, never
  stored in the session as a lasting fact. A session cookie made in a local session and replayed
  over a remote road is remote for that request, so it cannot carry Emergency or any local-only
  act. When a session's road changes, the node records the change in the audit trail and ends the
  session if the new road is remote and the grant has no remote flag.
- The session row and the audit envelope record origin and road.

## Remote as a permission

Decided 2026-12-20 (owner question 2).

- Each grant carries a **remote flag**, off by default. With it off, the grant applies to local
  sessions only. A remote sign-in by that person succeeds but holds no right beyond reading their
  own profile, and the refusal says why.
- Owner staff may hold the flag standing. An outside party works remotely only inside an access
  window, or under the standing access below. Who counts as an outside party, who is an **owner
  administrator** and when a site is **owner-held** are defined in
  [configuration-identity.md](configuration-identity.md), "Outside parties and handover". A
  person from an outside identity provider is always an outside party.
- **An access window** names people or a service, a role ceiling no higher than their grant, a
  reason and an end time: 8 hours by default, 7 days at most. An owner administrator opens it,
  ahead of time for a planned visit if wanted. Opening one is an authority change (fresh sign-in).
  When it ends, its remote sessions end, and their claims follow the rules for an ended session.
- **Remote idle limit**: 30 minutes by default, separate from the local idle limit. The remote
  absolute limit is the local one or shorter.
- **Agents.** An agent is never local, whatever road its requests take (decided, AIO-18), so every
  local-only act is refused to it. Its requests still record the road they came by. An agent's
  grant carries the remote flag like a person's: without it, an agent's requests over a remote road
  are refused; with it, the agent holds only its grant's rights inside the remote ceiling. How the
  second-factor floor holds for an agent, which never signs in by itself: only an Administrator
  with a second factor in the last 5 minutes sets the remote flag on an agent grant, a self-serve
  agent never carries it, a remote access token lasts 15 minutes, and an agent never counts as a
  fresh second factor, so every act that needs one is refused to it ([agent-experience.md](agent-experience.md),
  "Agents off the site network").

### Standing remote access for outside parties

Decided 2026-12-21 (owner question 2a). A site may let a firm that works on it every week, such as a
fault analysis provider or an integrator on a service contract, work remotely without a window each
time. The setting is **Standing remote access for outside parties**, off by default. Turning it on
gives nobody access: it lets an owner administrator put the remote flag on an outside party's grant,
one grant at a time. The grant then works remotely with all the rights it holds, under the same
remote ceiling, fixed floors, second factor and idle limit as owner staff.

**The flag has an end of its own.** Whoever sets it on an outside grant gives it an end, no later
than the grant's own and no further off than the site's limit: 90 days, which a site may raise to
365 at the most. When it ends, the grant works on site only until the flag is set again. A long
grant therefore never brings long remote access with it.

**Checked on every request.** For a request from an outside party on a remote road, the node reads
the party mark, the setting, the flag and its end, and any open window at that moment. It allows the
request only under an open window that names the caller, or with the setting on and a flag that has
not ended. Nothing from sign-in or an earlier request is kept. The setting is operated, takes effect
at once, and is given with each request as the stop switches are. So a flag that arrives by some
other way does nothing while the setting is off, and:

- a publish that puts the flag on an outside grant while the setting is off is refused
  (`access_standing_remote_off`), whether the draft came from a person, a site directory or a profile;
- a restored bundle, or a build that was rolled back, comes back with the setting off and no flag on any outside grant;
  after an automatic return both hold only where both stores have them ([node-updater.md](node-updater.md), "Ended access
  stays ended");
- marking a person, application, service or standalone agent as an outside party, or disabling one,
  takes the flag off its grants in the same change, so turning it back on never brings remote access back.
  Neither does a rollback, an older draft or an apply
  ([configuration-identity.md](configuration-identity.md), “Rollback” and “The steps”).

**Acts kept for an owner administrator.** Each needs a fresh sign-in and a reason. Anyone else is
refused, an outside Administrator included (`access_needs_owner_administrator`,
[settings-and-rights.md](settings-and-rights.md)), and an agent is refused as for every authority
change. Each one also widens remote reach, so it is refused to an owner administrator in a remote
session (`setting_remote_cannot_widen`):

1. Turning the setting on, or raising the longest flag length.
2. Setting the flag on an outside party's grant, or moving the flag's end later.
3. Renewing or widening a grant that carries the flag: a later end, another right or a wider scope,
   also through an edit to a site-defined role it holds. Another Administrator may do this once the
   flag is off, unless the owner's side ended that party's access
   ([settings-and-rights.md](settings-and-rights.md), "Ending access"). Taking the flag off is an act
   of End access, and of End outside access, which the Owner role holds. Taking only the flag off
   does not count as ending the party's access: the grant still works on site, another Administrator
   may renew it there, and only an owner administrator can set the flag again.
4. Resetting the password or second factor of a person whose outside grant carries the flag, since
   whoever resets a sign-in can then use it. The same rule for an owner administrator and others on
   the owner's side is in [configuration-identity.md](configuration-identity.md), "Outside parties and
   handover".
5. Loosening who may open an access window, the window length, or remote update apply.
6. From v0.17, setting up, marking, changing or removing the owner's identity provider or its group rows, as
   [configuration-identity.md](configuration-identity.md), "Outside parties and handover", says, and
   never from a remote session. Before the site is owner-held, that section lets an outside party
   set it up.

**An update is no way round this** (design lead, 2026-12-22). Where an update lets an outside party's flagged grant do
more with something that the running build already has, through a built-in role, a site-defined role or a right that
the grant holds, accepting it widens that grant. A grant whose flag has ended does not count. The preflight lists the
grants that do, and then:

- In a remote session the accept is refused to everyone (`setting_remote_cannot_widen`).
- In a local session only an owner administrator may accept it (`access_needs_owner_administrator`), so an outside
  Administrator who stands in the building cannot widen their own reach.
- Or somebody with End access or End outside access takes the flag off first, which a remote session may do as well.
  That publishes a revision, so the preflight runs again. A site that is run only from afar is therefore not stuck.

The refusal names the grants. An update that lets no flagged grant do more is not held up, and none of this lets an
update in by itself: any difference in who may do what makes the result "not all same", and a person accepts it.

Before the site is owner-held nobody can turn standing access on.

**What still needs a window.** The flag replaces the window for the rights of the grant and nothing
more. A remote BACnet tunnel still needs an open window. So does every act the remote update apply
setting covers when an outside Administrator does it: staging and applying an update, changing the
release channel, and turning on automatic get or apply.

**Applications and agents.** An outside party's application or service is marked when it is made
([configuration-identity.md](configuration-identity.md)), and its grant takes the flag under the same
rules as a person's. An agent sponsored by an outside party, or a
standalone agent marked as one, takes the flag only from an owner administrator, in a local session
with a second factor in the last 5 minutes. A sponsored agent's flag works only while its sponsor's
grant carries one that has not ended. The flag goes on the grant of one named person, application,
service or agent, never on a group taken from an identity provider.

**Turning it off.** Any Administrator may, with a fresh sign-in and a reason, as for every change in
this group. From a remote session it also needs a second factor in the last 5 minutes. Over the site
link it is refused while the link's writes are off; ending the outside party's access works there
instead. The confirmation first lists every person, application and agent that will lose remote
access, so an application that carries occupant requests is not cut off unseen. From the next
request each is refused, unless a window is open for it. Their remote sessions end, and their claims
follow the rules for an ended session. The same act publishes a revision that takes the flag off
every outside grant, so turning the setting on again restores none.

**Seeing it.** From v0.8.1 the Sessions and access windows page says whether the setting is on and lists
each outside grant that carries the flag, with the flag's end and who set it. The posture view lists
the same once it has a screen. Turning the setting on or off, and setting the flag on an outside
grant, are audit records and also event kinds for the site's event routes. The audit record of every
act an outside party does remotely names what allowed it: the window, or the standing flag.

## Seeing and ending remote sessions

Decided 2026-12-20 (owner question 3, against the recommendation): remote sessions are seen where
every session is.

- The audit trail records each remote sign-in, each window opened and ended, and every act in a
  remote session with origin remote and its road.
- The administration page lists open sessions with origin and road, and open windows with their
  end time. Anyone with End access ends a session or a window there, or
  ends the grant; an Owner, who holds End outside access, does so for outside parties
  ([settings-and-rights.md](settings-and-rights.md), “Ending access”).
- The idle limit and the window's end time close a forgotten remote session.
- A site may turn on, as settings: a banner in every local session naming who is in remotely and
  until when; a remote access switch at the console that ends every remote session and refuses new
  ones while it is closed (a `kelva` console command over the console socket, never an API operation,
  so no session can close or open it); and remote access event kinds (listed under
  "Site settings") for its event routes. The banner and the event kinds are off by default, and the switch is open.

## The remote ceiling

| Act | Local | Remote |
| --- | --- | --- |
| Read what the grant allows; toolbox diagnostics | Yes | Yes |
| Operator-level writes, overrides, acknowledging, shelving | Yes | Yes |
| The Emergency level | With the right | Never (fixed) |
| Submit or cancel an occupant request, as a tenant app | With the right | With the right; over the site link only while "Occupant requests through the site link" is on |
| Submit, cancel or end an occupant request, as staff | With the right | With the right; over the site link only while "Writes through the site link" is on, ending included, like the release of any claim |
| Test writes and checkout runs | Yes | With a local witness |
| Sensor checks | Yes | Never: the person who measured records it ([engineering-commissioning.md](engineering-commissioning.md), AIO-929) |
| ReinitializeDevice, DeviceCommunicationControl, controller backup and restore | With the right | With the right (owner question 4); a local witness per action is a site setting, off |
| Device time sync | With the right | With the right |
| BBMD and foreign-device edits, routing-table edits, the node's alarm recipient entry | With the right | With the right, like the other device actions |
| Trip a stop switch | Yes | Yes |
| Reset a stop switch | Administrator, fresh sign-in | Any Administrator with a second factor in the last 5 minutes (owner question 5) |
| Drafts, publish within the grant, sequence promotion | Yes | Yes |
| End access, End outside access | With the right, fresh sign-in and a reason | The same, with a second factor in the last 5 minutes |
| Authority changes, including opening an access window | Administrator, fresh sign-in | The same, with a fresh second factor |
| Stage and apply an update | Administrator, fresh sign-in; only an owner administrator where it lets an outside party's flagged grant do more ("An update is no way round this") | An owner administrator with a fresh second factor; the health window protects it. Never where it lets such a grant do more |
| Unpair the site link | Administrator, fresh sign-in | Administrator with a fresh second factor (after the first release) |
| Restore a bundle, roll back an update | With the right | Never (fixed) |
| Node settings file, recovery, decommission | Console only | Never (fixed) |
| The acts kept for an owner administrator ("Standing remote access for outside parties") | Owner administrator, fresh sign-in | Never |
| Change remote ranges | Administrator, local or console; an owner administrator once the site is owner-held | Never (fixed) |
| Change interface roles | Console only | Never (fixed) |
| Open a BACnet routing session | Engineer | Never in the first release; later only as a tunnel inside a window |

Road `site-link`: the Remote column applies only while the site setting "Writes through the site
link" is on. While it is off, that road reads what the grant allows, acknowledges, shelves, adds
notes, trips a stop switch and ends access, nothing else (`site-link.md`, owner decision of
2026-12-19; ending access is a design-lead reading of 2026-12-21: it only lowers authority, as
tripping a stop switch does), with one exception: occupant requests from a tenant app have their own
setting, "Occupant requests through the site link", which opens no other write (owner, 2026-12-21,
AIO-51). The
fixed floors hold either way, and no tunnel rides the site link.

## Identity across sites

Decided 2026-12-20 (owner question 7): a node may trust up to four OpenID Connect issuers, each
marked owner or outside party. Accounts still link by issuer and subject, never email. A person
from an outside issuer is an outside party, so the dated grant and the outside-party rules for
remote work apply to them without anyone remembering to mark it. An integrator's staff then sign in to every site with their
company identity, and an engineer disabled there can start no new session through the provider at any
site. A session already open runs to its limits, and a linked local password and a role from a
provider group stop within the provider sign-in limit, 30 days by default. End access cuts all of
them at once on the node where it is used, and on no other ([configuration-identity.md](configuration-identity.md), "When a person is disabled at
the provider").

## Stronger sign-in

Decided 2026-12-20 (owner question 8). A passkey's relying party must be a domain name, never an
IP address, so the password and the one-time code of configuration-identity.md stay beside it. Every remote
road can give the node a name: the site's own DNS, a name from a mesh VPN, or the site link's relay name.

- When the node is reached by a DNS name and its listener certificate covers it, the node offers
  passkeys bound to that name.
- Where such a name exists, remote Administrator and Engineer sign-ins need a passkey, or a factor
  the identity provider reports as phishing-resistant, with one exception for making the first
  passkey (below). A one-time code is the fallback where no name exists, and the posture view says
  which applies.
- Every remote sign-in needs a second factor, whatever the role's own setting: a fixed floor
  (threat model L4). A site may relax the second factor per role only for local sign-ins.
- Local sign-in rules do not change.

**Each node has passkeys of its own** (owner, 2026-12-24; AIO-1238). The relying party is the whole host name the
person used, never a parent domain, and the node accepts an answer only from exactly that name. So:

- A person makes a passkey at each node, and one for each name they use it by, such as a local name and a relay name.
  The browser offers the right one by itself.
- One passkey shared by many nodes under a relay's domain is refused as a design. It needs the relay, it makes the
  domain's owner the relying party of every site, and it conflicts with listing that domain as one whose names belong
  to different parties. In a trial (Chromium 159, 2026-12-24) making it again for the same person at a second node
  silently replaced the first. A person with many sites uses their company's provider instead ("Identity across sites").
- The node asks for user verification, a PIN or a fingerprint, and refuses an answer that does not report it. So a
  passkey is a whole sign-in and counts as both proofs. The user handle is random for each account and
  says nothing about the person.
- Adding a passkey needs a fresh sign-in, and from a remote road a fresh second factor. It is a security notice to that
  person from v0.11.2 on (AIO-971 brings the notices at v0.9).
- When a node gets another name, passkeys for the old one stop working. The change says so first and counts whom it
  leaves with a password and a one-time code only. They get a passkey for the new name as below.
- On a shared station a passkey kept in the station's own login would let anybody there use it. The page says so and
  points to a hardware key or the password.

**The first passkey for a name that is used only from outside** (owner, 2026-12-24; AIO-566). A passkey for a relay's
name, or for a new name of the node, can only be made at that name. An Administrator or Engineer who comes in there
already needs one. So the rule above has one exception, for one person and one passkey at a time, with two ways to it:

- **Somebody who can sign in on site allows it for themselves.** In a local session with a fresh sign-in and a fresh
  second factor, also where the role needs none on site, they name the host, which must be one that the listener
  certificate covers. For 72 hours their password and one-time code then open a session at that name. It can add one
  passkey for that name and do nothing else, and it ends with that.
- **Somebody who never comes on site gets an invite code** that was marked for use from outside
  ([configuration-identity.md](configuration-identity.md), "Invite codes"). At such a name they make the passkey with
  the code as its proof, beside a password and a one-time code. A person who has an account already gets the code by a
  reset.

Nobody allows it for another person in any other way. Only storing the passkey spends the permission, so of two
sessions one succeeds. It also ends after the 72 hours (counted as for an invite code), with a reset of the sign-in, when
the person's access or remote flag ends, and in every store that comes from a restore, a return or a rollback. A new
one replaces the one before. Allowing it and using it are audit records and security notices to that person, with the
address that used it, and who finds it spent knows that somebody else was there. Where neither way is open, the site
setting for the kind of second factor is left, and it holds for everybody.

**The library is chosen when v0.11.2 is shaped** (AIO-566; checked 2026-12-24 with cargo-deny against `deny.toml`).
`structured-webauthn` 0.1.1, `passki` 0.5.1 and `passkey-auth` 0.3.2 pass, but each is young and has one maintainer, and
none was tried on a real sign-in. `webauthn-rs` 0.6.3 is MPL-2.0, which `deny.toml` refuses, and `webauthn_rp`
0.3.0 had three open advisories on 2026-12-23. The `passkey` crates are for the client's side. If none of the first three holds up in review, the owner decides whether MPL-2.0 is allowed for `webauthn-rs` and the crates of its
project that it brings, about five. It asks for the source of its own files only, so the node's licence would stay as it
is, and each release would say where that source is. If the answer is no, a remote Administrator or Engineer keeps the
one-time code also where a name exists, until a library fits, and the posture view says so. That changes the rule above, so
it is part of the same question.

## Field tools

Decided 2026-12-20 (owner question 6, answered in words, then questions 6a to 6c): grow Kelva's own
toolbox so outside tools are rarely needed, let a technician's PC on site reach the field through
the node, and add remote tunnels for outside tools after the first release.

Every write to equipment passes command authority, without exception (AGENTS.md rule 5; owner,
2026-12-20). Two ways reach the field:

| Way | What the technician gets | Passes command authority | What the node records |
| --- | --- | --- | --- |
| Kelva's toolbox, write mode | Any writable property, BBMD and router tables, device backup and restore, objects, files, the node's alarm recipient entry | Yes | Every act as a typed operation |
| BACnet routing session | Their own BACnet tool reads the field networks | Reads only: the router refuses every write and every other request that changes a device | Each forwarded request: source, device, service; every refusal |

### Toolbox write mode (v0.7 Diagnose and v0.7.1 Commission)

Decided 2026-12-20 (question 6a). Beside checkout, through command authority. It was called engineering mode until 2026-12-27; the name went to a mode of the workspace that gives no such leave ([operator-workspace.md](operator-workspace.md), “The shell”). The mode itself and items 1, 2, 6 and 7 ship at v0.7 Diagnose; items 3, 4 and 5 follow at v0.7.1 Commission, with the file store (AIO-852, AIO-853). Items 1, 4 and 5 need the Engineering write right; items 2, 3, 6 and 7 are device actions, each with its own right ([settings-and-rights.md](settings-and-rights.md)). The device actions not listed here (time sync, reinitialize, communication control, acknowledging on a controller and a field schedule write) run outside write mode and need only their own right (AIO-899).

**Off until enabled for the device** (design lead, 2026-12-22, AIO-895). An act of items 1, 4 and 5 that changes a device is off by default, as every device action is. An Administrator enables engineering writes per network or device, and at a site with a BMS for one device at a time, in the Device actions settings group. The right and the mode do not replace that: without it the write is refused with `device_engineering_write_off`, which names the device and the setting. Reading a File object changes nothing and needs only the right and the mode. An engineering write names a device's property, not a point, so it needs no allow list entry. Where that property is one that a point of the site carries, the point's allow list entry, its limits and the claim rules hold as well, so the mode is never a way round them.

The items:

1. Engineering write of any writable property, not only Present_Value, as a claim with a reason
   and an automatic release time, except the properties a device action owns, such as a
   Notification Class's Recipient_List (item 7), a schedule's or calendar's entries (the field
   schedule write), BBMD and foreign-device tables (item 2) and routing tables (item 6). Those are
   refused here and written only by their device action.
2. BBMD table and foreign-device edits, with a preview of which devices each edit reaches and the
   table before it kept, so one step puts it back. These are not reachability changes of the node:
   the confirm window watches the node's own listener, which a BBMD edit does not touch.
3. Device backup and restore by the standard's backup procedure, the file kept in the node's file store
   ([file-store.md](file-store.md)) with its digest and recorded, never signed: it is something the node takes in ([certificates-and-keys.md](certificates-and-keys.md),
   “What the node signing pair signs”). Amended 2026-12-21 by the design lead (AIO-839): question 6a had
   the file signed; the node takes it in, so it is kept with a digest instead.
4. Object create and delete; Schedule, Calendar, Notification Class and Trend Log configuration
   (their other properties: writing a schedule's or calendar's entries is the field schedule write
   device action; a Notification Class's recipient list is written only by item 7).
5. Read and write of File objects for a maker's firmware or configuration files, with a hash
   recorded. The files are kept in the file store, bounded and encrypted, as backups are
   ([file-store.md](file-store.md), “Controller files”).
6. Routing-table edits on site routers, behind the device-action right.
7. The node's alarm recipient entry: add or remove the node's own entry in a controller's
   Notification Class recipient lists, a device action of its own (owner, 2026-12-21,
   [device-onboarding.md](device-onboarding.md), question 2; made a device action by the design lead
   after the build lead's review). A guided act per device finds the classes the device's alarming
   objects use and previews the change. It changes the list one element at a time, adding or
   removing the node's entry only, never by writing the whole list, so it cannot drop another
   recipient such as the BMS's. It reads the list back and refuses if the result differs from the
   preview, and keeps the list as it stood before, so one step removes the entry again, as item 2
   keeps its table. It records whether the node added the entry or found it already there, and a
   removal takes out only an entry the node added. Like every device action it has its own right and
   is off until an Administrator enables it per network or device, and at a site with a BMS per device
   only (owner, 2026-12-21). The stack's client offers the list
   element services (`bacnet-client` `add_list_element` and `remove_list_element` on rusty-bacnet's
   `dev` branch); the build confirms them at the pinned commit, and anything missing is an ask there.

Write mode is entered per session (design lead, 2026-12-21, AIO-563), only with Engineering write; a device-action right alone does not enter it, and each device action inside it still needs its own right. A person with the
Engineering write right ([settings-and-rights.md](settings-and-rights.md)) turns it on for their own session with a fresh sign-in; it ends when they turn it off, when
the session ends, or at the session's idle limit, and it is never carried to another session or
restored after a restart. Every act in it is still checked one by one against the person's rights
and, from a remote session, the remote ceiling; entering the mode grants nothing by itself.
Entering and leaving it, by hand, at the session's end or at the idle limit, are journal entries
naming the person and the session, so the audit reader shows the span each act fell in.
The switch between Building and Engineering neither starts nor ends it, and the header shows it in both while it is on
([operator-workspace.md](operator-workspace.md), “The shell”).

This amends [troubleshooting-toolbox.md](troubleshooting-toolbox.md), which kept every tool
read-only: the read-only tools stay as they are, and write mode is a separate class whose
every act is a command authority action. A maker's proprietary programming that needs writes
outside these operations is not offered through the node in v1: read-only routing lets a maker's
tool look, and a change goes through write mode or a device action's own right.

### BACnet routing sessions

Decided 2026-12-20 (question 6b); built at v0.17 Integrate, after the first release (owner, 2026-12-22). This amends the lifecycle note's rule that the node never routes
between management and field, for application-layer BACnet routing only. IP forwarding stays off,
and the firewall profile keeps every other protocol apart.

- A new interface role, **service**, for a spare port or VLAN where a technician plugs in. A site
  setting may also allow routing sessions from the management network. The service role is the
  default. From the management network, only a source address outside every declared remote range
  may use the session; a request from inside one is refused, so a site VPN user never reaches the
  field through a routing session (the remote ceiling).
- A person with the Open routing session right (Engineer and up; [settings-and-rights.md](settings-and-rights.md)) opens a routing session. Routing is off by default, one session
  at a time, 8 hours by default. Kelva routes BACnet between the service network, as its own network
  number, and the field networks it reaches.
- Every forwarded request is recorded by source, device and service, and every refusal with it.
- **The tool cannot change routes.** The node's router runs the stack's `Hardened` control policy,
  and its authorizer refuses every route-changing control that arrives on the service or tunnel
  port: I-Am-Router-To-Network, I-Could-Be-Router-To-Network, Router-Busy-To-Network,
  Router-Available-To-Network, Initialize-Routing-Table and Reject-Message-To-Network. A refused
  control is never learned from and never passed on to another port. What-Is-Network-Number and
  Network-Number-Is are not route changes: the stack keeps them on their link, and the service and
  tunnel ports have a configured number, so one arriving there teaches nothing.
  The driver's client keeps a table of its own, learned on the field port only (driver binding
  note, "Many devices on one BACnet network"), so the router's table never steers the node's own
  reads and writes.
- **The router's own field port.** The router runs only while a session is open. Its field port is a
  B/IP port of its own on the field interface, at a UDP port apart from the driver's (a site
  setting), because two B/IP ports cannot share one address and UDP port. On the field side it is
  a plain station where the driver is one, and registers as its own foreign device where the driver
  registers as one.
- **The session's network number.** The service network's number, and a tunnel's, is a site setting
  with no default. It is checked against every network number configured or learned from a field
  router, and a session does not open while they conflict. The stack's router announces the
  networks behind its other ports when it starts, on every port, so the field learns the session's
  network when a session opens; the conflict check is what makes that harmless. A route to it
  that field routers keep after the session ends leads to a network with nothing on it.
- **The node's own device.** Requests from the tool's network to the node's own BACnet device meet
  that device's refusals (threat model F5: no write, no device control, no reinitialize), whatever
  the allow list lets through toward the field.
- **Read-only, always, by an allow list.** From the tool toward the field, the router forwards
  only these services and refuses every other: confirmed ReadProperty, ReadPropertyMultiple,
  ReadRange, AtomicReadFile, GetEventInformation, GetAlarmSummary and GetEnrollmentSummary;
  unconfirmed Who-Is and Who-Has. Everything else is refused, including every write, device
  control, object create and delete, list element changes, AtomicWriteFile, AcknowledgeAlarm,
  LifeSafetyOperation, subscriptions, time synchronization, WriteGroup, You-Are and both private
  transfer services, and every network-layer message toward field routers except the router's own
  answers to Who-Is-Router-To-Network and What-Is-Network-Number. From the field toward the tool,
  replies to forwarded requests, I-Am, I-Have and event and COV notifications pass. A refused
  confirmed request gets an error in the device's name, so the tool shows a refusal, not a timeout.
  The error is services, service-request-denied by default; a site may choose a Reject instead.
  Each segment of a confirmed request is judged on its own. A segmented request refused at its
  first segment always gets a Reject (the chosen reason, or unrecognized-service where Error is
  chosen, as settled with the stack on its forwarded-request hook), because a client still sending segments accepts only a Reject at that point (BACnet
  clause 5.4.4.2); the router keeps no state per transaction. A refused unconfirmed request is
  dropped silently. The node is called once per refused request, at the request or at a segmented
  request's first segment, and later segments are dropped without another call, so the audit trail
  holds one entry per refusal.
  A service added to the protocol later is refused until this list names it. Writes are made in
  Kelva's write mode, through command authority (owner, 2026-12-20).
- **No routing session before the stack can filter.** rusty-bacnet has a hosted multi-port router
  (`bacnet-network`, `BACnetRouter` over `bacnet-router-core`); its control policy gates only
  routing-table messages, and forwarded APDUs pass with no hook (read at dev f7b6df9). An admission
  hook on forwarded APDUs is an issue in that repository (GitHub #3162). Until Kelva's pin carries
  it, the node offers no routing session at all.
- On B/IP and MS/TP a sender's address can be forged, so the refusal is what keeps writes out, not
  the source address; the session's interface and time box bound who can use it. On a BACnet/SC
  port the audit record carries the peer's verified identity.
- A routing session is listed in the exposure statement and the posture view while it is open. It
  is not a reachability change: it does not touch the HTTPS path, so the confirm window does not
  apply; its time box and early close do that work.
- **Bounds.** Forwarded traffic has its own request budget, separate from the node's polling budget,
  so a tool on the service network cannot starve collection; a request past the budget is dropped and
  counted. The budget counts requests, not what they bring back: one global Who-Is draws an I-Am
  from every device on site, onto the field links and the MS/TP trunks behind routers. So a
  broadcast Who-Is or Who-Has from the tool costs the budget as many requests as the node knows
  devices on the networks it reaches, and a tool that wants a narrow answer gives a range. Audit records of forwarded requests are bounded per session: every refused request is
  kept up to a cap and then counted, and reads are kept up to a cap, then counted by device and
  service.
- **Stop switches.** A routing session writes nothing, so neither stop switch (Stop agents, Stop
  automation) has anything in it to stop; tripping either leaves an open session as it is.

### Remote tunnels (after the first release)

Decided 2026-12-20 (question 6c, narrowed by the owner the same day). Off by default, and only
inside an access window:

- **BACnet over a remote road.** The remote tool registers as a foreign device on a Kelva port bound
  to a remote interface, and reaches the field through the router under the routing-session rules:
  read-only, with the same refusals.
- **No TCP tunnel to a device in v1.** Kelva cannot see inside a TCP relay, so it could carry writes
  around command authority. A later note may propose it as an exception of its own.

Each tunnel session is an audit record: person, window, targets, requests and refusals, start and
end. The exposure statement and posture view list open tunnels.

#### The tunnel port (design pass, 2026-12-20, AIO-568)

A tunnel is a routing session whose tool side is a foreign-device port instead of a service
interface. Everything the routing-session section says holds for it: the allow list, the refusal
in the device's name, the route controls refused, the checked network number, the node's own
device's refusals, its own request budget, the bounded audit records and the stop switches. These
rules are added:

- **Who and when.** A person with Open routing session opens a tunnel over HTTPS on a remote road, and
  only inside an open access window that names them. They give the IPv4 address of their tool as
  the remote interface sees it; the stack's foreign-device policy matches addresses, not UDP ports.
  One routing session exists at a time, local or tunnel. A tunnel ends at the first of: the
  window's end, its own length (the routing session length, 8 hours by default), the person's grant
  ending, an early close by them or by an Administrator, no BACnet traffic from the tool for the
  remote idle limit, the tunnel setting turned off, the remote access switch closed at the console, or a
  node restart. Nothing reopens it by itself.
- **Only on a remote interface.** The port is a B/IP UDP port bound to the address of one interface
  whose role is remote (road `host-vpn`). It is never opened on a management, field, service or
  both interface, for a declared remote range, or on the site link. While the tunnel setting is on,
  every field B/IP port is bound to its own interface address, never the wildcard address, so no
  field port receives what is sent to the remote interface. The default is 47809, apart from the
  field ports' usual 47808.
- **The port drops what it was not opened for.** The port itself, not only the firewall profile,
  drops every datagram whose source is not the named address, since a site that runs its own
  firewall turns the profile off and B/IP needs no registration to send. Until a live entry exists,
  it takes nothing but Register-Foreign-Device. The firewall profile, when on, opens the port only
  from the named address and only while the tunnel is open.
- **A foreign-device table of one entry, and no BBMD.** The port answers Register-Foreign-Device
  under the stack's fail-closed foreign-device policy: the named address only, one entry, a low
  registration rate, and a time to live no longer than the tunnel has left. A longer one is
  refused, not shortened. Its broadcast distribution table is empty, so it forwards to and from no
  other BBMD, and it refuses Read-Broadcast-Distribution-Table, Read-Foreign-Device-Table and
  Delete-Foreign-Device-Table-Entry. Distribute-Broadcast-To-Network from the registered tool is
  handed only to the router, which judges it by the allow list (Who-Is and Who-Has pass, every
  other broadcast is dropped). The port broadcasts nothing on the remote link and forwards nothing
  to another foreign device. On the field side the node stays a foreign device or a plain station,
  as "Beside an existing BMS" in the driver binding note says; it never becomes a BBMD there.
- **Its own network number.** The port is a network of the node's router, with a number of its
  own, set and checked as the service network's is. A field device sees the tool behind the node's
  router and nothing else of the remote road.
- **The end is enforced.** At the end the node deletes the table entry (which also ends the stack's
  grace period on it), closes the port and drops any answer still on its way to the tool. A
  registration after the end gets no answer, because the port is closed.
- **The source is not proof.** UDP sources can be forged, so the remote interface's own peer
  authentication, the window and the time box are the boundary, as for a routing session. The
  allow list is what keeps writes out.

The stack's hosted BBMD (`bacnet-transport` `bbmd`, with `ForeignDevicePolicy`) holds the table
and the policy. When the work is scheduled, these are checked against the stack at Kelva's pin, and
any it does not meet is an issue in that repository before the build starts: that the BBMD port
can be a port of the hosted router, beside the admission hook on forwarded requests (GitHub
#3162); that the table reads can be refused (at f7b6df9 the hosted BBMD answers them
unconditionally); that Distribute-Broadcast-To-Network can be handed to the router alone, with no
re-broadcast before a router hook; that the port can drop datagrams from any other source; and
that the router's startup announcements (Network-Number-Is and I-Am-Router-To-Network, which at
f7b6df9 it queues on every port when it starts) can be kept off the tunnel port or sent to the
registered tool alone, so the port still broadcasts nothing on the remote link.

## Site settings

Every control above is a site setting with the owner's answers as defaults, in the "Remote access"
group of the settings register ([settings-and-rights.md](settings-and-rights.md), AIO-548). That
note owns the mechanics: changing one needs Administrator; every change needs a fresh
sign-in and a written reason, since the group is a safety group; agents change none. The shipped Cedar forbid rule
`setting_remote_cannot_widen` refuses, from a remote session, a change that widens remote reach,
and only that: a setting the register marks as widening remote reach, such as those marked below,
moved in its looser direction. The mark lives in the register, and any owning note may set it: certificates-and-keys.md
marks every looser change in its group, adding a trust anchor included. Other looser settings may be
changed remotely under the register's usual rules. A remote range change from a remote session is
refused as a fixed floor (`setting_fixed_floor`,
case 48 of settings-and-rights.md).

**Direction, scope and home of the rows below** (design lead, 2026-12-22, AIO-915). The safer
direction of every row is the one that gives less reach from outside: off, shorter, fewer, required
before waived, refused before allowed, local before remote. A range list, an interface role, a network
number and a port have no order and declare "none". In four rows "off" is not the safer side: the
banner and the event kinds are safer when on, the local witness for disruptive device actions is safer
the more actions it covers, and the console switch is safer closed. The switch says "closed" and
"open", never "on" and "off", which people read both ways.
Every row is a site setting at site scope only, with two exceptions that no API operation changes: the
interface roles, in the node settings file, and the remote access switch, which is box state in the
store that only the `kelva` console command sets. Whoever administers the box may use that command, it
is an entry of the audit trail, and a bundle neither carries the switch nor restores it.

**No store that takes another's place opens it** (design lead, 2026-12-22, AIO-915). When one store
replaces another of the same site on a box, by an update, a restore, a return or a rollback, it takes
over the switch as the replaced store had it, written before the store is moved into place, and closed
if the replaced store cannot be read ([node-updater.md](node-updater.md), "Remote access stays closed"). Until what was
ended has been carried over too, the switch counts as closed whatever the store says ("The carry-over file" there), and the
console command has that done before it opens the switch.
A restore on a clean box, a copy included, starts with the switch closed, whatever the site had before,
and the restore screen says so; [configuration-identity.md](configuration-identity.md), "Restore", says
what counts as clean. Only the console command opens it. A first install is no restore and starts with
it open.

| Setting | Default | Range or choices |
| --- | --- | --- |
| Remote address ranges per management interface | None declared (posture warns) | A list of ranges, or "no VPN onto this network" |
| Interface role per interface | Both on a one-interface box | Management, field, both, remote, service; in the node settings file, at the console only |
| Remote flag on a new owner-staff grant (widens remote reach) | Off | On or off per grant |
| Standing remote access for outside parties (widens remote reach; turned on only by an owner administrator) | Off | On or off; operated, takes effect at once |
| Longest remote flag on an outside grant (widens remote reach; raised only by an owner administrator) | 90 days | 1 to 365 days |
| Access window length (widens remote reach) | 8 hours | 1 hour to 7 days |
| Who may open an access window (widens remote reach) | An owner administrator | An owner administrator, or any Administrator |
| Remote idle limit (widens remote reach) | 30 minutes | 5 minutes to the local idle limit |
| Remote absolute session limit (widens remote reach) | The local limit | Shorter only |
| Kind of second factor on remote sign-in (widens remote reach) | Phishing-resistant where a name exists | Phishing-resistant, or any factor; a second factor itself is a fixed floor |
| Passkeys when reached by name (widens remote reach) | On | On or off |
| Remote session banner | Off | On or off |
| Remote access events | Off | Per kind: sign-in, window opened, window ended, standing outside access turned on or off, flag set on an outside grant |
| Remote access switch at the console (opening it widens remote reach) | Open; closed after a restore on a clean box | Closed or open |
| Local witness for disruptive device actions (widens remote reach) | Off | Off, or per action |
| Local witness for remote test writes (widens remote reach) | Required | Required, or waived per point class for setpoints and modes |
| Remote stop switch reset (widens remote reach) | Any Administrator, fresh second factor | Per party: allowed, with a local witness, refused |
| Remote update apply (widens remote reach) | An owner administrator, fresh second factor | Also outside Administrators in a window; or local only, which also refuses remote changes to the release channel and automatic get and apply ([releases-and-channels.md](releases-and-channels.md)) |
| Trusted identity providers (adding one widens remote reach) | One | Up to four, each marked owner or outside party |
| BACnet routing sessions (widens remote reach) | Off | Off; service role only; service role and management network |
| Routing session length (widens remote reach) | 8 hours | 1 to 24 hours |
| Writes through the site link, after the first release (widens remote reach) | Off | On or off |
| Occupant requests through the site link, after the first release (widens remote reach) | Off | On or off; the site's occupant request types only |
| Remote BACnet tunnel, after the first release (widens remote reach) | Off | On or off; read-only like a routing session |
| Remote BACnet tunnel port, after the first release (any change widens remote reach) | 47809 | A UDP port other than every field port, on remote interfaces only |
| Service network number, and a tunnel's (any change widens remote reach) | None: a session does not open until it is set | 1 to 65534, apart from every network configured or learned on the field side |
| Routing-session router's field port (any change widens remote reach) | 47810 | A UDP port on the field interface other than the driver's and every other field port |

A port number and a network number have no looser direction, so the register marks every change to
either as widening remote reach, and `setting_remote_cannot_widen` refuses it from a remote session.

**Fixed floors, not settings.** The Emergency level is never remote. Restore and rollback are
never remote. Node settings, interface roles, recovery and decommission stay at the console. Remote
ranges cannot be changed from a remote session. Every remote sign-in needs a second factor. IP
forwarding stays off. These are what make "local" mean
something, so no setting undoes them.

## Not done

- No IP routing and no VPN server in the node. BACnet routing and the BACnet tunnel are
  application-layer, read-only, off by default and fenced. No TCP relay to a device.
- No screen recording or keystroke capture: the audit trail of typed operations is the record.
- No remote access for occupants; they act only through an application (decided), which may itself be
  off site under the occupant request setting above.
- No hosted service in this repository. The self-hosted relay is open, as decided for AIO-51.

## Phasing

| Work | Milestone |
| --- | --- |
| Remote origin: interface role, remote ranges, road in session and audit, posture warning | v0.6 Command |
| Remote flag on grants and the remote ceiling in the decision function, with matrix cases; remote stop switch reset | v0.6 Command |
| Remote device actions in the ceiling (ReinitializeDevice, DeviceCommunicationControl, controller backup and restore) and the local witness settings | v0.7.1 Commission |
| Toolbox write mode: property writes, BBMD, foreign-device and routing tables, the alarm recipient entry | v0.7 Diagnose |
| Toolbox write mode: controller backup and restore, object create, delete and configuration, File objects | v0.7.1 Commission, with the file store |
| Access windows, standing remote access for outside parties, remote idle and absolute limits, the banner, console switch and event settings, the Sessions and access windows page | v0.8.1 Operate |
| Several identity providers marked by party | v0.17 Integrate, beside OpenID Connect sign-in (owner, 2026-12-21, AIO-565, to ship with sign-in; both moved here by the owner on 2026-12-22) |
| BACnet routing sessions and the service role | v0.17 Integrate, once Kelva's rusty-bacnet pin carries the forwarded-request hook; read-only |
| Passkeys when reached by a name | v0.11.2 Harden |
| The site link | v0.13 Link |
| Remote tunnels | After the first release |

The gaps between these milestones are intended. Until v0.6 the HTTPS listener knows no remote
origin, so a VPN onto the management network counts as local; no real equipment is written before
v0.12 First release, and no node before v0.6 Command opens a command path. Until v0.8.1 there are no access
windows and no setting for standing outside access, so outside parties hold no remote flag at all: a
grant's remote flag is for owner staff only until then. From v0.8.1 a window, and the check on an
outside grant's remote flag, read the outside-party mark on the person, application, service or
standalone agent. Until v0.17 adds trusted issuers marked by party, that mark is the only one. Who may set or
change it is in [configuration-identity.md](configuration-identity.md), "Outside parties and
handover". Clearing an outside mark is also refused from a remote session, as every change that
widens remote reach is.

## Owner decisions

| # | Question | Decision |
| --- | --- | --- |
| 1 | How does the node tell a VPN user from someone on site? | Remote interface role and declared remote ranges; posture warns until declared (2026-12-20, as recommended) |
| 2 | Is remote access standing or on demand? | Remote flag on grants; owner staff standing; outside parties by access window, 8 hours default, 7 days at most (as recommended) |
| 2a | May an outside party hold standing remote access? | Yes, with all the rights of its grant, where an owner administrator turns the setting on and flags the grant; off by default (owner, 2026-12-21, against the recommendation, which was read-only standing access) |
| 3 | What do people on site see, and who can stop it? | Audit trail and administration page only; banner, switch and event are settings, off (against the recommendation) |
| 4 | May disruptive device actions be done remotely? | Yes, with the right, audited; witness per action is a setting, off (against the recommendation) |
| 5 | May a stop switch be reset remotely? | Any Administrator with a fresh second factor (against the recommendation) |
| 6 | May remote engineers reach field controllers with their own tools? | Answered in words: grow the toolbox, allow on-site routing, explore tunnels |
| 6a | Grow the toolbox? | Engineering mode, now Toolbox write mode, in v0.7 Diagnose through command authority (as recommended) |
| 6b | Where may on-site routing start from? | Service role by default; management network where a setting allows (as recommended) |
| 6c | Which remote tunnels, and when? | BACnet, inside an access window, after the first release; the TCP tunnel is left out of v1 (owner, 2026-12-20, on review) |
| 6d | May a technician's own tool write through routing? | No: rule 5 stays absolute; routing is read-only and waits for the stack's filter; writes go through engineering mode, now Toolbox write mode (owner, 2026-12-20, on review) |
| 7 | More than one identity provider? | Up to four, each marked owner or outside party (as recommended) |
| 8 | Phishing-resistant sign-in for remote administrators? | Required where a DNS name exists; one-time code fallback (as recommended) |
| 9 | Site link in the first release? | No, after it (as recommended) |

## Sources

Public guidance read on 2026-12-20: CISA and partners, *Primary mitigations to reduce cyber threats
to operational technology* (May 2025); the NCSC-led *Secure Connectivity Principles for Operational
Technology* (2026), read through a public summary; the Australian Cyber Security Centre's
*Industrial control systems remote access protocol* (October 2021); the WebAuthn relying party ID
rules. IEC 62443-3-3 was read only through public summaries; no standard text is reproduced here.
rusty-bacnet read at dev f7b6df9.

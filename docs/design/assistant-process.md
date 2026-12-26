# Design note: how the assistant runs beside the node (AIO-779)

Status: accepted by the owner on 2026-12-20, with all five owner questions answered as recommended.
Corrected in the build lead's first review the same day: the socket's own directory, no socket
activation, the token endpoint and event stream on the socket, every role credential road-bound, the
`local-agent` road in the origin table, an allow-list field fence, the node switching without the
assistant, the first install, and the assistant's settings. Design only: nothing here is built or
measured, and every timing and size is a starting value for the bench and the performance budget to
confirm. It builds on the [agent experience note](agent-experience.md) (AIO-569), the
[API and agent interface note](api-agent-interface.md) (AIO-18), the [site link note](site-link.md)
(AIO-51) and the [node updater note](node-updater.md) (AIO-546), and reopens none of them.

## Summary

The assistant is the optional process that holds the model provider interface and runs the specialist
roles, the Front desk role answering people in the workspace as their sponsored agents. The accepted
notes settle what it is: its own package at the node's version, a standalone agent that reads a turn
queue and writes a heartbeat, and a client the node never connects to. This note settles how it runs:
the road it takes to the node, its unit, how it behaves when AI is off, and how its build reaches the
box.

| Topic | Rule |
| --- | --- |
| Exchange protocol | The same HTTP and standard MCP every agent host uses. No QUIC between the assistant and the node; off site, every road already rides the site link's QUIC tunnel (owner question 1). |
| Placement | The assistant runs on the node box only. Each role's model endpoint may be anywhere the site chooses (question 2). |
| Road | A Unix socket, `/run/kelva-agent/agent.sock`, made by systemd, with origin site network and road `local-agent`. Every agent credential the assistant holds is bound to that road (question 3). |
| Unit | `kelva-assistant.service`: its own user, binds no address, a fifth of the node's CPU share, a memory ceiling, killed before the node, fenced off the field side by an allow-list. |
| Secrets | systemd encrypted credentials, sealed to the TPM where the box has one. |
| On and off | The node alone decides whether AI is on and refuses accordingly. The assistant parks: no model call, a heartbeat that says why. |
| Install and update | A second signed release file per version, installed by the updater beside the node build only on a box that opted in. A node update never waits on the assistant (question 4). |

## Decisions this note respects

| Decision | Where |
| --- | --- |
| AI is a client, never in the loop; every AI feature has a manual twin; AI is off by default per site, role and capability | [ai-optional-control.md](ai-optional-control.md) |
| The node holds no code that calls a model; the assistant is its own package at the node's version; with no provider configured it is off | [api-agent-interface.md](api-agent-interface.md), AIO-161 |
| `/mcp` on `rmcp`, stateless Streamable HTTP; not mounted with AI off; an agent credential is a renewal secret exchanged at the token endpoint by the client credentials grant | AIO-18, [agent-experience.md](agent-experience.md) |
| The assistant's own principal reads the turn queue and writes its heartbeat, nothing else; it acts for a person only with per-turn Front desk tokens; each other role is its own agent principal; the node never connects to the assistant | [agent-experience.md](agent-experience.md), question 3 |
| An agent is never local, whatever road it takes | AIO-18, [remote-administration.md](remote-administration.md) |
| The assistant's secrets sit outside the node's key store, readable only by its own service, encrypted at rest | [threat-model.md](threat-model.md), F8 |
| Off site, every road rides one QUIC tunnel to a blind relay | [site-link.md](site-link.md) |
| One updater outside the node installs signed builds side by side, switches and returns them, and writes unit drop-ins the node cannot | [node-updater.md](node-updater.md) |
| The edge class floor is 8 GB of memory, and the node's own peak is 1.75 GB | [performance-budget.md](performance-budget.md) |

## No QUIC between the assistant and the node

Decided by the owner on 2026-12-20 (question 1). QUIC pays for loss, head-of-line blocking, roaming
clients and handshakes on long paths. The assistant's traffic meets none of those on the box or the
site network, and the path that meets them is already QUIC.

A turn is a handful of MCP calls, each capped at about 24 kB of text or 64 kB of structured output
(agent experience, rule 15), at the pace people ask. A model answer takes seconds; a call over a Unix
socket takes well under a millisecond. The transport moves a turn's time by less than a thousandth.

| Path | What QUIC would add | What it would cost |
| --- | --- | --- |
| The same box | Nothing | A UDP listener and a second HTTP stack for one local client |
| Another box on the site network | Little: LAN loss is rare and TCP recovers it | A UDP 443 listener on the management interface, a new row in the exposure statement and a firewall ask |
| Off site | Recovery from loss, NAT rebinding and roaming | Already paid: the site link's outer tunnel is QUIC, with QUIC packets over one WebSocket where UDP is blocked |

- **Same protocol, different carrier.** The agent socket below carries the same HTTP requests and the
  same Streamable HTTP MCP as the HTTPS listener; only the carrier changes. A new protocol would be a
  different matter: the MCP specification defines two transports, stdio and Streamable HTTP, and MCP
  over QUIC exists only as individual IETF drafts that no working group has adopted (the current one is
  [draft-jennings-agentproto-mcp-over-moqt-01](https://datatracker.ietf.org/doc/draft-jennings-agentproto-mcp-over-moqt/),
  2026-11-01). Taking one would give the assistant operations and framing outside the HTTP door,
  which is the reference.
- **No HTTP/3 on the HTTPS listener.** The Rust HTTP/3 crate, `h3` 0.0.9 of 2026-12-10, still calls
  itself very experimental and is not part of `hyper`, on which `axum` and `rmcp` serve
  ([hyperium/h3](https://github.com/hyperium/h3)).
- **When to look again.** If `hyper` ships HTTP/3 as stable and phones on roaming Wi-Fi show measured
  stalls in the workspace, HTTP/3 on the management listener is a workspace question with its own
  exposure review. It is not an assistant question.

## Placement: the node box only

Decided by the owner on 2026-12-20 (question 2). The assistant runs on the node box; the model runs
where the site points each role's endpoint.

| Piece | Where | Road |
| --- | --- | --- |
| Node | The node box | Serves the agent socket and the HTTPS listener |
| Assistant | The node box only | The agent socket: origin site network, road `local-agent` |
| Model | A provider, or a site box running an OpenAI-compatible server | HTTPS out from the assistant, never from the node |
| Outside agent hosts | Anywhere | `/mcp` on the HTTPS listener on site; the site link off site, under the remote flag |

- The assistant is light: an HTTP client, the queue reader and the role loops, about 100 to 200 MB.
  The model is the heavy part, and the OpenAI-compatible endpoint already lets a site run it on a GPU
  box of its own.
- One placement gives one road, one sandbox and one install path to test. An assistant elsewhere would
  need TLS trust in the node's own authority, renewal secrets travelling as bearers over the LAN, and
  an install story on hardware Kelva does not supervise, and it would save nothing.
- **Which endpoints are refused.** The assistant checks each role's endpoint against the box's own
  addresses and the field ranges, which the node hands it in each heartbeat answer (the assistant
  reads no interface list itself). It refuses an endpoint inside a field range on every class; an
  endpoint on one of the box's own addresses on the edge class, where a local model would starve the
  node; and plain HTTP to any address off the site network. Plain HTTP to a site-network address, as
  many local model servers offer, is refused unless the AI and agents setting "Allow plain HTTP to
  model endpoints on the site network" is on; it is off by default and shown on the security posture
  view while on. On the industrial PC and server classes an endpoint on the box is accepted with a
  warning on the posture view, which then shows the model's resident memory beside the node's.

## The agent socket

Decided by the owner on 2026-12-20 (question 3). It follows the console socket of the
[lifecycle note](node-lifecycle-security.md), as a second local socket.

**Who ships what.** The node package ships the `kelva-agent` group (in its `sysusers.d` file, empty),
the socket unit and the `tmpfiles.d` entry, so the node and its socket behave the same on every box.
The `kelva-assistant` package adds the `kelva-assistant` user and makes it the group's only member.

- **Its own directory.** `/run/kelva/` is `kelva:kelva-admin 0750`, which the assistant cannot search.
  A `tmpfiles.d` entry makes `/run/kelva-agent/` at boot, owner `kelva`, group `kelva-agent`, mode
  `0750`, and the socket is `/run/kelva-agent/agent.sock`, owner `kelva`, group `kelva-agent`, mode
  `0660`.
- **No socket activation.** `kelva-node-agent.socket` carries `Service=kelva-node.service`, so its
  descriptor goes to the node (without it systemd looks for a `kelva-node-agent.service` and refuses
  the socket), `PartOf=kelva-node.service` and `RemoveOnStop=yes`, and the node unit names it in
  `Sockets=`, `Wants=` and `After=`. A test checks that a started node holds the `agent` descriptor, since a
  node without it runs normally and the failure would be silent. Starting the node starts the
  socket; stopping the node, by a person or the updater, stops the socket and removes the file, so the
  assistant's reconnect loop can never start a stopped node. A test stops the node, connects in a loop
  for two minutes and checks that the node stays stopped. The unit also carries
  `ConditionPathExists=!/var/lib/kelva/updater-out/hold`.
- **Named descriptors.** Both socket units set `FileDescriptorName=` (`console`, `agent`), and the node
  takes each descriptor by name, so the two cannot be swapped. A node started with no `agent`
  descriptor runs normally and serves no agent road.
- **Peer check.** The node reads the peer's user with `SO_PEERCRED` and looks up the `kelva-assistant`
  user id at each accept; any other user is refused before a byte of HTTP is read, and if the user
  does not exist every connection is refused.
- **What it serves**, and nothing else of the API: the token endpoint (client credentials grant,
  `local-agent` credentials only), `/mcp`, the event stream (`GET /api/v0/stream`, which the standalone
  roles wake on), and the assistant's two queue operations, read the turn queue and write the
  heartbeat. Behind it `/mcp` and the stream are mounted only with AI on; the token endpoint and the
  queue operations answer with AI off so the assistant can report that it is parked.
- **Origin and road.** Origin "site network", road `local-agent` ([remote-administration.md](remote-administration.md),
  "Origins"). Only agent principals arrive there, and an agent is never local, so no local-only act
  opens to it.
- **Road-bound credentials.** Every agent credential the assistant package holds is issued with road
  `local-agent` and cannot be widened: the assistant's own renewal secret, each role's renewal
  secret, the access tokens they are exchanged for, and every Front desk token the queue hands over.
  The node refuses them on the HTTPS listener and on the site link. A credential taken from the
  assistant's memory or disk works only on this socket, from this user.
- No TLS on the socket: the kernel proves the peer, so there is no certificate to trust, renew or
  re-issue when an address changes.

## The unit

`kelva-assistant.service` is a client only, and the node wins every contest for the box.

| Setting | Value | Why |
| --- | --- | --- |
| User | `kelva-assistant`, its own system user, member of `kelva-agent` only | It cannot read the node's store, keys or snapshots |
| Type | `Type=notify`, `WatchdogSec=30s` | A hung runner restarts without involving the node |
| Restart | On failure, after 5 s doubling to 5 minutes, no start limit | The node unit's shape |
| Order | `After=kelva-node.service`; no `Requires=` and no `BindsTo=` | A node restart does not restart the assistant; it reconnects. No node unit names the assistant |
| Hold and binary | `ConditionPathExists=!/var/lib/kelva/updater-out/hold` and `ConditionPathExists=` the assistant binary in `builds/current/assistant/` | Never started mid-swap, and never retried in a loop when the current build has no assistant |
| CPU and IO | `CPUWeight=20` against the node's 100; `IOWeight=20`, best effort | Under CPU contention the node gets five times the share. IO weights need the iocost controller or BFQ, which default Debian on eMMC and NVMe does not enable |
| Memory | `MemoryHigh` and `MemoryMax`, box settings (below), 384 MiB and 512 MiB by default | Where the limit is in force ([node-lifecycle-security.md](node-lifecycle-security.md), “The service unit”), a leak ends the assistant, not the node |
| Kill order | `OOMScoreAdjust=500` | The kernel picks the assistant before the node |
| Binding | `SocketBindDeny=any` | It binds no address. A socket bound implicitly is not covered: the host firewall profile, generated from the exposure statement and on by default (threat model F3), gains a rule that drops inbound traffic to the unit's cgroup as a second layer, and the bench checks both. The unit joins the `systemd-analyze security` list of threat model S12 |
| Address families | Unix and IP only | It reads no interface list; the node hands it addresses |
| Field fence | `RestrictNetworkInterfaces=` as an allow-list: `lo` and the management-role interfaces | An interface added later (a USB adapter, a VLAN, a rename) is closed until listed |
| Field addresses | `IPAddressDeny=` the field ranges and the box's own field addresses; `IPAddressAllow=` the configured DNS resolvers and any named proxy, which win over the deny | Covers a "both" interface, where one subnet holds field devices, and the node's own BACnet/IP port reached over `lo`, while the site's resolver and proxy on that subnet stay reachable |
| Devices | `PrivateDevices=yes` | No serial port, so no MS/TP trunk |
| Files | Read-only system; writes only to `/var/lib/kelva-assistant/` | Run records and its queue cursor |

- **Who writes the drop-in.** The fence, the address deny list and the memory figures change with the
  node's interface roles and box settings, which the node cannot write into a unit. The updater's
  `limits` act writes them, as it does the node unit's figures: the node records the wanted values and
  asks, and the updater checks each against its bounds and grammar (interface names, address ranges,
  whole numbers; the request fields are below) and writes the assistant unit's drop-in. The posture view flags a drop-in that
  disagrees with the current roles.
- **Secrets.** Every renewal secret and each role's model key is a systemd encrypted credential
  (`LoadCredentialEncrypted=`), sealed to the TPM where the box has one, else to the host key, and
  decrypted by systemd into the unit's private credentials directory at start. They are never in an
  environment variable, a settings file or a support bundle. An administrator sets or rotates them at
  the console with `kelva assistant credentials`, run as root. This is the form threat-model F8 asks
  for.
- **Run records** live in `/var/lib/kelva-assistant/runs/`: model, quantization, provider, prompt
  digest, tool calls, tokens, and the run id the node's audit record cites. They are capped by two box
  settings, 256 MB and 30 days by default, which the assistant learns from each heartbeat answer. The
  support bundle takes their counts and digests, never prompts or replies.

### The assistant's settings

Each is one row of the settings register. The four box settings sit in Supervision and resources, whose Change settings right is Administer node; the site setting sits in AI and agents. The memory figures are written into the unit by the updater's `limits` act, with these request fields beside the node's four:

| Request field | Grammar and bounds |
| --- | --- |
| `assistant_memory_high_mib`, `assistant_memory_max_mib` | Whole numbers within the bounds below, high below max |
| `assistant_interfaces` | At most 16 interface names, each matching `^[a-zA-Z0-9_.:-]{1,15}$`; `lo` is always added |
| `assistant_deny` | At most 64 CIDR ranges, IPv4 or IPv6 |
| `assistant_allow` | At most 8 single addresses (resolvers and a proxy) |

| Setting | Default | Bounds | Safer | Group |
| --- | --- | --- | --- | --- |
| Assistant memory high | 384 MiB | 128 MiB to below memory max | Lower | Supervision and resources (box) |
| Assistant memory max | 512 MiB | 192 MiB to 512 MiB on the edge class, to 2,048 MiB on the industrial PC and 6,144 MiB on the server class; above memory high | Lower | Supervision and resources (box) |
| Run record space | 256 MiB | 16 to 4,096 MiB | Lower | Supervision and resources (box) |
| Run record age | 30 days | 1 to 365 days | Lower | Supervision and resources (box) |
| Allow plain HTTP to model endpoints on the site network | Off | Off, on | Off | AI and agents (site) |

## On, off, parked and absent

The node alone decides whether AI is on and refuses accordingly; the assistant obeys. The node cannot
start or stop the assistant: it runs as `kelva`, holds no unit rights, and never connects out. So "off"
at runtime means the node refuses and the assistant parks.

| State (the node's health point) | Cause | What the node does | What the assistant does | What people see |
| --- | --- | --- | --- | --- |
| Not installed | The box never opted in | Nothing | Nothing exists | No panel; the posture view says no assistant is installed |
| Absent | No heartbeat yet, or none for 45 s | Marks it stale | Its unit is down or restarting | No panel, or "assistant not responding" with the manual link (P3) |
| Parked: unconfigured | No role has an endpoint | Accepts heartbeats | Reads no turn; no model call | No panel; the AI and agents page says what to set |
| Parked: AI off | AI off for the site | `/mcp` and the stream unmounted; queue reads answer `ai_off`; no Front desk token made | Heartbeats every 60 s; no model call | No panel |
| Parked: stopped | Stop agents tripped | Answers an open long poll at once with `stopped`; refuses every role; no Front desk token made | Cancels model calls in flight and its queue; heartbeats every 60 s | The panel says Stop agents is tripped and by whom |
| Parked: credential | A renewal secret is revoked, expired or refused | Derives the state from refused token exchanges on the socket (it can accept no heartbeat) | Retries every 5 minutes; records locally | The posture view says which credential is refused |
| Parked: version | The assistant's version is not the node's | Refuses its queue reads and token exchanges with `version` | Heartbeats; reads no turn | The posture view names both versions |
| Ready | None of the above | Serves the queue | Long-polls the queue, at most 30 s a read; heartbeats every 15 s | The panel, for people whose role has the assistant |
| Degraded | A role's endpoint fails or is slow | Shows each role's status | Uses the role's qualified fallback; reports each role's provider status | The panel says which role is unavailable and links its manual page |

- **The heartbeat** carries the assistant's version, state and reason, each role's provider status
  and endpoint host, and its queue depth. The endpoint hosts feed the exposure statement's model
  provider row. The answer carries the box's own addresses, the field ranges, the resolvers and proxy allowed through them, and the run record caps.
  Heartbeats are 15 s apart and stale after 45 s, the site link's keepalive and idle figures. The node
  keeps the last one in memory and writes the health point only when the state changes, so heartbeats
  never wear the store.
- **Never in the node's own health.** The assistant's state never enters `health.json`, the updater's
  health window, the return decision or restricted start. A node with a broken assistant is a healthy
  node.
- **People who rely on it.** Where a watching agent is set, the Now page says when it last looked, and after
  30 minutes without it, unless a person stopped it, the node tells those who let the assistant interrupt
  them ([assistant-and-operator.md](assistant-and-operator.md)).
- **A turn nobody answers.** If no assistant reads a turn within 60 s, the node marks it "assistant
  did not answer" and the panel shows the manual link. A turn ends after 5 minutes at most, and its
  Front desk token is refused from then on, which shortens the token's life from the hour of the agent
  experience note to the turn's. The node keeps the token's hash in the store, so a node restart does
  not end an open turn early.
- **Turning AI on** is the setting change the AI and agents group already defines. It installs nothing;
  where no assistant is installed, the page says how to install one at the box.
- **A node restart.** The assistant sees its socket fail, backs off from 1 s to 60 s with jitter, and
  resumes from its queue cursor.

## Install and update at the node's version

Decided by the owner on 2026-12-20 (question 4). Node builds reach the box through the updater, not the
package manager, so an assistant updated by the package manager would drift from the node it serves.

- **Opting in is installing a package.** The `kelva-assistant` package holds only what changes rarely:
  the assistant unit, the `sysusers.d` entry for the `kelva-assistant` user and its membership of
  `kelva-agent`, the root-owned marker `/usr/lib/kelva/assistant.enabled` (mode 0644, readable by the
  node; under `/usr/lib`, not `/etc`, because a file under `/etc` is a conffile kept on a plain remove), and the seed assistant release of its version. Installing it needs root at the box. A box that
  never opted in holds nothing that can call a model; with the package installed and AI off, the
  assistant is parked and makes no model call.
- **Two release files per version.** The release workflow signs `kelva-<version>`, the node as today,
  and `kelva-assistant-<version>`, each with its own manifest and the same Sigstore identity. The node
  fetches the second only when the marker exists. An offline update file for a box with the marker
  carries both.
- **The inbox and the request.** The assistant release sits in the inbox at the fixed name
  `assistant-release`, beside `release`. The `stage` act stages both when both are present. A new act,
  `stage-assistant`, stages an assistant release whose version equals the running build's into
  `builds/<current>/assistant/`; the rule that a staged release be newer than the running build does
  not apply to it, equality does. That act is the first install: after the package is installed, the
  node sees the marker, fetches (or takes from the person, offline) the assistant release of its own
  version, and asks for `stage-assistant`. The package's seed is used only when its version is the
  running build's.

| Updater act | With the marker | Without it |
| --- | --- | --- |
| Stage | Both files checked as the updater note says; the assistant unpacked into `builds/<version>/assistant/` | The node only; an `assistant-release` file is refused |
| Stage-assistant | The assistant release of the running version, into `builds/<current>/assistant/`, then the assistant unit is started | Refused |
| Preflight | The node's check; then the assistant's check mode, as `kelva-assistant`, in a transient unit with the assistant's sandbox, with no credentials and no network | The node only |
| Switch | Stops both, moves `current`, starts both. A missing or failed assistant build never blocks the switch: the node switches, the assistant stays stopped, and the node, reading the updater's result rather than a missing heartbeat, shows the assistant parked with reason `version` instead of absent | The node only |
| Return and rollback | Both move together, because the assistant lives inside the build directory; the assistant unit is restarted | The node only |
| Restore | The store goes back to the backup: open turns end (their token hashes are not in a backup); a renewal secret rotated since the backup is refused, the assistant parks with reason `credential`, and an administrator issues a new one | Nothing more |
| Package removed | The package's `postrm` deletes its run records and credentials on remove, not only on purge; the marker goes with the package's files; the node, seeing it gone, disables the assistant's agent principal and every role principal (an audited system act); the next updater act deletes `assistant/` from every kept build | Nothing |
| Limits | The node unit's figures, and the assistant unit's memory figures, field fence and address deny list | The node unit's figures |

- **Versions match exactly.** The node accepts a heartbeat, a queue read or a token exchange only from
  an assistant of its own version. A hand-copied binary, or an assistant left behind by a switch,
  parks with reason `version`.
- **Before the package and the updater.** The assistant ships in v0.11 Agents, while its Debian package
  (AIO-263) and the updater's installs (AIO-546) are v0.12; the package of v0.5.2 holds only the node and the tool. In v0.11 the assistant, its unit, the
  socket unit, the `sysusers.d` and `tmpfiles.d` entries and `kelva assistant credentials` ship in the
  plain archive and are installed by hand as the lifecycle note describes for that form; the version
  check above holds the assistant to the node's version. The updater acts above arrive with AIO-546.
  The build issue for the unit, the socket and the encrypted credentials is cut with v0.11 Agents.
- **The performance budget** gains one row: the assistant's resident memory, measured when the
  assistant is built, against its ceiling. On the edge class it takes the room Linux and its page cache
  have from 7 GB to 6.5 GB; its run records count in the disk and daily write rows.

## What this changes in other notes

| Note | Change |
| --- | --- |
| [node-lifecycle-security.md](node-lifecycle-security.md) | The agent socket joins the listener table and the exposure statement as a second local socket; the `kelva-agent` group, `/run/kelva-agent/`, the assistant package and its marker join the file layout; the AI-off exposure wording |
| [node-updater.md](node-updater.md) | The assistant release file, `stage-assistant`, the marker, the acts above, and the `limits` act writing the assistant unit's drop-in |
| [remote-administration.md](remote-administration.md) | The `local-agent` road in the origin table |
| [agent-experience.md](agent-experience.md) | The agent socket and road-bound credentials; the AI-off wording; the 5-minute turn limit on Front desk tokens |
| [api-agent-interface.md](api-agent-interface.md) | The same, in its decision text |
| [settings-and-rights.md](settings-and-rights.md) | The assistant's five settings |
| [threat-model.md](threat-model.md) | G3 and F8: every credential the assistant holds is road-bound and kept as an encrypted credential |
| [performance-budget.md](performance-budget.md) | The assistant's memory row and the Linux headroom |

## Owner questions

| # | Question | Recommendation | Answer |
| --- | --- | --- | --- |
| 1 | Use QUIC between the assistant and the node? | No: HTTPS on site, the site link off site | Decided 2026-12-20, as recommended |
| 2 | Where does the assistant run? | The node box only; the model anywhere | Decided 2026-12-20, as recommended |
| 3 | How does it reach the node on the box? | A systemd-made Unix socket with road-bound tokens | Decided 2026-12-20, as recommended |
| 4 | How does its build arrive and update? | Through the updater beside the node build, opted in by the `kelva-assistant` package | Decided 2026-12-20, as recommended |
| 5 | With the package installed and AI off, may the assistant stay installed, parked? (from the build lead's review) | Yes: parked counts as off; a box that never opted in holds nothing that can call a model | Decided 2026-12-20, as recommended |

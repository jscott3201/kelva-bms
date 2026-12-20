# Design note: how the assistant runs beside the node (AIO-779)

Status: accepted by the owner on 2026-12-20, with all four owner questions answered as recommended. Design only: nothing here
is built or measured, and every timing and size is a starting value for the bench and the performance
budget to confirm. It builds on the [agent experience note](agent-experience.md) (AIO-569), the
[API and agent interface note](api-agent-interface.md) (AIO-18), the [site link note](site-link.md)
(AIO-51) and the [node updater note](node-updater.md) (AIO-546), and reopens none of them.

## Summary

The assistant is the optional process that holds the model provider interface and answers people in
the workspace as their sponsored agents. The accepted notes settle what it is: its own package at the
node's version, a standalone agent that reads a turn queue and writes a heartbeat, and a client the
node never connects to. This note settles how it runs: the road it takes to the node, its unit, how it
behaves when AI is off, and how its build reaches the box.

| Topic | Rule |
| --- | --- |
| Exchange protocol | HTTP and standard MCP. No QUIC between the assistant and the node; off site, every road already rides the site link's QUIC tunnel (owner question 1). |
| Placement | The assistant runs on the node box only. The model endpoint may be anywhere the site chooses (question 2). |
| Road | A Unix socket, `/run/kelva/agent.sock`, made by systemd. The assistant's renewal secret and every Front desk token are bound to that road (question 3). |
| Unit | `kelva-assistant.service`: its own user, no listener, a fifth of the node's CPU share, a memory ceiling, killed before the node. |
| Secrets | systemd encrypted credentials, sealed to the TPM where the box has one. |
| On and off | The node alone decides whether AI is on. The assistant parks: no model call, a heartbeat that says why. |
| Install and update | A second signed release file per version, installed by the updater beside the node build only on a box that opted in; both switch and return together (question 4). |

## Decisions this note respects

| Decision | Where |
| --- | --- |
| AI is a client, never in the loop; every AI feature has a manual twin; AI is off by default per site, role and capability | [ai-optional-control.md](ai-optional-control.md) |
| The node holds no code that calls a model; the assistant is its own package at the node's version; with no provider configured it is off; with AI off nothing that can call a model is installed | [api-agent-interface.md](api-agent-interface.md), AIO-161 |
| `/mcp` on `rmcp`, stateless Streamable HTTP; not mounted with AI off | AIO-18, [agent-experience.md](agent-experience.md) |
| The assistant's own principal reads the turn queue and writes its heartbeat, nothing else; it acts only with per-turn Front desk tokens; the node never connects to it | [agent-experience.md](agent-experience.md), question 3 |
| The assistant's secrets sit outside the node's key store, readable only by its own service, encrypted at rest | [threat-model.md](threat-model.md), F8 |
| Off site, every road rides one QUIC tunnel to a blind relay | [site-link.md](site-link.md) |
| One updater outside the node installs signed builds side by side and switches and returns them | [node-updater.md](node-updater.md) |
| The edge class floor is 4 GB of memory, and the node's own peak is 1.5 GB | [performance-budget.md](performance-budget.md) |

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

- **No private QUIC door.** The MCP specification defines two transports, stdio and Streamable HTTP.
  MCP over QUIC exists only as individual IETF drafts that no working group has adopted
  ([draft-jennings-mcp-over-moqt](https://datatracker.ietf.org/doc/draft-jennings-mcp-over-moqt/)). A
  door only Kelva's assistant could use would break two accepted rules: the HTTP door is the reference,
  and the assistant connects the way any agent host does.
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
  need TLS trust in the node's own authority, a renewal secret travelling as a bearer over the LAN, and
  an install story on hardware Kelva does not supervise, and it would save nothing.
- **A model on the node box.** On the edge class a local model would starve the node. The assistant
  refuses a role endpoint on one of the box's own addresses on the edge class, and on the industrial PC
  and server classes accepts it with a warning on the security posture view, which then shows the
  model's resident memory beside the node's.

## The agent socket

Decided by the owner on 2026-12-20 (question 3). It follows the console socket of the
[lifecycle note](node-lifecycle-security.md).

- A socket unit, `kelva-node-agent.socket`, listens on `/run/kelva/agent.sock` and hands the open
  socket to `kelva-node.service`, owner `kelva`, group `kelva-agent`, mode `0660`. The package's
  `sysusers.d` entry makes the group, whose only member is the `kelva-assistant` user. The node never
  creates the file. The unit carries `ConditionPathExists=!/run/kelva-updater/hold` like the others.
- The node reads the peer's user with `SO_PEERCRED` and accepts only `kelva-assistant`; any other
  process is refused before a byte of HTTP is read.
- It serves `/mcp` and the assistant's two queue operations, read the turn queue and write the
  heartbeat, and nothing else of the API. Behind it `/mcp` is mounted only with AI on; the queue
  operations answer with AI off so the assistant can report that it is parked.
- Origin is "site network", as the agent experience note says of the assistant, and the road is
  `local-agent`. An agent is never "on site", so no local-only act opens to it.
- **Road-bound tokens.** The assistant's renewal secret, the access tokens it is exchanged for, and
  every Front desk token the queue hands over are marked `local-agent`. The node refuses them on the
  HTTPS listener and on the site link. A token taken from the assistant's memory or disk works only on
  this socket, from this user. The credential for the assistant's own agent is issued with that road
  and cannot be widened.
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
| Hold | `ConditionPathExists=!/run/kelva-updater/hold` | Never started mid-swap |
| CPU and IO | `CPUWeight=20`, `IOWeight=20`, against the node's 100 | Under contention the node gets five times the share |
| Memory | `MemoryHigh=384M`, `MemoryMax=512M`, box settings | A leak ends the assistant, not the node |
| Kill order | `OOMScoreAdjust=500` | The kernel picks the assistant before the node |
| Network | `SocketBindDeny=any`; address families Unix and IP only | It can never open a listener |
| Field side | `RestrictNetworkInterfaces=` excluding every field interface, in a drop-in written from the node's interface roles | It can never reach a field network; the posture view flags a drop-in that disagrees with the roles |
| Files | Read-only system; writes only to `/var/lib/kelva-assistant/` | Run records and its queue cursor |

- **Secrets.** The renewal secret and each role's model key are systemd encrypted credentials
  (`LoadCredentialEncrypted=`), sealed to the TPM where the box has one, else to the host key, and
  decrypted by systemd into the unit's private credentials directory at start. They are never in an
  environment variable, a settings file or a support bundle. An administrator sets or rotates them at
  the console with `kelva assistant credentials`, run as root. This is the form threat-model F8 asks
  for.
- **Run records** live in `/var/lib/kelva-assistant/runs/`: model, quantization, provider, prompt
  digest, tool calls, tokens, and the run id the node's audit record cites. They are capped at 256 MB
  and 30 days, both box settings. The support bundle takes their counts and digests, never prompts or
  replies.

## On, off, parked and absent

The node alone decides whether AI is on; the assistant asks and obeys. The node cannot start or stop the
assistant: it runs as `kelva`, holds no unit rights, and never connects out. So "off" at runtime means
the node refuses and the assistant parks.

| State (the node's health point) | Cause | What the assistant does | What people see |
| --- | --- | --- | --- |
| Not installed | The box never opted in | Nothing exists | No panel; the posture view says no assistant is installed |
| Absent | No heartbeat yet, or none for 45 s | Its unit is down or restarting | No panel, or "assistant not responding" with the manual link (P3) |
| Parked: unconfigured | No role has an endpoint | Heartbeats; reads no turn; no model call | No panel; the AI and agents page says what to set |
| Parked: AI off | AI off for the site | Heartbeats every 60 s; the queue read answers `ai_off`; no model call | No panel; `/mcp` is not mounted |
| Parked: stopped | Stop agents tripped | Cancels model calls in flight and its queue, then heartbeats every 60 s | The panel says Stop agents is tripped and by whom |
| Parked: credential | The renewal secret is revoked, expired or refused | Retries every 5 minutes; records locally | The posture view says the assistant's credential is refused |
| Parked: version | The assistant's version is not the node's | Heartbeats; reads no turn | The posture view names both versions |
| Ready | None of the above | Long-polls the queue, at most 30 s a read; heartbeats every 15 s | The panel, for people whose role has the assistant |
| Degraded | A role's endpoint fails or is slow | Uses the role's qualified fallback; reports each role's provider status | The panel says which role is unavailable and links its manual page |

- **The heartbeat** carries the assistant's version, state and reason, each role's provider status
  and its queue depth. Heartbeats are 15 s apart and stale after 45 s, the site link's keepalive and
  idle figures. The node keeps the last one in memory and writes the health point only when the state
  changes, so heartbeats never wear the store.
- **A turn nobody answers.** If no assistant reads a turn within 60 s, the node marks it "assistant
  did not answer" and the panel shows the manual link. A turn still open after 5 minutes ends the same
  way, and its token is refused from then on.
- **Turning AI on** is the setting change the AI and agents group already defines. It installs nothing;
  where no assistant is installed, the page says how to install one at the box.
- **A node restart.** The assistant sees its socket fail, backs off from 1 s to 60 s with jitter, and
  resumes from its queue cursor. A turn whose token hash the restart lost ends as a 5-minute timeout
  does.

## Install and update at the node's version

Decided by the owner on 2026-12-20 (question 4). Node builds reach the box through the updater, not the
package manager, so an assistant updated by the package manager would drift from the node it serves.

- **Opting in is installing a package.** The `kelva-assistant` Debian package holds only what changes
  rarely: the unit, the `sysusers.d` entry for the `kelva-assistant` user and its membership of
  `kelva-agent`, the root-owned marker `/etc/kelva/assistant.enabled`, and the seed assistant release
  of its version. Installing it needs root at the box. A box without it holds no assistant binary and
  nothing that can call a model.
- **Two release files per version.** The release workflow signs `kelva-<version>`, the node as today,
  and `kelva-assistant-<version>`, each with its own manifest and the same Sigstore identity. The node
  fetches the second only when the marker exists.

| Updater act | With the marker | Without it |
| --- | --- | --- |
| Stage | Both files checked as the updater note says; the assistant unpacked into `builds/<version>/assistant/` | The node only; an assistant release file in the inbox is refused |
| Preflight | The node's check, then the assistant's check mode on the new build | The node only |
| Switch | Stops both, moves `current`, starts both; refused while the assistant build is missing or failed its check | The node only |
| Return and rollback | Both move together, because the assistant lives inside the build directory | The node only |
| Package removed | The marker goes; the next updater act deletes `assistant/` from every kept build | Nothing |

- **Versions match exactly.** The node accepts a heartbeat only from an assistant of its own version.
  Because both switch together they cannot disagree; a hand-copied binary parks with reason `version`.
- **The performance budget** gains one row: the assistant's resident memory, measured when the
  assistant is built, against the 512 MB ceiling.

## What this changes in other notes

| Note | Change |
| --- | --- |
| [node-lifecycle-security.md](node-lifecycle-security.md) | The agent socket joins the listener table and the exposure statement; the assistant package and its marker join the file layout |
| [node-updater.md](node-updater.md) | The assistant release file, the marker and the acts above |
| [agent-experience.md](agent-experience.md) | The assistant beside the node reaches it on the agent socket, with road-bound tokens |
| [threat-model.md](threat-model.md) | G3 and F8: the assistant's secrets are road-bound and kept as encrypted credentials |
| [performance-budget.md](performance-budget.md) | The assistant's memory row |

## Owner questions

| # | Question | Recommendation | Answer |
| --- | --- | --- | --- |
| 1 | Use QUIC between the assistant and the node? | No: HTTPS on site, the site link off site | Decided 2026-12-20, as recommended |
| 2 | Where does the assistant run? | The node box only; the model anywhere | Decided 2026-12-20, as recommended |
| 3 | How does it reach the node on the box? | A systemd-made Unix socket with road-bound tokens | Decided 2026-12-20, as recommended |
| 4 | How does its build arrive and update? | Through the updater beside the node build, opted in by the `kelva-assistant` package | Decided 2026-12-20, as recommended |

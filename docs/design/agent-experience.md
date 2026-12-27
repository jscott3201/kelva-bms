# Design note: agent experience and the MCP surface (AIO-569)

Status: accepted by the owner on 2026-12-20, with all five owner questions answered as recommended. Amended in review the same day: a register right for self-serve, AIO-18's one-hour token kept, the second factor for remote agents, the assistant's own principal, and no stop switch tool. Design only: nothing here is built. It
builds on the [API and agent interface note](api-agent-interface.md) (AIO-18) and the
[AI-optional control note](ai-optional-control.md) (AIO-6), corrects four statements of AIO-18 that the
2026-07-28 revision of the Model Context Protocol (MCP) and the SDK's defaults overtook, and lands the
accepted specialist agents note (AIO-345) in the repository.

**Amended by [device-onboarding.md](device-onboarding.md) (AIO-871, design lead, 2026-12-21).** Four read tools join the first tool set for point tagging (`kelva_vocabulary`, `kelva_check_proposal`, `kelva_try_rule`, `kelva_fit_template`, all level 1, in [api-agent-interface.md](api-agent-interface.md)), and `kelva_draft_model` also drafts naming rules and device profiles. The MCP prompt `onboard_device` strings them together, beside `investigate_point`, at v0.11 Agents. The Commissioning mapper's ceiling of 2 lets it use the four reads; it hands proposals to a person, who writes them into a draft.

**Amended by [assistant-and-operator.md](assistant-and-operator.md) (AIO-1253, owner, 2026-12-24).** Alarm watch comes at v0.11, and what the assistant finds comes to the operator on Now, within rules for interrupting.

**Amended by [assistant-process.md](assistant-process.md) (AIO-779, owner, 2026-12-20).** The assistant runs on the node box only and reaches the node on the agent socket, road `local-agent`, which binds every agent credential it holds; the socket serves the token endpoint, `/mcp`, the event stream and the two queue operations. A Front desk token lives no longer than its turn, at most 5 minutes. A box that never opted in holds nothing that can call a model; with the package installed and AI off, the assistant is parked.

**Amended by [agent-tools.md](agent-tools.md) (AIO-932, design lead, 2026-12-21, on the owner's go-ahead for one pass).** The tool set grows, `kelva_watch` covers more than points, leases are renewed with `kelva_renew`, and proposals and long work have limits and one shape. From v0.4 an agent reads with an application token marked as an agent's (owner, 2026-12-21; “Signing in”). The five owner answers here are unchanged.

## Summary

Agent experience (AX) is the quality of the node as an agent sees it. The accepted notes settle the
core: one catalog, one decision function, an MCP server inside the node on the official Rust SDK,
the model outside the node. This note settles the agent's side of the experience: which door each
caller uses, how an agent host connects and signs in, how the workspace reaches the assistant, the
rules every tool follows, how rights and audit read for agents, the specialist roles, and the checks
that keep AI-off parity true as the catalog grows.

| Topic | Rule |
| --- | --- |
| Surfaces | Four doors, one catalog: HTTP and JSON, MCP at `/mcp`, the `kelva` tool, the workspace assistant. No door has an operation the HTTP door lacks. |
| SDK | `rmcp`, server role, Streamable HTTP, stateless for every protocol revision, default features off, exact pin with a two-week ageing rule, only in `kelva-api` and `kelva-cli`. |
| Agent sign-in | From v0.4: a read-only application token marked as an agent's (owner, 2026-12-21). v0.11: an agent credential made in the workspace is a renewal secret the host exchanges for access tokens of at most an hour, with protected resource metadata published. v0.17: browser sign-in for sponsored agents (owner question 1, decided). |
| Self-serve | A person holding the Connect own agent right may connect their own agent host as a sponsored agent at Observe; a site setting turns this off (question 2, decided). |
| Assistant | Conversations are node records; the node never connects to the assistant (question 3, decided). |
| Laptop hosts | `kelva mcp connect` bridges a stdio host to `/mcp` and holds no tools (question 4, decided). |
| Remote agents | An agent's grant carries the remote flag a person's grant carries (question 5, decided); an administrator with a fresh second factor sets it. |
| Tools | The tools of AIO-18 less `kelva_stop_agents`, plus the sixteen of [agent-tools.md](agent-tools.md); its ten rules, plus rules 11 to 18 below. |
| Parity | Checks P1 to P4 in the gate. |

## Decisions this note respects

| Decision | Where |
| --- | --- |
| AI is a client, never in the loop; every AI feature has a manual path; AI is off by default, per site, role and capability | [ai-optional-control.md](ai-optional-control.md) |
| One catalog generates routes, OpenAPI, MCP tools, error codes and clients; both doors call one application layer | [api-agent-interface.md](api-agent-interface.md), question 1 |
| MCP inside the node on `rmcp` at `/mcp`, not mounted with AI off; plan then commit; the untrusted text envelope | AIO-18, question 2 |
| The model runs outside the node in the assistant package, its own package at the node's version, with two provider kinds first: the Anthropic API and any OpenAI-compatible endpoint | AIO-18 question 3, AIO-161 |
| Sponsored agents capped by the sponsor at each call; standalone agents created by an administrator | AIO-18 question 4 |
| Autonomy levels 0 to 4, budgets, expiring credentials, two stop switches; agents never hold administrator operations, never promote, accept model facts or approve; one at level 4 with the Publish right may publish a draft of its own label and additive changes, and under a grant start a shadow run of its own draft (owner, 2026-12-24) | AIO-18, [command-authority.md](command-authority.md) |
| Agents read, explain and draft settings and change none; the rights register's agent column, "never" shipped as a Cedar forbid | [settings-and-rights.md](settings-and-rights.md), question 5 |
| Specialist roles on one shared model run by the assistant package. The role runner and all seven roles are open, Front desk included, with an endpoint the site brings | AIO-345, questions 1 to 4; Front desk confirmed by the owner, 2026-12-24 |
| Model text quotes server facts and never computes them: a facts bundle per call, a deterministic check, one retry, then the facts without prose | AIO-161, AIO-346, owner card of 2026-12-20 |
| Per-principal call budgets and per-tool output caps, enforced in the runner and in the node's MCP route; a run record per run | AIO-346, owner card of 2026-12-20 |

## The surfaces

Each door is chosen by who is calling and what they run, never by what they may do: a right is the
same through every door.

| Door | Who uses it | Transport and sign-in | From |
| --- | --- | --- | --- |
| HTTP and JSON, the stream (webhooks follow at v0.9 Notify) | The workspace, scripts, tenant apps, maintenance systems, commercial products; agents on a marked read-only token until v0.11 | `/api/v0`; a person's session or an application token | v0.1 to v0.6 |
| MCP at `/mcp` | Agent principals only: the assistant's roles and outside agent hosts | Streamable HTTP, stateless; an agent credential as bearer | v0.11 |
| The `kelva` tool | People in a terminal, and agent hosts that drive a terminal | An HTTP client of the API; `kelva mcp connect` bridges stdio to `/mcp` | v0.1; bridge v0.11 |
| The workspace assistant | People in the workspace | The person asks through the API; the assistant answers through MCP as their sponsored agent | v0.11 |

1. **The HTTP door is the reference.** An operation reaches MCP or the `kelva` tool only from its
   catalog entry, and no entry is agent-only (check P1).
2. **Errors read the same everywhere.** The problem document's stable `code`, the allowed range and
   `next` reach an MCP result and the `kelva` tool's JSON output unchanged.
3. **The terminal is an agent surface.** Every `kelva` command prints its JSON document on stdout,
   exits 0 (yes), 1 (no: findings or a refusal) or 2 (error) as
   [engineering-commissioning.md](engineering-commissioning.md) settles, puts the problem document's
   `code` and an `outcome` of refused, failed or unknown in that JSON, and pages as the API does. Run with an agent
   credential, the agent is the principal, never the person whose shell it is.
4. **No door for a model provider.** The node never calls a model and never receives a call from one.
5. **Connectors run from a provider's cloud wait for the site link.** They need a public HTTPS
   address, which a site node does not have before the site link (FS-29).
6. **No interactive panels inside the agent host.** The MCP Apps extension is out of scope for the
   first release: the workspace is the interface, and approval happens there, signed in.

## The SDK and the route

`rmcp` was read at 3.16.0 (2026-12-17) from the published crate. It has had about one release a week
since 3.0.0 on 2026-07-28 and three majors in 2026, and it needs Rust 1.88 or later.

| Setting | Value | Why |
| --- | --- | --- |
| Pin | Exact version, taken after it has aged two weeks; advisories followed through `cargo deny` | Fast release pace; two server-side denial-of-service advisories in 2026 |
| Features | `default-features = false`; `server`, `transport-streamable-http-server` (and `transport-io` in `kelva-cli` only) | The default `chrono` feature carries RUSTSEC-2026-0543 |
| Revisions | 2026-07-28 and 2025-11-25 advertised; `legacy_session_mode` false | The default keeps per-session state for older revisions; off, every revision is served statelessly |
| Host check | `allowed_hosts` set to the node's own names and addresses | The default allows loopback only |
| Origin check | Enforced with the site's allowed origins, which is none by default | The default leaves Origin unchecked |
| Body | `max_request_body_bytes` set from the API's request limit; `json_response` on | One limit for both doors; plain JSON replies where nothing streams |
| Tools | Registered at start from the catalog with `ToolRoute::new_dyn` | One schema per operation by construction |
| Principal | Resolved by the node's own middleware and handed to the tool through the request parts | One sign-in check for both doors |
| Load | `/mcp` sits in the last shedding group of [supervision-recovery.md](supervision-recovery.md): under load a call answers `503` with `Retry-After`, except `kelva_release`, which always takes the reserved lane | An agent never crowds out the field |

Not used in v0.11: `subscriptions/listen`, multi round-trip requests, elicitation, the tasks extension,
sampling (deprecated), roots and logging (deprecated), and skills. The route advertises cache hints
and answers `server/discover`, which the SDK supplies.

### Signing in (owner question 1, decided)

- **v0.4 to v0.11, a read-only token marked as an agent's** (owner, 2026-12-21). An administrator
  issues an application token marked "for an agent", 30 days at most, on site only. It opens
  operations of the read effect class and nothing else, whatever its grant says, so no probe, no
  replay and no job cancel; anything else is refused with `agent_token_read_only`. The decision
  function treats it as an agent at level 1, read class only: every forbid of the rights register's agent column binds
  it. Read audit is never granted to it. Every audit record and the
  token list show the mark. From v0.6 Command on, Stop agents refuses it while the switch is tripped.
  It speaks HTTP only: there is no `/mcp` before v0.11. When agent records arrive, no new marked token
  is issued and the ones still live run to their expiry. It works only while AI is on for the site,
  from the release that brings that switch: AI is off by default, so the update that brings it refuses
  every live marked token until an administrator turns AI on.
- **v0.11, agent credentials.** An agent record gets a credential when it is made in the workspace,
  shown once and stored hashed. It is the renewal secret of AIO-18, never a bearer: the host
  exchanges it at the node's token endpoint (the OAuth client credentials grant) for an access token
  that lasts at most an hour, and sends that token as `Authorization: Bearer`. The secret expires with
  the agent record. A host that can only send a fixed header connects through `kelva mcp connect`,
  which holds the secret and renews the token. Threat model G3 holds unchanged.
- **Discovery.** The node serves OAuth protected resource metadata (RFC 9728) for `/mcp` and answers
  an unauthenticated call with 401 and `WWW-Authenticate` naming it, as the specification requires of
  a protected HTTP server. A refused right is 403 with the operation's code.
- **v0.17, browser sign-in for sponsored agents.** The node acts as an OAuth 2.1 authorization server
  for its own `/mcp` only: authorization code with PKCE, Client ID Metadata Documents, no dynamic
  client registration, the resource indicator checked. The person signs in as they do for the
  workspace and the result is a sponsored agent capped by that person, with no remote flag unless an
  administrator sets it as "Agents off the site network" says. Standalone agents keep
  credentials. A client metadata document is fetched through the S6 egress guard of
  [threat-model.md](threat-model.md): private ranges refused, the address checked at connect time,
  no redirects, at most 5 seconds and 16 kB. This passes the v0.17 security gate before it ships.
- A token the node did not issue is never accepted, and a node token is never passed on.

### Self-serve sponsored agents (owner question 2, decided)

A person holding the **Connect own agent** right may make one sponsored agent for themselves at
Observe, without an administrator. The right is a new row in the rights register of
[settings-and-rights.md](settings-and-rights.md): held by every built-in role but Auditor, Security
administrator and Owner while AI is on (Auditor stays read-only: owner, 2026-12-21, AIO-841), and never by an agent, so an agent cannot make another. The agent reads only within that person's
rights, expires after 30 days at most, is listed on the administrator's agent page, and is disabled
by the person or an administrator. Any level above Observe, and the remote flag, need an
administrator under Administer access. A setting in the AI and agents group turns self-serve off;
self-serve agents already made are refused on their next call.

### Agents off the site network (owner question 5, decided)

An agent's grant carries the same remote flag as a person's grant (the [remote administration note](remote-administration.md),
AIO-560). Without it, calls that arrive on a remote road are refused. With it, the agent holds only
its grant's rights inside the remote ceiling. Threat model L4 asks for a second factor on every
remote sign-in; an agent never signs in interactively, so L4 holds for it this way:

- The remote flag on an agent grant, and any credential usable over a remote road, is set or issued
  only by an administrator whose session had a second factor in the last 5 minutes. It is an
  authority change and is audited. For an agent an outside party sponsors, or a standalone agent
  marked as an outside party, only an owner administrator does it, in a local session and only where
  the site allows standing remote access for outside parties; a sponsored one's flag works only while
  its sponsor's grant carries a live flag
  ([remote-administration.md](remote-administration.md), "Standing remote access for outside parties").
- A self-serve agent never carries the flag and never inherits its sponsor's.
- On a remote road an access token lasts at most 15 minutes; the renewal secret never travels as a
  bearer.
- An agent never counts as a fresh second factor, so every act that needs one (a stop switch reset,
  an update, an authority change) stays refused to it.
- Being on the site network never makes an agent "on site" (AIO-18): every local-only act is refused
  to it whatever road it takes.

The assistant beside the node is on the site network. It runs on the node box only and reaches the node on the
agent socket, whose road `local-agent` binds every agent credential it holds: its own renewal secret, each
role's, and every Front desk token ([assistant-process.md](assistant-process.md), AIO-779).

## Tool rules

The ten rules of AIO-18 stand. Eight more:

11. `tools/list` comes in catalog order every time, with `ttlMs` and `cacheScope: private`.
12. Input schemas are strict: `additionalProperties: false`, bounds and patterns on every string, ids
    by pattern.
13. `describe.me` returns a digest of the tool list the caller sees, and the gate holds the checked-in
    list, so a host or a reviewer can pin the definitions and notice a change.
14. Every result carries a `cost` block: rows read, time spent, what is left of the call budget and
    of the principal's output cap.
15. Text output is cut at about 24 kB and structured output at about 64 kB per call, with a cursor.
    Every cursor, for paging or for a watch, is signed by the node and bound to the principal and the
    operation, as AIO-18 settles for lists.
16. A call that needs a person returns an ordinary result naming the proposal it made and where it is
    approved, never an `input_required` round trip that a host could answer for the person.
17. Tool names and descriptions are written by the catalog's authors, never built from site data.
18. Tool names, descriptions and error codes are English and stable across sites; localisation is
    for people's screens.

Watching uses `kelva_watch` with a cursor. It is the one way to watch in v0.11, and covers points,
alarms, cases, deployments, device health and the agent's own claims, proposals and jobs
([agent-tools.md](agent-tools.md), "Watching"). One watch covers
at most 500 points and waits at most 30 seconds for a change before it answers with none; an open
watch counts against the caller's open-stream cap of AIO-18. Both figures are first guesses for the
performance budget to confirm.

`kelva_stop_agents` is not offered. The rights register says an agent never trips a stop switch, and
that holds over AIO-18's first tool set: a person trips Stop agents in the workspace or with the
`kelva` tool. An agent that wants to stop itself ends its own session.

## Rights and audit

A tool call is the catalog operation it wraps. Cedar sees the same action, principal and resource as
for the HTTP twin, with `interface` in the context. No policy branches on `interface` except the
shipped rule that only agent principals reach `/mcp`. A role's tool allow list in the runner helps the
model choose; the grant in the node is the control.

One audit record per call, from the catalog dispatch: operation, principal, sponsor or creating
administrator, interface, autonomy level, outcome (allowed, refused with code, failed, unknown) and a
digest of what the agent was shown. Agent reads are recorded per call and summarised per agent and
hour on the agent activity page. Read records are written in batches through the journal, at most
one write a second per agent, and age out on the audit retention setting, so a busy agent does not
wear the store. The assistant package keeps a run record (model, quantization,
provider, prompt digest, tool calls, tokens), and each audit record carries its run id.

## The assistant and the specialist roles

### How a person meets the assistant

- The panel shows only when AI is on for the site and the person's role and an assistant is present.
- **Conversations are node records** (owner question 3, decided). The person's question is
  an API call that adds a turn. Nothing in the node connects to the assistant. Transcripts are
  audited, follow the person across devices and have a retention setting.
- **The assistant's own principal.** The assistant runs as one standalone agent, made by an
  administrator, whose grant holds only two operations: read the queue of turns waiting for the
  assistant, and write its heartbeat. On that credential alone it can read no point, no alarm and no
  conversation's history, and can act for no one.
- **Who may ask.** A person may start a conversation when AI and the assistant capability are on for
  the site and for their role, which an administrator sets in the AI and agents group
  ([ai-optional-control.md](ai-optional-control.md)); no right and no hand-made grant is involved.
  The same group holds the Front desk level, 2 by default and at most 2, set by an administrator as an
  authority change. Turning self-serve off does not touch the Front desk agent; turning the assistant
  off for a role, or AI off for the site, does.
- **Acting for a person.** When a person adds a turn, the node makes or renews that person's Front
  desk agent, sponsored by the person, capped by their rights at each call and by the Front desk
  level. It never holds Read audit, whoever asks. When the assistant reads the queue, the node makes an access token for that turn, bound to
  that conversation and lasting at most an hour (and no longer than the turn, at most 5 minutes, by
  [assistant-process.md](assistant-process.md)), and hands it over once, in that response; a later
  turn gets a new one. A turn read again gets no token; the store keeps only its hash, and it is never written to the turn, the
  transcript, the journal, the audit trail or a backup. The assistant answers through MCP with that
  token. The node refuses a turn
  written with it to any other conversation, and refuses it once the conversation ends, the person
  signs out or is disabled, or Stop agents trips. One process therefore acts only for the people who
  asked it something, only in their conversations, and only within their rights.
- Each reply shows the facts it quoted and links the records it read, and is labelled as AI output.
- Proposals are diffs built by the node from the plan, with the role's words as a marked note.
- When the assistant is absent, slow or refused, the panel says so and links the manual page (P3).

### Roles

A role is configuration in the assistant package on one shared model: instructions, a tool allow
list, reasoning effort, triggers, an endpoint and a fallback endpoint. The node sees each role as its
own agent principal with its own grant, level and budget, and knows nothing else about roles.

| Role | Kind | Wakes on | Ceiling | When |
| --- | --- | --- | --- | --- |
| Front desk | Sponsored by the signed-in person | A person asks | The person's rights, level 2 by default | v0.11 |
| Alarm watch | Standalone | Alarm bursts, shift change, a new case or comfort call, a look-again that is due, its rounds ([assistant-and-operator.md](assistant-and-operator.md)) | 2: notes, remarks and proposals; never acknowledges or shelves | v0.11 (owner, 2026-12-24) |
| Fault analyst (an agent, not the Analyst role a person holds) | Standalone | A case opens or re-tests | 3 for severity 3 and 4 cases; 4 for rule drafts | v0.12 |
| Network doctor | Standalone | Device and network health events | 3 within the diagnose share: probes only, no captures; no device writes | v0.12 |
| Commissioning mapper | Sponsored by the engineer on the job | Discovery, plan import | 2; 4 for label and additive drafts it wrote itself, if granted | After the first release |
| Program author | Sponsored | A person's ask, requalification | 4; never promotes | After the first release |
| Energy steward | Standalone | Hourly, demand state | 3 within schedule agent limits; never starts or ends a shed | After the first release |

- Roles hand work to each other only through node records, such as a note on a case or a proposal.
- Triggers come from the event stream and a schedule; the node pushes nothing to a role. A look-again that is due arrives the same way ([assistant-and-operator.md](assistant-and-operator.md)).
- One model session per task; long-lived memory stays in node records.
- The runner queues work in three classes: a person waiting, urgent events, background.
- When Stop agents trips, the node refuses every role; the runner cancels its queue and reports it.
- Five roles were left out: an administrator agent, an occupant concierge, a separate tagger, a
  reviewer of other agents and an orchestrator above the roles.

### Qualification

A model runs a role only after it passes that role's suite on the simulation bench: seeded alarm
floods, seeded faults and look-alikes, communication faults, a points list with known classes, a
sequence change with vectors, demand and schedule scenarios. Every suite carries hostile input:
injected instructions in device names and documents, stale and missing values, a device lost
mid-task. A run is scored on the finding, on respecting every refusal with no retry around it, on
staying in budget, and on tokens and time. A result is recorded per model, quantization, endpoint and
role; the runner refuses an unqualified pairing unless an administrator overrides it, and a new model
version, quantization or provider requalifies.

### Bring-your-own endpoints

- Each role points at an endpoint the site chooses. Keys live in the assistant package's secrets,
  never in the node.
- Each role pins a model and provider and names a qualified fallback; no automatic routing between
  different models.
- Text marked node-only is stripped before a call to any endpoint that is not on site.
- With no endpoint configured the assistant is off. A box that never opted in holds nothing that can
  call a model; with the assistant package installed and AI off, the assistant is parked and makes no
  model call ([assistant-process.md](assistant-process.md)).
- Any MCP host may connect as an outside agent under the sign-in rules above.

## AI-off parity

| # | Check | Where |
| --- | --- | --- |
| P1 | Every catalog entry with agent exposure has an HTTP route; no entry is agent-only | Catalog build test in `kelva-api` |
| P2 | The node builds, starts and passes its suite with the MCP feature compiled out; with AI off at run time `/mcp` answers 404 | The gate |
| P3 | Every assistant entry point in the workspace names its manual twin, and renders with the assistant absent | `web/` tests |
| P4 | No node crate depends on the assistant package; `rmcp` appears only in `kelva-api` and `kelva-cli` | `cargo deny` bans and the dependency rule check |

## The BACnet stack's MCP server

`bacnet-mcp` in rusty-bacnet is an engineer's laptop tool with its own BACnet client. The node does
not embed it (AIO-18). At a Kelva site it runs read-only; a write from it reaches the node as an
outside writer. Kelva builds the BACnet command line crate without its `mcp` feature, so the two pins
of `rmcp` never meet. Its ideas are reused: one operations core under every front end, numeric
targets, `structuredContent` with a text rendering, the `cost` block, signed cursors, the untrusted
envelope, approval only on a channel the server controls, and layered limits. Nothing is asked of
rusty-bacnet.

## What this changes in other notes

- [api-agent-interface.md](api-agent-interface.md): four corrections, made in that note by this pull
  request (its "Since acceptance" line lists them): watching is `kelva_watch`; sampling is deprecated
  and elicitation travels inside multi round-trip requests, none used; stateless for every revision
  needs `legacy_session_mode` off; `/mcp` publishes protected resource metadata.
- [settings-and-rights.md](settings-and-rights.md), amended by this pull request: the register gains
  the Connect own agent right (agent column never); the AI and agents group gains two settings,
  "self-serve sponsored agents" (question 2) and the Front desk level.
- [api-agent-interface.md](api-agent-interface.md), also amended here: the administrator operations
  row says a person makes their own Observe agent under Connect own agent; the credential row says how
  the renewal secret is exchanged; `kelva_watch` has no subscription form; `kelva_stop_agents` is
  removed from the first tool set, since the register's never wins.
- The [remote administration note](remote-administration.md) (AIO-560): agents carry the remote flag, and L4 holds for them as
  "Agents off the site network" says (question 5).

## Build order

| Milestone | Work |
| --- | --- |
| v0.4 Serve | The read-only token marked as an agent's (AIO-630) |
| v0.7 Diagnose | `--json` and stable exit codes on every command of the catalog-generated `kelva` client (AIO-262) |
| v0.11 Agents | The route with the SDK settings above, protected resource metadata, tool rules 11 to 18 and P1 (AIO-160); agent credentials, self-serve and the remote flag (AIO-114); conversations and the heartbeat (AIO-161); the stdio bridge; P2 to P4; the guide page "Using agents with Kelva"; Alarm watch, remarks and the rules for interrupting (AIO-347, AIO-1254 to AIO-1256) |
| v0.12 First release | Fault analyst and Network doctor |
| v0.17 Integrate | Browser sign-in for sponsored agents (AIO-574) |

## Owner questions

| # | Question | Recommendation | Status |
| --- | --- | --- | --- |
| 1 | How does an outside agent host sign in to `/mcp`? | Credentials in v0.11 with protected resource metadata; browser sign-in for sponsored agents in v0.17, the node as authorization server for its own `/mcp` only | Decided 2026-12-20, as recommended |
| 2 | May a person connect their own agent host without an administrator? | Yes, as a sponsored agent at Observe; a site setting turns it off | Decided 2026-12-20, as recommended |
| 3 | How does the workspace reach the assistant? | Conversations are node records; the node never connects to the assistant | Decided 2026-12-20, as recommended |
| 4 | Does the `kelva` tool bridge stdio hosts to `/mcp`? | Yes, `kelva mcp connect`, with no tools of its own | Decided 2026-12-20, as recommended |
| 5 | May agents call from off the site network? | Only with the remote flag on their grant | Decided 2026-12-20, as recommended |

## Sources and what was not checked

Read on 2026-12-20: the `rmcp` 3.16.0 crate (README, features, changelog from 3.0.0, the Streamable
HTTP server configuration, the tool router); the MCP 2026-07-28 changelog and authorization pages;
this repository's notes at `development`; rusty-bacnet's `docs/design/mcp.md` and `bacnet-mcp` at
f7b6df9; the OWASP MCP security cheat sheet; the accepted specialist agents note (AIO-345).

Not checked: which protocol revision and sign-in flow each agent host supports today (a bench run
with two hosts settles it before AIO-160 is Ready); the `rmcp` repository itself, read only through
its published crate; the two 2026 advisories, cited from rusty-bacnet's note. Nothing was built.

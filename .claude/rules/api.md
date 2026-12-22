---
paths:
  - "crates/kelva-api/**"
---

# kelva-api: the one API

Source: [`docs/design/api-agent-interface.md`](../../docs/design/api-agent-interface.md) (AIO-18),
[`agent-experience.md`](../../docs/design/agent-experience.md) (AIO-569),
[`agent-tools.md`](../../docs/design/agent-tools.md) (AIO-932),
[`assistant-process.md`](../../docs/design/assistant-process.md) (AIO-779),
[`configuration-identity.md`](../../docs/design/configuration-identity.md) (AIO-17),
[`ai-optional-control.md`](../../docs/design/ai-optional-control.md) (AIO-6),
[`units-locale-time.md`](../../docs/design/units-locale-time.md) (AIO-408) and the owner decisions
recorded on them. If a rule here disagrees with a note or a later
decision, the note wins: tell the lead so this file is corrected.

- HTTP and JSON under `/api/v0`, OpenAPI 3.1, one event stream (snapshot then changes, resume by
  sequence, reset on a gap), signed webhooks.
- One typed operation catalog generates routes, MCP tools, the rights description, the TypeScript
  client and the error code list. The gate checks the generated files are current.
- HTTP and MCP call one application layer with the same permission checks. The API holds no
  business rules of its own.
- Conventions: stable ids as change targets, a value in the point's own unit with the unit's
  identity beside it (convert only when the caller asks), signed cursors, one filter
  language, `Idempotency-Key` on a change that creates a record or reaches a device (kept as long
  as the record that holds it: a command's key for good in its claim row, others 7 days; none on a
  release, whose repeat changes nothing), `If-Match` on drafts, RFC 9457 errors with stable
  codes, refused, failed and unknown kept apart, device text in an untrusted envelope.
- A change is JSON of at most 64 KiB. The file store's upload routes are the one exception: a raw
  `application/octet-stream` body with a Content-Length, a size limit of their own, never a form or
  multipart, everything refusable checked before the body is read, and the same Host, Origin and
  Sec-Fetch-Site checks ([`file-store.md`](../../docs/design/file-store.md), AIO-979).
- Changes are plan then commit with a sealed single-use plan token. Agents must plan.
- Principals: person, service (application), agent. Agents are sponsored (capped by the sponsor's
  current rights) or standalone (created by an administrator with their own grants).
- Settings operations (list, explain, change) come from the settings register
  ([`settings-and-rights.md`](../../docs/design/settings-and-rights.md), AIO-548); the Cedar action
  `settings.read` covers list and explain. Bad input is refused before Cedar with a typed
  `setting.*` code, and a plan or profile with an unknown key is refused whole. Agents read,
  explain and draft settings; `settings.change` refuses every agent. Each catalog operation names its
  Cedar action from the rights register.
- The MCP route lives in the node on rmcp and is not mounted with AI off. There is no model client in
  the node; the assistant is a separate optional process.
- `rmcp`: exact pin aged two weeks, `default-features = false`, server role, Streamable HTTP,
  `legacy_session_mode` off (stateless for every revision), Host and Origin checks set, body capped.
  It appears only in `kelva-api` and, for the stdio bridge, `kelva-cli`.
- Until v0.11 an agent reads over HTTP with an application token marked "for an agent" (owner,
  2026-12-21): administrator-issued, 30 days at most, never on a remote road, read effect class only
  (`agent_token_read_only` otherwise: no probe, replay or job cancel), judged as an agent at level 1, read
  class only, so every "never" of the agent column binds it, no Read audit, the mark in every audit
  record, refused while Stop agents is tripped or AI is off for the site. No new ones once agent records exist.
- `/mcp` accepts agent principals only, by a bearer access token of at most an hour (15 minutes on a
  remote road), got with the client credentials grant from a renewal secret the host holds; it serves
  OAuth protected resource metadata and answers 401 with `WWW-Authenticate`. A token the node did not
  issue is never accepted, and a node token is never passed on.
- A person holding Connect own agent (every starter role but Auditor, Security administrator and
  Owner) may make one sponsored agent at Observe; anything higher, and the remote flag, needs an
  administrator. The remote flag on an agent grant is set only with a
  second factor in the last 5 minutes; an agent never counts as a fresh second factor and is never
  local.
- No tool trips or resets a stop switch (`kelva_stop_agents` is gone). `/mcp` sheds with the last
  group under load (`503`, `Retry-After`), except `kelva_release`.
- Tool lists in catalog order with cache hints; strict input schemas; a `cost` block and page caps on
  every result; a call that needs a person returns the proposal it made, never an `input_required`
  round trip. Tool names and descriptions come from the catalog's authors, never from site data.
  Watching is `kelva_watch` with a signed cursor bound to the principal, at most 500 points, 200
  changes and a 30-second wait, counted against the open-stream cap. It also covers alarms, cases,
  deployments, device health and the agent's own claims, proposals and jobs; a journal gap answers
  `reset`; a person's reason comes back as untrusted text with the role, never the name.
- The tool list with its schemas stays under 64 kB (a gate check, a first guess). Suspension counts only
  a refused right, scope, level, forbid or bound, and a write budget breach.
- Every change operation in the catalog names its agent road: `commit`, `propose`, `direct` or `none`;
  one without it does not build. `direct` (no plan) is the closed list of agent-tools.md, held by the
  gate. `kelva_plan`, `kelva_propose` and `kelva_commit` carry every other kind; never add a tool per
  kind of change. The four effect classes mean what agent-tools.md says.
- A named action states its road on its own definition, never on `actions.commit`; the default is
  `none`. `commit` only if every effect is an Agent-level claim with a lease or a release of the
  agent's own; `propose` at most if it touches another writer's claim. An action with no effect on a
  claim takes its act's road in agent-tools.md, "The roads" (acknowledge, shelve and out of service:
  `propose`), `none` if not listed. Occupant requests of every type are `none` for agents and marked tokens, with no proposal.
- An agent publishes at level 4 only, a draft in which it wrote every change, label and additive classes
  only, with the site's agent publishing setting on. Additive is whole: with the right it may add a
  device and enable a point (owner, 2026-12-21). No agent drafts an allow-list limit, a level table row
  or, through `kelva_draft_model`, a schedule edit (that is a proposal: a draft revision of the
  schedule).
- `commands.renew` (`kelva_renew`): 1 to 50 of the caller's own live claims, no value, the same checks
  as a write, no write budget, no idempotency key; a refusal leaves the claim to its present lease. One
  journal entry per call covers its claims and commits with the new ends before the answer; no storage,
  no renewal.
- Proposals: 10 open per agent (setting), 200 per node with 50 kept for people, one per agent, act and
  target (`replaces` swaps the caller's own), 24 hours for an act and 7 days for an edit at most, no
  repeat of the same act, target and value for 24 hours after a rejection. "Before the trip" compares
  journal sequence, never wall time. Nobody approves their own. Stop agents withdraws every open one an
  agent made, in the same act as the claims (owner, 2026-12-21); a later approval is refused with
  `proposal_withdrawn`, and people's proposals stay.
- An agent's note: 2,000 characters, one an hour for each occurrence or case unless a person asks for
  more, one paragraph from each agent on a handover sheet; beyond that `note_limit`.
- Long work is a job (`jb_`): state, progress in a named unit or "unknown", deadline, cancel, result kept
  24 hours; at most 2 open per agent; a restart fails it with `node_restarted`, never restarts it.
- Point tagging tools (device-onboarding.md): `kelva_vocabulary`, `kelva_check_proposal`,
  `kelva_try_rule`, `kelva_fit_template` are level 1 reads; `kelva_draft_model` (level 4) also drafts
  naming rules and profiles. Rule trial and template fit return field names in the untrusted envelope.
  The proposal check is bounded: 500 facts, 2 s, 64 MiB, one at a time and 30 a minute per principal,
  two at once per node; the acceptance checks decide, shapes are advice.
- Assistant conversations are node records; the node never connects to the assistant. The assistant's
  own standalone agent reads only the turn queue and writes its heartbeat; it answers each person with
  a token for that person's Front desk agent, bound to one conversation, handed over only in the
  queue read and stored hashed (never in a turn, transcript, journal, audit or backup); the node
  refuses a turn written with it to any other.
- The assistant reaches the node only on the agent socket (`/run/kelva-agent/agent.sock`): the peer
  must be the `kelva-assistant` user, looked up at each accept; it serves the token endpoint
  (`local-agent` credentials only), `/mcp`, the event stream and the two queue operations, nothing
  else; origin site network, road `local-agent`. Every agent credential the assistant holds (its own,
  each role's, their access tokens, every Front desk token) carries that road and is refused on the
  HTTPS listener and the site link. A Front desk token lives no longer than its turn (5 minutes). With
  AI off the queue operations answer `ai_off`, `/mcp` and the stream are not mounted, and no Front desk
  token is made; with Stop agents tripped an open long poll answers `stopped` at once. Queue reads,
  token exchanges and heartbeats are accepted only from the node's own version. The heartbeat is stale
  after 45 s and written as a health point only on a change of state; the assistant's state never
  enters `health.json`, the health window, the return decision or restricted start. No QUIC and no
  HTTP/3 between the assistant and the node.
- AI-off parity: no catalog entry is agent-only; the node passes with the MCP feature compiled out.
- The read-only Haystack and Brick view (AIO-531): one Integration setting, off by default (404
  when off), a looser change that widens remote reach. Application principals only. An application
  token as `BEARER authToken` (remote only under the grant's remote flag), or SCRAM SHA-256 against
  a node-made 256-bit secret (salt, iterations >= 4,096, stored and server keys under the data key;
  never the secret). SCRAM: refused on a remote road; 64 open handshakes, 4 per source, 30 s, single
  use; stable fake salt for unknown names; its own failure counts, of which AIO-155 may take over the per-source one only (10 failed proofs
  per source or 5 per application in 15 min refuse SCRAM there for 15 min; a source is an IPv4
  address or IPv6 /64; at most 4,096 tracked, a full table refuses new sources with 429 and drops
  no count; tokens keep working); unknown-name salt by HMAC under the view's salt key; PLAINTEXT, BASIC, SHA-512 refused; its token only on
  `/haystack/*` and the site network, hashed, one hour; `close` revokes only that token.
- Served (Haystack 4.0): `about`, `ops`, `filetypes`, `read`, `nav`, `hisRead`, `close`; never
  `formats`, `defs`, `libs`, watches or writes. Read by ids keeps order with all-null rows for
  unknown and unreadable ids; read by filter leaves them out. Filter: 2,048 bytes, 64 terms, `->`
  depth 3, `siteTag()` refused, a path stops at an unreadable entity. 10,000 rows for `read` and
  `nav`, refused over the cap, never cut short. Failures are HTTP 200 error grids with `errCode`.
- Rows: generated tags plus `tz`, `his`, `curVal` (ok or stale only), `curStatus` (ok, stale, bad
  as `fault`, down, disabled, never read as `unknown`), `curErr` node text only; `dis` cleaned.
  Never addresses, proposals, drafts, site tags or secrets. `hisRead`: 32 points, the raw ceiling
  across the call, `NA` for not-ok samples, every mark and each invalid span start.
- `model.graph`: whole-site model read only; Turtle from the cache file written on first request
  after a publish (never backed up), no site tags, at most 256 MiB, quoted byte digest as `ETag`;
  stale or unchecked graph said in a header. One writer, temp file renamed into place. The last
  passing revision's file is kept until a newer one passes; if gone, 503, never a failed graph.
  No Oxigraph, no SPARQL.
- Occupant requests: list types, submit (key required), read status, cancel, and end for staff. A submit
  for now answers "accepted, starting". One key covers a call of up to 31 dates and returns the same
  outcomes on a repeat. An unknown id made in the span a restore lost gets `request.lost_in_restore`.
  The occupant reference goes only to its app and to people who may end requests, never to an agent, an
  event or a webhook (`after-hours-requests.md`).
- Occupant requests and comfort calls are stream topics of their own, journaled. Starts, ends and
  comfort calls are never held or merged; `running`, `partly` and `held_back` are told once they hold for
  30 seconds. An app receives only what it sent, numbered by its own count and epoch: never give it a
  journal number. Another app's id is answered like an unknown one. The request service writes the
  events after the row's own transaction, 100 at a time. No event holds a reference, a person's name, caller text
  or a note. A report type moves nothing, takes a kind and no free text, and answers with a `cc_` id.
  `spaces.summary` names no equipment, point, controller or person, gives carbon dioxide as a word per fixed quarter
  hour, reads the commanded mode and setpoints, never a sensed or effective one, answers `not_known` for a unit shared with
  spaces the caller may not read, and never a stale number (`occupant-services.md`).
- Commercial products use the public API only: no private routes, no in-process app plugins.
- Every request is bounded (size, page, rate) and refused with a typed error, never a panic.

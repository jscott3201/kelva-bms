---
paths:
  - "crates/kelva-api/**"
---

# kelva-api: the one API

Source: [`api-agent-interface.md`](../../docs/design/api-agent-interface.md) (AIO-18),
[`configuration-identity.md`](../../docs/design/configuration-identity.md) (AIO-17),
[`settings-and-rights.md`](../../docs/design/settings-and-rights.md) (AIO-548),
[`ai-optional-control.md`](../../docs/design/ai-optional-control.md) (AIO-6),
[`units-locale-time.md`](../../docs/design/units-locale-time.md) (AIO-408) and the owner decisions
recorded on them. If a rule here disagrees with a note or a later decision, the note wins: tell the
lead so this file is corrected.

A rule here binds code that exists, or code that the next releases add. The detail of a later release
waits in its note, in the table at the end: read that note before you build a part of it. The design
lead moves the rules in when the release opens.

- HTTP and JSON under `/api/v0`, OpenAPI 3.1, one event stream (snapshot then changes, resume by
  sequence, reset on a gap), signed webhooks.
- One typed operation catalog generates routes, MCP tools, the rights description, the TypeScript
  client and the error code list. The gate checks the generated files are current.
- The OpenAPI document stays at 3.1 until the generators of our clients read 3.2, and is written from the catalog, never by a second description of the
  handlers. The guide's reference is made from it: when the document gains something new, teach
  `guide/scripts/reference.mjs` in the same pull request, or the guide's build stops.
- HTTP and MCP call one application layer with the same permission checks. The API holds no
  business rules of its own.
- Conventions: stable ids as change targets, a value in the point's own unit with the unit's
  identity beside it (convert only when the caller asks), signed cursors, one filter
  language, `Idempotency-Key` on a change that creates a record or reaches a device (kept as long
  as the record that holds it: a command's key for good in its claim row, others 7 days; none on a
  release, whose repeat changes nothing), `If-Match` on drafts, with the revision a
  row was read from, RFC 9457 errors with stable
  codes, refused, failed and unknown kept apart, device text in an untrusted envelope.
- Changes are plan then commit with a sealed single-use plan token. Agents must plan. A release needs no
  plan and has routes of its own: `commands.commit` and `actions.commit` never carry one.
- Principals: person, service (application), agent. Agents are sponsored (capped by the sponsor's
  current rights) or standalone (created by an administrator with their own grants).
- Settings operations (list, explain, change) come from the settings register
  ([`settings-and-rights.md`](../../docs/design/settings-and-rights.md), AIO-548); the Cedar action
  `settings.read` covers list and explain. Bad input is refused before Cedar with a typed
  `setting_*` code, and a plan or profile with an unknown key is refused whole. Agents read,
  explain and draft settings; `settings.change` refuses every agent. Each catalog operation names its
  Cedar action from the rights register.
- Every request passes the door (`door.rs`) before its operation is known: a foreign Host, Origin or
  Sec-Fetch-Site is refused, on the file store's upload routes too. These are the DNS-rebinding and
  cross-site controls of the API.
- A change is JSON of at most 64 KiB. An upload route takes a raw body instead, with a size limit in
  its catalog entry and a required length. An attachment is one operation (`file-store.md`); any other file
  waits in `/var/lib/kelva/incoming/`, and a second operation names its upload id and runs as a job.
- A route takes a JSON body only through the one reader in `body.rs`, which copies it into one buffer
  within the limit.
- From v0.4: HTTP/2 or HTTP/1.1 by ALPN. A limit belongs to a request, never only to a connection, and
  is the same in both; every limit hyper offers is set. An answer or a file must move 256 KiB in 30 s, a
  stream message must be taken whole in 10 s.
- The node's totals add up to the API's memory: a change to one changes the note's table and its sum. Room
  for an answer is reserved before the work. When a total is full, whoever holds the most gives way,
  counted by person with all sessions together. Changes take at most half of the requests.
- A change is refused before it is carried out, or it is answered: it runs on a task of its own, and no
  rule closes its connection before the answer is taken (30 s at most). After 60 s: `outcome_unknown`.
- A place belongs to the work and not to the connection: it is free when the task has ended, also for a
  read on a blocking thread. A read that is ended stops, and its room is free only then.
- Open claims are read from memory, so the list a release needs waits for no thread that reads the store.
- Keep the way to a release open: a release and a stop switch have a line of their own, a new connection
  takes an entry place, where one address only pushes out its own, and one with a person's session goes
  before one without. The note lists what can still keep a release off the network: add to it, never hide.
- The node's own call to `/healthz` has a place and an answer that no limit takes away, or an update
  could be undone.
- The router is built from the catalog and the note's closed list of routes that are no operation
  (static files, sign-in, `/healthz`), and from nothing else. An entry names who uses it.
- The console socket serves the entries marked for it, on the core runtime; a change there needs a person
  signed in on the socket. Its own acts are the note's closed list under `/console/`, on no other door.
- The MCP route lives in the node on rmcp and is not mounted with AI off. There is no model client in
  the node; the assistant is a separate optional process.
- Long work is a job (`jb_`): state, progress in a named unit or "unknown", deadline, cancel, result kept
  24 hours; at most 2 open per agent; a restart fails it with `node_restarted`, never restarts it.
- AI-off parity: no catalog entry is agent-only; the node passes with the MCP feature compiled out.
- Commercial products use the public API only: no private routes, no in-process app plugins.
- Every request is bounded (size, page, rate) and refused with a typed error, never a panic.

## Later releases, in their notes

| Release | What | Note |
| --- | --- | --- |
| v0.4 Serve | The read-only application token marked "for an agent" | [`agent-experience.md`](../../docs/design/agent-experience.md) |
| v0.5.2 Install | One attention list across alarms and fault cases; comfort calls | [`alarms-events.md`](../../docs/design/alarms-events.md), [`occupant-services.md`](../../docs/design/occupant-services.md) |
| v0.7.1 Commission | The file store and its upload routes | [`file-store.md`](../../docs/design/file-store.md) |
| v0.11 Agents | `/mcp`, `rmcp`, agent credentials, tool lists, watching, renewing and suspension | [`agent-experience.md`](../../docs/design/agent-experience.md), [`agent-tools.md`](../../docs/design/agent-tools.md) |
| v0.11 Agents | The agent road of every change, publishing by an agent, shadow runs of its own drafts, proposals and notes | [`agent-tools.md`](../../docs/design/agent-tools.md) |
| v0.11 Agents | Remarks and look-agains, and what the assistant looked at | [`assistant-and-operator.md`](../../docs/design/assistant-and-operator.md) |
| v0.11 Agents | Point tagging tools | [`device-onboarding.md`](../../docs/design/device-onboarding.md) |
| v0.11 Agents | The assistant's socket, turn queue and tokens | [`assistant-process.md`](../../docs/design/assistant-process.md) |
| v0.16 Tenants | Occupant requests, their stream topics and `spaces.summary`; the comfort call topic | [`after-hours-requests.md`](../../docs/design/after-hours-requests.md), [`occupant-services.md`](../../docs/design/occupant-services.md) |
| v0.17 Integrate | The read-only Haystack and Brick view, and `model.graph` | [`api-agent-interface.md`](../../docs/design/api-agent-interface.md), [`site-model.md`](../../docs/design/site-model.md) |

---
paths:
  - "crates/kelva-api/**"
---

# kelva-api: the one API

Source: [`docs/design/api-agent-interface.md`](../../docs/design/api-agent-interface.md) (AIO-18),
[`agent-experience.md`](../../docs/design/agent-experience.md) (AIO-569),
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
  language, `Idempotency-Key`, `If-Match` on drafts, RFC 9457 errors with stable codes, refused,
  failed and unknown kept apart, device text in an untrusted envelope.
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
- `/mcp` accepts agent principals only, by bearer credential; it serves OAuth protected resource
  metadata and answers 401 with `WWW-Authenticate`. A person may make their own sponsored agent at
  Observe; anything higher needs an administrator. An agent off the site network needs the remote
  flag on its grant.
- Tool lists in catalog order with cache hints; strict input schemas; a `cost` block and page caps on
  every result; a call that needs a person returns the proposal it made, never an `input_required`
  round trip. Watching is `kelva_watch` with a cursor.
- Assistant conversations are node records; the node never connects to the assistant.
- AI-off parity: no catalog entry is agent-only; the node passes with the MCP feature compiled out.
- Commercial products use the public API only: no private routes, no in-process app plugins.
- Every request is bounded (size, page, rate) and refused with a typed error, never a panic.

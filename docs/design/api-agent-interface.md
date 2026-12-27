# Design note: API and agent interface (AIO-18)

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

Status: accepted by the owner on 2026-12-19 as the baseline. Design only; nothing here is built or measured. All eight owner decisions at the end were answered on 2026-12-19. Amended on 2026-12-19 with the corrections of the cross-feature reviews; the section “Amendments after the cross-feature reviews” lists each change and its source.

**Amended by [remote-administration.md](remote-administration.md) (AIO-560, owner, 2026-12-20).** An agent's grant carries the remote flag like a person's. Agents are never local, whatever road their requests take.

**Since acceptance.** The [agent experience note](agent-experience.md) (AIO-569, accepted 2026-12-20) corrected four statements in “What the Rust SDK gives us” that the 2026-07-28 protocol revision and the SDK's defaults overtook: watching is the `kelva_watch` tool, not subscriptions; sampling is deprecated and elicitation travels inside multi round-trip requests, and none is used; serving every revision statelessly needs the SDK's legacy session mode off; and `/mcp` publishes OAuth protected resource metadata. In review it also changed four rows here: a person may make their own Observe agent under the Connect own agent right; the credential is exchanged with the client credentials grant and lasts 15 minutes on a remote road; `kelva_watch` has no subscription form; and `kelva_stop_agents` is removed, because the rights register says an agent never trips a stop switch. That note also settles how agent hosts sign in, self-serve sponsored agents, how the workspace reaches the assistant, the stdio bridge in the `kelva` tool and agents on a remote road; where the two disagree, it wins.

**Amended by [assistant-process.md](assistant-process.md) (AIO-779, owner, 2026-12-20).** The assistant runs on the node box only and reaches the node on the agent socket, not the HTTPS listener, with every agent credential it holds bound to that road; it parks, making no model call, while AI is off, Stop agents is tripped or a credential or its version is refused. A box that never opted in holds nothing that can call a model; with the assistant package installed and AI off, the assistant is parked and makes no model call. No QUIC is used between the assistant and the node.

**Amended by [agent-tools.md](agent-tools.md) (AIO-932, design lead, 2026-12-21, on the owner's go-ahead for one pass).** The first tool set grows, so that every promise a note makes to agents has a tool or is named as not for agents. A catalog entry also states its agent road (commit, propose, direct or none) and whether it runs as a job; the stream names the jobs, fault case and device health topics; a short closed list of writes, a release and a renewal among them, needs no plan token. The level table says what each level adds. Every passage on publishing follows the owner's answer to question 3 of the configuration note: an agent at level 4 that holds Publish may publish a draft of its own label and additive changes. The read-only application token marked as an agent's (owner, 2026-12-21) carries the agent column's forbids.

**Amended by the building occupants review (AIO-159, AIO-51, owner, 2026-12-21).** Overlapping after-hours requests are all kept and the air runs until the latest end; adjustments such as too warm keep “latest wins”. An off-site tenant app may send occupant requests through the site link under their own setting. Both are in “Occupant request actions”. The full design of after-hours requests is [after-hours-requests.md](after-hours-requests.md), and the occupant reference no longer enters the audit trail (owner, 2026-12-21, AIO-270).

**Amended by [occupant-services.md](occupant-services.md) (AIO-960, AIO-961, AIO-962, AIO-963, design lead, 2026-12-21).** The stream names the occupant requests and comfort calls topics, a third kind of request type reports a problem and moves nothing, and `spaces.summary` answers how a space is and when it is conditioned.

## Summary and recommendation

The node has one API: HTTP with JSON, described by an OpenAPI document, with one event stream beside it. Every operation is defined once in a typed catalog. The HTTP routes, the agent tools, the description of what a caller may do and the generated clients all come from that catalog. An operation therefore has one schema, one permission check and one audit record, whichever door the call came through.

| Question from the issue | Recommendation |
| --- | --- |
| Style and transport | Resource-style HTTP and JSON under `/api/v0`, OpenAPI 3.1 generated from the operation catalog. No GraphQL and no gRPC. |
| Streaming | Server-Sent Events on one stream endpoint: a snapshot, then changes, resumable and coalesced. Signed webhooks carry events out to other systems. |
| Describing the site and the caller’s rights | The site, its vocabulary, its equipment, the operations and the caller’s own grants are ordinary read operations. A caller can ask “may I do this” without trying it. |
| Agent tools | A Model Context Protocol (MCP) server inside the node at `/mcp`, generated from the same catalog, absent until a site enables AI. About twenty tools. Every agent write is plan, then commit. |
| Existing MCP servers | bacnet-mcp stays an engineering tool that runs off the node. The node does not embed it. Its safety ideas are reused. |
| Agent identity | An agent is either sponsored by a person, and then never holds more than that person holds now, or standalone, created by an administrator with its own grants. Both kinds have their own scope, autonomy level, budgets, expiring credential and off switch. |
| Where the model runs | Not on the node. The node contains no code that calls a model. An assistant is a separate, optional process that connects as an agent. |
| Occupant requests | Named request actions (too hot, too cold, after hours) with fixed bounds. A tenant app holds the Invoke right on them. The node keeps no occupant accounts. |
| Extension model | Four seams: API clients, content packs, drivers and agents. No app code runs inside the node. Commercial products use the public API only. |
| Haystack as an external interface | An adapter over the same catalog, read-only, on the HTTPS listener from v0.17 Integrate (owner, 2026-12-20, AIO-531). |

## Decisions this note respects, and its scope

These are settled. The note builds on them and does not reopen them.

| Decision | Where | Effect on the API |
| --- | --- | --- |
| AI is a client, never a component. The node works with AI off. | AI-optional note (AIO-6), repository rule 4 | The agent interface is a layer over the public API. Removing it changes nothing else. |
| Occupants and tenants reach the platform through the API only. | Owner, 2026-12-18 | Request actions are API operations. There is no occupant app in the node. |
| The level 3 mechanism is open, and so are the assistant’s role runner and all seven of its roles, Front desk included, with a model endpoint the site brings. Predictive and learning optimizers are commercial. | Owner, 2026-12-18; the assistant and its roles 2026-12-19 (AIO-345), confirmed 2026-12-24 | Agent identity, bounds, plan and commit, and the stop switch are all in the open API. |
| One write path. Rights are Read, Write and Invoke. Dry run returns a plan token. Two stop switches. Emergency level is on site only and never an agent’s. | Command authority (AIO-15) | The API holds no write logic. It calls command authority and returns its four outcomes. |
| Agents may propose a deployment. Only a named person promotes it. | Sequence deployment (AIO-31) | Promotion is not offered on the agent interface. |
| Site model changes go through drafts and published revisions. Only people accept a proposed class or relation. | Site model (AIO-9) | Agents write drafts and proposals. Accepting is never an agent operation. Publishing is one only for a draft of the agent's own label and additive changes (owner, 2026-12-19, [configuration-identity.md](configuration-identity.md) question 3) and for a shadow run of its own draft (owner, 2026-12-24, [agent-tools.md](agent-tools.md)). |
| One filter language: the Haystack filter plus a class test. | Site model (AIO-9) | Every list operation takes that filter. |
| The node serves a minimal BACnet device in the first release. Haystack is read as a driver. | Driver binding (AIO-8), first release (AIO-20) | A read-only Haystack and Brick view is served from v0.17 Integrate (AIO-531); a Haystack server that accepts writes stays later. |
| The permission engine is Cedar (decided 2026-12-20, after a trial). | AIO-59 | The API calls one decision function and does not depend on what sits behind it. |
| No rush to 1.0. Surfaces stay flexible. | Owner, 2026-12-19 | Everything is under `/api/v0` and may change with a changelog entry. The freeze is 1.0. |
| Web workspace is React 19 with Vite, served from the node. | Owner, 2026-12-18 | The workspace is an API client like any other and uses no private route. |

Out of scope here: the resource shapes of alarms, histories, schedules and faults (their own notes, AIO-10, 55, 56, 16), configuration files and backup (AIO-17), hardening of sign-in and sessions (platform security, FS-24, which has no note yet), and the workspace screens (FS-15, FS-18). This note fixes the conventions those notes follow.

**Amended after the review of the API surface (2026-12-22).** The owner decided two things (AIO-1044): the node serves HTTP/2 with HTTP/1.1 as the fallback, and the web framework stays axum. The rest is the design lead's (AIO-1044, AIO-1045, AIO-1046, AIO-1055, AIO-657): “How the node serves a request” is new. Limits count per request, the totals add up to the memory the API has, a file goes out and comes in by one rule each, every route that is no operation is a row of one closed list, and the console socket carries the operations marked for it. A catalog entry names who uses it and its largest answer. The stream takes a stored selection, with 16 streams for one caller and 160, 400 or 800 for the node by class.

## One catalog of operations

An operation is declared once, as data and types in `kelva-api`. Nothing reaches a service except through a catalog entry.

| A catalog entry holds | Example |
| --- | --- |
| A stable name | `commands.plan` |
| Input and output types, from which the JSON schemas come | `PlanCommandRequest`, `CommandPlan` |
| The right it needs and the kind of thing it is checked against | Write, on a point, at a level |
| Its effect class, as [agent-tools.md](agent-tools.md) defines the four | read, plan, change, administer |
| Whether a fresh sign-in is required | yes for grants, the level table and a stop switch reset |
| Its audit class | recorded always, recorded on refusal, or counted |
| Whether it is idempotent, and whether it takes an idempotency key | key required, kept as long as the claim; or idempotent by nature, no key |
| Its agent exposure | none, or the tool it belongs to and the lowest autonomy level; for a change, its agent road: commit, propose, direct or none ([agent-tools.md](agent-tools.md)). A named action states its road on its own definition, `none` by default |
| Whether it runs as a job | no, or the job's deadline and progress unit ([agent-tools.md](agent-tools.md), “Long work is a job”) |
| Who uses it: its workspace page, its `kelva` command, or the reason it has neither yet | the override dialog and `kelva points command` |
| Whether the console socket offers it, and whether it takes or gives a file, with the largest size and the media type | `parts.restart` at the console; a bundle, given |
| Its largest answer | 256 KiB unless it says otherwise |
| Its error codes | `out_of_bounds`, `not_qualified`, `state_moved` |

From the catalog the build produces:

- the HTTP routes and the OpenAPI 3.1 document;
- the MCP tool list, with input and output schemas;
- the answer to “what may I do here”, filtered to the caller;
- the TypeScript client the web workspace uses, and later the Python SDK;
- the published list of error codes.

The HTTP door and the MCP door both call the same application functions. Neither proxies the other. This is the pattern both archived prior projects reached by different routes, and it is the reason an agent can never do something a person’s client cannot be checked for.

The gate holds the catalog still. The OpenAPI document, the tool list and the error code list are checked in, and the gate fails when the build produces something different. A change to the surface is then always a visible diff with a changelog fragment.

**The OpenAPI document** is for people's own tools as much as for ours (design lead, 2026-12-23, AIO-359, on the owner's request that anybody can use OpenAPI with the node):

- **It is written from the catalog, with the types' schemas from `schemars`.** No OpenAPI crate for axum (utoipa, aide) replaces this: each would describe the handlers a second time, beside the catalog that also makes the agent tools, the rights and the error codes.
- **It stays at OpenAPI 3.1** until the generators that we use for the clients read 3.2. Version 3.2 can type the messages of an event stream (`itemSchema`), and 3.1 cannot, so the types stand under `x-messages`. Tried on 2026-12-23 with this document as 3.2: openapi-python-client 0.30.0 refuses it, and openapi-typescript 7.13.0 and @hey-api/openapi-ts 0.99.0 leave the type of a message out. Ask again when the Python client is built (AIO-955).
- **The node serves it at `GET /api/v0/openapi.json`** from v0.4, as the catalog operation `describe.openapi`, to every caller that may call the API at all. It is the file that is checked in, byte for byte: the same for every caller and every node of that version, with nothing of the site in it. What one caller may do is in `describe.operations`.
- **It names every error code.** Those of an operation stand with its answers. OpenAPI has no place for the codes of a request that reaches no operation (a path or a method that the API does not have), so they stand under `x-errors-without-operation`.
- **It names one server, with the address of the node as a variable,** because one file serves every node. When the listener opens at v0.4 the server becomes HTTPS, and the document names each way to sign in and which operations need it. Until then its empty `security` says that nothing does. The guide's build stops at that change, because its pages say that the API is for the simulator and on loopback only.
- **The guide shows it.** Each build of the guide writes the reference pages from it (`guide/scripts/reference.mjs`) and gives the file itself as `openapi.json`, on the published site and at `/help/`. The build stops at anything in the document that the pages would leave out, and a test adds, changes and removes each part of the document to hold it to that. The script is ours because the plugin for Starlight (starlight-openapi 0.27.2) wrote every type out wherever it is used, 0.9 to 1.7 MB for one operation against 100 KB at most, left out the messages of the stream, and brought 67 packages.
- **No page sends requests for the reader.** The guide cannot call the API ([node-lifecycle-security.md](node-lifecycle-security.md), “The guide's own content security policy”), and the node serves no API console. A reader imports the file into a client of their own.

`kelva-api` is the only crate that depends on the web framework and the MCP library. The framework is axum, for routing only (owner, 2026-12-22, AIO-1044). The node drives hyper itself, because its limits, its doors and the site link's byte streams need the connection, which a framework's own server does not hand over. rmcp's Tower service mounts on the same router. The services below it expose plain Rust functions and know nothing about HTTP.

## Style, transport and conventions

Resource-style HTTP with JSON is the recommendation because every client the project names can use it with no special library: a browser, a script, a tenant app, a maintenance system and an agent host.

| Option | For | Against | Verdict |
| --- | --- | --- | --- |
| HTTP and JSON with OpenAPI | Universal. Schemas generate clients and agent tools. Easy to read in an audit. | Needs discipline to stay consistent; the catalog supplies it. | Recommended |
| GraphQL | Flexible queries over a graph. | Cost of a query is hard to bound against a hostile caller. Permissions per field. Poor fit for commands. | Rejected. The graph question is served by the filter and by SPARQL export (AIO-9). |
| gRPC | Typed, streaming both ways. | Not usable from a browser without a proxy. A second schema language. | Rejected for the public API. |
| Haystack as the native API | An existing building standard. | No model for plans, grants, drafts, deployments or agents. | Rejected as the native API; kept as an adapter. |

The conventions below apply to every operation. The notes for alarms, histories, schedules and faults follow them.

| Topic | Convention |
| --- | --- |
| Prefix and versions | Everything under `/api/v0`, free to change until 1.0 with a changelog fragment per change. 1.0 freezes `/api/v1`. The same listener serves the workspace at `/`, the guide at `/help/`, with AI on `/mcp`, and, while its setting is on, the read-only Haystack view at `/haystack/`, whose operations are in `describe.operations` but not in the OpenAPI document (“Haystack as an external interface”). |
| Identity of things | The stable ids from the site model (`pt_`, `eq_`, `sp_` and so on). A name or a path is a label and is never accepted as a target of a change. |
| Values | A value always travels with its unit and quantity. A sample carries value, quality, source time, age and how it was obtained, as the driver note defines it. |
| Time | RFC 3339 in UTC. The site’s time zone is read once from the site description. |
| Lists | Paged with an opaque cursor signed by the node, bound to the caller and to the operation, with an expiry. Page sizes are capped by the node. |
| Filters | One language everywhere: the Haystack filter plus a class test. |
| Changes | A change that creates a record or sends something to a device takes an `Idempotency-Key`. The same key with the same body returns the first result; the same key with a different body is refused. A key is kept as long as the record that holds it: a command's key lives in its claim row, which is never deleted, so a repeat after a restart or days later still gets the first claim and is never written twice. A command that was refused because the storage failed, or because the API that sent it had ended (supervision note, “Fencing a given-up commander”), has no claim row that holds its key, so the same request is then carried out. A key whose record does not hold it is kept in a `kelva-api` table for 7 days from first use, then the same key is a new call. An operation whose repeat cannot change the outcome takes no key: a release (a claim that is over is given as it is, and nothing is sent). A draft edit takes no key either; `If-Match` refuses its repeat as stale. Each catalog entry says which of these it is (amended 2026-12-20, AIO-583). |
| Edits to drafts | The caller sends two numbers: the draft’s own that it read (`If-Match`), and the site revision from which it read the row. A stale draft is refused, and so is a change to a row that has moved on the head since. Neither is ever merged silently ([configuration-identity.md](configuration-identity.md), “The steps”) |
| Text from devices and people | Returned only in typed fields, cleaned, capped in length and marked untrusted. It is never spliced into a message the node writes. |
| Limits | Per caller: a request rate, a cap on open streams and a page budget. A refusal for rate says how long to wait. The limits of one request and one connection are in “How the node serves a request”. |
| Listening | Localhost only by default. Any other address requires TLS. Browser origins are checked and cross-origin calls are off unless a site allows an origin. |

### How the node serves a request

The owner decided the protocol versions on 2026-12-22 (AIO-1044). The rest is the design lead's, open to change, and every figure is a starting value for the bench (AIO-155).

**Versions.** On the HTTPS listener the client and the node choose HTTP/2 or HTTP/1.1 in the TLS handshake (ALPN), and the node prefers HTTP/2. Each open tab of the workspace holds one stream, and a browser opens at most six connections to one site over HTTP/1.1, all tabs together; over HTTP/2 the tabs share one. HTTP/1.1 stays for scripts and older clients. The local sockets and a listener on localhost speak HTTP/1.1. The node offers no HTTP/3, no upgrade to HTTP/2 without TLS, and no server push. A site-link session has its own TLS inside the tunnel and chooses in the same way.

**Limits belong to a request, not to a connection,** so both versions refuse the same things. A **caller** is one person, with all their sessions together, or one service or agent, with all its credentials. Nobody gets more by signing in twice.

Before sign-in a caller is an **address**: an IPv4 address, an IPv6 address on one of the node's own networks, or the /64 of an IPv6 address from farther away. Behind a proxy that the site has named it is the address the proxy reports, for these counts only and never for the origin of a request. A named proxy speaks HTTP/1.1 to the node, so one connection never carries two people at once.

| Limit | HTTP/1.1 | HTTP/2 |
| --- | --- | --- |
| Request head | 16 KiB, 64 fields, 10 s | The same size and fields, over the decoded fields. There is no timer for one head; the time without an open request, below, bounds it |
| Requests open at once on a connection | 1 | 100 |
| JSON body | A stated length of at most 64 KiB, 10 s; 4 KiB before sign-in; 128 KiB for a stream selection | The same |
| Body the node holds unread | 16 KiB for a connection | 64 KiB for a connection and 32 KiB for a request, by the flow control windows. An upload is read to disk as it comes, so it holds nobody up |
| Work on a request | 60 s until its answer starts. A change then gets `outcome_unknown` and goes on | The same |
| An answer or a file under way, in or out | At least 256 KiB in every 30 s, and all of it when less is left | The same, for each request |
| A message on a stream | Taken whole within 10 s | The same |
| A connection with no open request | Closed after 60 s | The same, after a notice (`GOAWAY`) |

- **Over HTTP/1.1** a body has a stated length. A request with `Transfer-Encoding` is refused with `length_required` and its connection closed, so a connection that stays open cannot be used to smuggle a second request. The wait for a head and the wait between requests are two timers of the node's own, since the library has one for both.
- **Over HTTP/2** the host is `:authority`, and the door checks it as it checks `Host`; a `Host` field beside it must say the same.
- **Every limit that hyper offers is set,** none is left at its default: the two windows, the frame size (16 KiB), the header table (4 KiB), the header list (16 KiB), the bytes waiting to be sent for one request (32 KiB), both reset limits, and extended CONNECT stays off. Over HTTP/1.1 they are the read buffer (16 KiB, which bounds the head; the library's own figure is 408 KiB) and the number of fields. What h2 has and hyper does not offer, such as the budget for very small data frames, stays as h2 sets it and is read again when either version moves.
- **Connections that are dead.** Over HTTP/2 the node sends a ping every 20 s and closes the connection when no answer comes within 40 s. A ping waits behind what is already on its way, about 19 s at the slowest rate allowed, so a shorter time would close a slow download. TCP gives up on bytes that nobody has acknowledged for 30 s. So the stream of a laptop that went to sleep leaves its place within about a minute.
- **Floods.** After more than 100 requests in 10 s that the client reset, or made the node reset, the connection takes no new one (`GOAWAY`), and its open changes and streams finish. The node also counts the bytes a connection sends that belong to no request, such as pings and settings: more than 64 KiB in 10 s closes it. One byte for every 100 the node sent it is left out of that count, because a fast download is acknowledged in small frames. The library does not report these frames, so a small reader between TLS and the library counts them from their 9-byte heads.

**What the node holds in all.** The API has 128 MB on the edge class ([performance-budget.md](performance-budget.md)). Each total below is chosen so that all of them full at once stay inside it. MB is a million bytes, as in the budget; KiB is 1,024 bytes.

| For the whole node | Edge | Industrial PC | Server | One holds at most | Edge, when full |
| --- | --: | --: | --: | --- | --: |
| Connections on the HTTPS listener | 128 | 256 | 512 | 96 KiB of TLS and protocol buffers, 64 KiB of unread body | 21.0 MB |
| Connections through the site link | 64 | 128 | 256 | The same | 10.5 MB |
| Connections on the console and the agent socket, 8 each | 16 | 16 | 16 | The same | 2.6 MB |
| Requests of signed-in callers; streams, releases and the console aside | 192 | 448 | 960 | A head of 16 KiB, a body of 64 KiB | 15.7 MB |
| Requests before sign-in | 64 | 64 | 64 | A head of 16 KiB, a body of 4 KiB, an answer of 16 KiB | 2.4 MB |
| Releases and stop switches | 64 | 64 | 64 | A head of 16 KiB, a body of 4 KiB, an answer of 8 KiB | 1.8 MB |
| Requests on the console, one for a connection | 8 | 8 | 8 | A head of 16 KiB, a body of 64 KiB, an answer of 256 KiB | 2.8 MB |
| Streams | 160 | 400 | 800 | A head of 16 KiB, one message of 64 KiB, 32 KiB of what changed since | 18.4 MB |
| Answers not read yet | 24 MB | 60 MB | 120 MB |  | 24.0 MB |
| Stored stream selections | 160 | 400 | 800 | 2,000 ids, 32 KiB | 5.2 MB |
| Selections being read | 8 | 8 | 8 | 64 KiB more than another body | 0.5 MB |
| Files under way, 8 out and 8 in | 16 | 16 | 16 | Two pieces of 64 KiB | 2.1 MB |
| **Sum** | **107 MB** | **231 MB** | **455 MB** |  | **107 MB** |

The TLS layer holds at most 32 KiB to send for a connection, set by the node, since the library's own figure is 64 KiB. The other 21 MB of the edge line are for the workspace's files, the agents' route and the tunnel of the site link, a guess.

**Three things are not in this sum,** and each has its own bound:

- **What a request becomes when it is read.** A body is decoded straight into its typed form, with a bound on every list, and never into a free tree of values. A read writes its answer row by row into the room it has reserved and keeps no list of rows beside it. The memory of a history query is a peak extra of the budget.
- **The kernel's buffers.** They are outside the process and its resident memory but count against the memory limit of the service. Each connection has a fixed size: 128 KiB to send and 64 KiB to receive, of which Linux sets aside twice as much. That is 57 MB for the 144 sockets of the edge, a peak extra. The site link has one socket for all its connections.
- **Password checks.** One runs at a time on the listeners and one on the console. Each takes 19 MiB (Argon2id, two passes, one lane), 40 MB for both, a peak extra. Addresses take turns in the queue, so one that sends a hundred guesses does not hold up the sign-in of another. A fresh sign-in stands in the same queue. The target for the bench is at most 250 ms a check on the reference box.

**What one caller may hold:** 64 of the requests, 16 of them changes; 16 streams; 8 MB of the unread answers; 32 stored selections; and 50 requests a second, in bursts of up to 200, the workspace's files and releases aside. One address has at most 32 of the requests before sign-in. All that one caller may have open is fewer than the 100 requests of a connection, so there is always room on it for a release.

**A release and a stop switch have a line of their own.** Once the head of a request is whole, the node knows its route and, from memory, its session or credential, before it reads the body. With a valid one, a release goes straight to this line and never counts as a request before sign-in. The node takes 64 at once and 8 for one caller; the reserved lane of [supervision-recovery.md](supervision-recovery.md) admits them all. One more than that waits in the place of an ordinary request of its caller. It is refused only when that caller has all 64 of those open too. Callers take turns, people first. The place is free when the release is decided and its answer is made, not when that answer has been read. Decided means that the end of the claim is stored, or held in memory while the disk fails ([command-authority.md](command-authority.md)). A list is one entry in the line of the command path, and its answer gives id and state for each claim. The answer then counts with its caller's unread answers and never waits for room: that caller's oldest read answer gives way, or, where it has none, one of the caller that holds the most.

**A release needs no plan and has routes of its own:** one claim, or a list of at most 100 claims. The entry says that it is a release. `commands.commit` and `actions.commit` never carry one.

**When a total is full, whoever holds the most gives way.** A newcomer who holds less gets the place; one who holds as much or more is refused with `node_busy`. Holding is counted for a caller, so ten sessions of one person count as one.

| Total | What ends |
| --- | --- |
| Requests of signed-in callers | The newest read of the caller that holds the most. A change whose body is not whole yet counts as a read here |
| Answers not read | A read first waits up to 5 s for room. Then the oldest answer that was ready 5 s ago and is still not taken whole, of the caller that holds the most, or, where there is none, the newest read still at work of the caller that holds the most, one that still waits for a thread before any other |
| Requests before sign-in | The oldest unfinished request of the address that holds the most, or of all where they hold the same. At its own 32, an address's oldest one |
| Streams | For a person, whatever they hold, a service's or an agent's newest one; when people hold them all, the newest one of the person with the most |
| Stored selections | The oldest one that no stream uses, of the caller that holds the most |
| Selections being read | None: one more waits its turn, and so does a caller's second one |
| Files under way | The newest transfer of the caller with the most |

**Changes leave room for reads,** because no rule takes a change away once its body is whole. They hold at most half of the requests: 96, 224 or 480. One more is refused with `node_busy`, after a change whose body is not whole has given way. The answer of a change is at most 64 KiB, and a longer result is read in pages, so all of them together hold at most 6.3 of the 24 MB on the edge. A plan counts as a read here, also one that is longer than 64 KiB, and an administer operation as a change. One plan or publish runs at a time ([configuration-identity.md](configuration-identity.md), “The steps”): a caller has one plan waiting for that place, and among the plans that wait, people go first. A caller's right is checked before the body is read. At most 8, 16 or 32 threads read the store for the API, by class, and callers take turns for them. What a release needs waits for none of them: the open claims, the state of a point, the session and the rights are in memory. The list of open claims takes its room as the answer of a release does. A sign-in reads its account on the thread of the password check, with a connection of its own. So a person can load the list that a release needs, however many slow reads the others have at work.

**A change is answered,** and these rules keep it so:

- **It runs on a task of its own.** A connection that breaks loses the answer and never stops the change. The same `Idempotency-Key`, or the list of claims, tells afterwards what became of it.
- **A place belongs to the work and not to the connection.** It is free when the task has ended, also when the connection broke or `outcome_unknown` was sent. That holds for reads on a blocking thread too. So nobody can pile up work by dropping connections. The one exception is a runtime that was given up: its places count no more (supervision note).
- **A read that is ended stops.** That holds for one that gives way, one whose connection breaks and one that reaches 60 s. It looks for this between two pieces of its work: in SQLite through the progress handler, in a sealed file after each row group, in a log search after each block, in the graph through the evaluator's cancellation. A piece takes at most 100 ms on the reference box, a target for the bench. Its thread, its place and its room are free when it has stopped and not before, and a newcomer waits for that. A read that hangs on the disk cannot stop and keeps all three.
- **Its connection stays.** No rule here takes or closes a connection with a change or a release under way until the answer has been taken, or 30 s after it was ready. Where a rule would close one, the connection takes no new request, everything else on it ends, and it closes after that answer.
- **It is refused before it is carried out, or not at all.** Its answer has its room by then. One that turns out larger than its entry says is sent all the same, counted, and logged as a fault of the node.
- **After 60 s** a change still at work is answered with `outcome_unknown`, and goes on.
- **At a planned stop** no new change starts, and those at work get a set time to end. One that a stop or a crash cuts off is found by its key or its claim as unknown, never as refused and never as new. So the record that holds the key is written before the work starts. An act that only takes authority away waits for no record: its key is kept with it ([configuration-identity.md](configuration-identity.md)).

Over HTTP/2 an answer that is cut off is reset, and over HTTP/1.1 its connection is closed. The workspace then keeps the last values, greyed with their age, says that the node is busy, and asks again.

**Answers not read yet.** A client over HTTP/2 can ask for a hundred pages on one connection and read none. On a test server, 20 connections that each asked for 100 pages of 82 KB and read none held 169 MB (axum 0.8.9 on hyper 1.13.1).

- **Room is reserved before the work.** A catalog entry states the largest answer of its operation: 256 KiB unless it says otherwise, 1 MB at most, and 64 KiB for a change. A list ends its page there, even with fewer rows than asked for, and the cursor carries on. The node reserves that size, or the size of the file, and gives back the rest once the answer is made. A read over its caller's 8 MB waits up to 5 s for room as well, and is then refused with `answers_not_read`.
- **On `/mcp`** all tools share one address, so the entry is that of the tool the call names, and the check is made for each call. `kelva_release` counts as a release.
- **Not in this count:** a file of the workspace or the guide, which is sent from the one copy in the binary; a refusal, whose text is fixed (a connection that leaves 16 of them unread is closed); a release until its answer is made, the console, streams and files under way, which have lines of their own.
- **How the node counts.** It hands an answer to the library in pieces of 16 KiB, each with an owner that lowers the count once the piece has gone to the TLS layer. At most 48 KiB of one answer is in the library at a time.
- **How it ends one answer.** The library runs each HTTP/2 answer as a task on an executor the node supplies, so the node can drop that task alone. The library then resets that one request and frees what it held; the connection and the other requests on it go on. The end is sent alone, after the last piece has gone to the TLS layer, so the task lives until then. A small test program did this with a client that never opened its window, and with one that had taken part of the answer: both saw a reset and not a whole answer. Without holding the end back, a short answer stayed in memory after the drop (hyper 1.13.1, h2 0.4.21).

**Places for connections.** Of the 128 places on the edge, 96 are ordinary and 32 are entry places; the other classes keep the same shares.

1. **Every new connection takes an entry place,** for at most 10 s until its first request is whole, the TLS handshake included. When all 32 are taken, the oldest one of the address that holds the most is closed, or the oldest of all where they hold the same. So one address, however many connections it opens, only pushes out its own. Each connection of a named proxy counts here as an address of its own.
2. **With its first request** the connection moves to an ordinary place. When none can be had, the files of the workspace, the sign-in, a release, a stop switch and the reads of a person are still answered from the entry place, for at most 60 s. A change is not.
3. **When the ordinary places are full,** a connection with no person's session takes the place of one that also has none and has no open request, the oldest first, or is refused. One that shows a person's valid session takes that place too, or else that of the newest connection without a person's session, or else that of the newest connection of the person who holds the most. A connection with a change or a release under way is passed over, here and in the entry places.
4. **One address** has at most 32 ordinary places for connections without a person's session, and a named proxy 64. A connection that has shown a person's session is outside that count, so an office behind one address is not held to it. One person holds at most 32, all sessions together.

**The site link** has places of its own under the same four rules: a quarter of them are entry places, and the cap of the fourth rule is a quarter of the places. The address is the one the relay reports. The console and the agent socket have 8 places each; when they are full, the oldest connection with no open request gives way.

**Over HTTP/1.1** six open tabs use all the connections a browser has for one site. The workspace therefore ends the stream of a tab that is hidden, and ends that of the tab in use before it sends a release.

**What can still keep a release off the network.** These are the ways known. **The console socket is the road in each of them,** except where the list says otherwise. It is there for somebody at the box, or signed in to it, who is in the console's group (`kelva-admin`) or is root.

| What happens | How far the rules go |
| --- | --- |
| New connections from 32 or more addresses, in the time one handshake and one request take | A connection that is already open is not touched, and the workspace sends its release on it. One machine can hold many addresses, above all IPv6 ones on the same network |
| The same flood from the person's own address, such as behind one shared address or a proxy | The rules cannot tell the two apart. Only a connection that has shown a session is safe |
| The session has ended, and somebody locks the account by guessing, or fills the queue of password checks from the same address or from very many | An open session is not touched. A lockout made over the network does not hold at the console ([configuration-identity.md](configuration-identity.md)) |
| The identity provider cannot be reached, and the account signs in only through it | A person with a linked local password can sign in at the console, while that password is within its limit, and so can the local administrator that every site has. Failing both, the recovery at the console makes one. Who holds root can also stop the service: that releases every claim, the operators' overrides too unless a person chooses to leave them |
| Six windows visible at once over HTTP/1.1 | A tab in use ends its own stream first. A browser that cannot get a connection for a new page needs one window closed |
| The network, the relay or a proxy is down or full, or the processor is busy with handshakes | Nothing in the API can help |
| The listener's certificate has run out or is refused by the browser | Nothing in the API can help |
| The service runtime is wedged | The console socket runs on the core runtime. After 30 s the node replaces that runtime (from v0.4, AIO-1165; before that a person restarts the node), and the process and its claims go on. When three hang at one time the API stays down until the node restarts ([supervision-recovery.md](supervision-recovery.md)) |
| The API has not opened since the start (from v0.6, AIO-1273) | The node runs and keeps its claims, and tries the API again every 60 s at the latest. The console socket is the road until then ([supervision-recovery.md](supervision-recovery.md)) |
| The node is stopped, for an update, a restore, a rollback or a restart | No road through Kelva until it runs again. The equipment's own controls are the road |

**A file going out.** An operation that gives a file gives one that is finished: a bundle, an export or a capture is made by a job first. The answer states the length and the SHA-256 digest of the bytes sent, which for a controller file are the decrypted ones, and takes a range request bound to that digest, so a broken download carries on. It is bounded by the 256 KiB in every 30 s and ends after an hour; the client then asks for the rest. Two at once for one caller and eight for the node; when all eight are taken, the newest transfer of the caller with the most gives way. The right is checked at the start of every request, and a session that ends or a right that is lost ends the download.

- **A file of at most 1 MB,** such as a preview or a floor plan, is an ordinary answer and counts as one. A list with 20 previews loads them all at once.
- **The filtered log download** ([logging.md](logging.md)) is the one file made while it is sent, because writing 100 MB to flash first would cost a tenth of a day's writes. It has no length, digest or range, and its last line says that it is complete. The other rules here hold for it.

**A file coming in** is one raw body, `application/octet-stream`, with a stated length and a size limit named in the catalog entry, at the same slowest rate and with the same caps.

- **An attachment and a utility file** follow [file-store.md](file-store.md), “Sending a file”: one operation takes the file and answers with the attachment or the draft import.
- **Any other file** is received first and answered with its digest and an upload id. A second operation names the id and runs as a job. An import is read in the limited child process of [supervision-recovery.md](supervision-recovery.md); a restore bundle and a release file are read as [node-updater.md](node-updater.md) says.
- **Where such a file waits.** In `/var/lib/kelva/incoming/`, outside the file store and its `files.max_size`, so a store full of photos never refuses a security fix or a restore. It holds one restore bundle or the release files of one version, and 256 MB of other files. A new bundle or release file replaces one that no job has named yet. Space is reserved from the stated length, and 1 GB of the disk stays free. In place of the 10 minutes an upload has at most 2 hours; one that breaks off is sent again from the start.
- **How long.** Until its job ends, or 24 hours. A restart empties the directory, and the id is then refused with `upload_gone`. An upload id is random and no entity id, and works only for the caller that sent the file.

Text that always fits in 64 KiB, such as a certificate chain, stays a field of a JSON body.

**Codes.** A refusal for one of these limits says which one, and `Retry-After` where waiting helps.

| Code | Status | When |
| --- | --- | --- |
| `too_many_requests` | 429 | The caller's open requests or changes, or the caller's or the address's rate |
| `answers_not_read` | 429 | The caller's 8 MB of unread answers |
| `too_many_transfers` | 429 | The caller's two uploads or two downloads |
| `too_many_streams` | 503 | The caller's or the node's streams |
| `too_many_connections` | 503 | No place for the connection |
| `node_busy` | 503 | A total of the node is full, the overload limit of the supervision note is passed, a plan or publish found no place in time, the head moved twice while a publish was at work, or a request of the same operation keeps a worker (AIO-543) |
| `part_down` | 503 | The service behind this route is parked, stopped or waits to be started again. The answer names it |
| `length_required` | 411 | A body without a stated length |
| `outcome_unknown` | 504 | A change is still at work after 60 s. It goes on |
| `selection_gone`, `upload_gone` | 410 | The handle or the upload id has ended |

A `429` or `503` of this table always means that nothing was carried out. A stream that the node ends says why in its last message, or, where the reader takes nothing, only closes: `slow_reader`, `place_taken`.

**Routes that are not operations.** The router is built from the catalog and from this list, and from nothing else. A test fails on any other route. Every row passes the door's checks of host and origin, like an operation.

| Route | Without sign-in | Why it is no operation | From |
| --- | --- | --- | --- |
| `/` and `/help/`, the workspace and the guide | Yes: files only, the same for everyone | Static files | v0.4 |
| `/pdf-reader`, the sealed page that draws a page of a PDF ([operator-workspace.md](operator-workspace.md)) | Yes: one file, the same for everyone | A static file with a policy of its own | v0.8.1 |
| Sign-in, the second factor, first boot, invite codes and the sign-in of the `kelva` tool | Yes, with the lockouts of sign-in | No principal exists yet | v0.4 |
| `/healthz` | Yes, on the HTTPS listener only, not through the site link | Asked by machines that hold no credential | v0.4 |
| `/.well-known/kelva/keys` | Yes | [site-link.md](site-link.md) | With the site link |
| `/mcp` | No | Another protocol; every tool in it is an operation | v0.11, AI on |
| `/.well-known/oauth-protected-resource` and the token endpoint | Yes, with the lockouts of sign-in | OAuth fixes their form | v0.11, AI on |
| The return address of an identity provider | Yes, once for each sign-in begun here | OpenID Connect fixes its form | v0.17 |
| The authorization endpoint and its metadata, for sponsored agents ([agent-experience.md](agent-experience.md)) | The metadata only; the endpoint sends a person to sign in first | OAuth fixes their form | v0.17, AI on |

`/haystack/` is not in the list: its operations are catalog entries whose form Haystack sets (“Haystack as an external interface”).

**`GET /healthz`** answers `200` with the word `ok`, or `503` with the word `unavailable`, and says nothing more: no version, no site name, no cause. It is `ok` when the store is open and the core runtime's heartbeat is on time. It is answered from values in memory, takes no lock and starts no work, and the overload limit does not refuse it. When the service runtime is wedged there is no answer, so a caller uses a time limit. The cause is in `parts.list`, `node.diagnose` and `health.json`.

The node calls it itself, over its own listener, for `health.json` ([node-updater.md](node-updater.md)). **That call has a connection place and an answer of its own that no limit takes away.** It waits 10 s, and three missed in a row count as not `ok`. The node knows it by the address and port it dialled from. Without that, whoever fills the places could end the health window of an update and keep a security fix out.

**The console socket** speaks HTTP/1.1 under the same `/api/v0` paths, with the same decision function and audit, and origin “console”. It needs nothing from the service runtime, so it is the road when that is wedged; long work, such as reading a restore bundle, has a thread of its own. It offers three things and nothing else:

| What | Who may | Which |
| --- | --- | --- |
| Reads of the box's state | Whoever can open the socket; the node records the operating system user that connects | `describe.site`, `parts.list`, `parts.get`, `node.diagnose`, and the reads behind `kelva console`: listeners, certificates, networks, the last health events, the state of an update, and `logs.read` without personal fields |
| The other catalog operations whose entry is marked for the console | A person who has signed in on the socket, with the right the entry names | `parts.restart`, `parts.park`, `parts.unpark`, `node.restart`, the list of claims and one claim, the state of a point, a person's release, tripping a stop switch, confirming a move and setting a device aside, also while the API is not open (AIO-1275), the acts of an update, a restore, a rollback, a change of the remote address ranges, the undo of a change that waits for its confirmation |
| Acts that belong to the box alone, under `/console/` | Whoever can open the socket, which is the proof of presence of [configuration-identity.md](configuration-identity.md); where the act's own note asks for a sign-in too, that | The network part of first setup; a restore during first setup, when nobody can sign in yet; `recover`; `decommission`; the rotation of the data key, the recovery key, the node authority and the node signing key; the listener's certificate (`reissue`, `renew`, `source`); the remote access switch; `index-reset`; the updater's request to stop |

A person signs in on the socket with a password and the second factor. The core checks them, one at a time, on a thread of its own. An account that signs in only through an identity provider cannot sign in there; its person uses a linked local password there, or the local administrator does (“What can still keep a release off the network”). Another act joins the last row only by a change of this table. A request for `/console/` on any other door gets the answer of an unknown route.

### Errors an agent or a script can recover from

An error is a problem document (RFC 9457) with a stable code beside the sentence. Codes are part of the surface and use underscores: the gate lists them and a code is never reused for another meaning.

```json
{
  "type": "https://kelva.example/errors/out_of_bounds",
  "code": "out_of_bounds",
  "status": 422,
  "detail": "62.0 degF is outside the range this grant allows.",
  "field": "value",
  "rule": "grant_value_limits",
  "allowed": { "min": 52.0, "max": 60.0, "unit": "degF" },
  "sent_to_device": false,
  "next": ["commands.plan"]
}
```

Three cases are always told apart, because a retry is right for one and dangerous for another:

| Case | Meaning | Safe to retry |
| --- | --- | --- |
| Refused | The node decided no. Nothing was sent to a device. | After fixing what the code names. |
| Failed | The node sent it and the device answered with an error. | Only after reading the point again. |
| Unknown | The node sent it and no answer came. The claim is marked unknown and the node does not resend. | No. Read the point and its claims first. |

The address in `type` is a placeholder. Diagnostics that come from the engine keep the engine’s own stable code names (`DiagCode`), so a load refusal reads the same in the API as in the engine’s reports.

## The event stream and webhooks

Live data is pushed, not polled. One endpoint, `GET /api/v0/stream`, serves Server-Sent Events to the workspace, to scripts and to any other client.

A caller names topics and a selection. Topics are samples, events (alarms and fault cases), claims, deployments (those of rules from v0.5.1), proposals, jobs, device health, occupant requests, comfort calls, the site model, node health and, from v0.7 Diagnose, live logic. The live logic topic takes one deployment as its selection, needs the Read logic right, sends the newest set of internal values at the frame rate or once a second, whichever is slower, and ends after an hour unless the caller renews it ([graph-views.md](graph-views.md), “Live mode”). A selection is a list of ids, a piece of equipment, or a filter. The issue that builds a service adds its topic: the node log (v0.4), drafts and revisions, the stop switches (v0.6), and an update's progress (v0.12) are topics too.

A short selection travels in the address. A longer one does not fit a request head, so `POST /api/v0/stream/selections` takes it as JSON of at most 128 KiB, one at a time for a caller (a second waits), and answers with a handle, which the stream's address then names. A selection past 2,000 points is refused with `too_many_points` and a hint to use equipment or a filter. The handle is random and no entity id. It works only for the principal and session that made it and lives in memory: it ends 5 minutes after it was made or after its last stream closed, at sign-out, and at a restart. A stream that names an ended handle is refused with `selection_gone`, and the client sends the selection again. The call is a read, so a credential that may only read can make it, and it takes no key. Rights are not checked here but when the stream opens: its first message lists the ids it does not carry, in the same words for one that does not exist and one the caller may not read.

| Behaviour | Rule |
| --- | --- |
| Start | The stream opens with a snapshot of the selection, then sends changes. A snapshot is made and sent in messages of at most 64 KiB, and the last one says that it is complete. A client never needs a separate first read. |
| Order and resume | Every event has a sequence number. A client that reconnects sends the last one it saw with the id of the journal it came from (`jn_`), and gets what it missed. A restored store has another journal id, because it gives numbers a second time; a client that names the old one gets a `reset` and a new snapshot, as for a gap (AIO-617, AIO-666). Events, claims, deployments, occupant requests and comfort calls are replayed from the node’s one journal, which lives in a bottom crate and is written in the same transaction as every change (AIO-79), in its one sequence space. An application sees a number of its own on the occupant topics, not the journal’s, and a request’s event is written just after its change ([occupant-services.md](occupant-services.md), “Events”). Samples are held only in memory. |
| Gap | If the journal or the sample buffer no longer holds what was missed, the node sends a `reset` event and a new snapshot. It never pretends continuity. |
| Coalescing | For samples, only the latest value per point is kept for a slow reader. Events, claims and comfort calls are never coalesced, and neither is the start or the end of an occupant request. A request’s changes among `running`, `partly` and `held_back` are told once they hold for 30 seconds, at most 12 an hour, with the status of that moment. |
| Slow reader | A reader that falls behind on events, claims, occupant requests or comfort calls, or does not take a message whole within 10 s, is disconnected with `slow_reader`. The node never queues without bound. |
| Rights | Checked when the stream opens and again when a grant, the model section of the site revision or a stop switch changes. An act that only takes authority away has the streams of those concerned, and of the agents they sponsor, checked again the moment it counts, before any revision has it ([configuration-identity.md](configuration-identity.md)). |
| Filters and the model | A filter is resolved against the model section of the published site revision, cited by revision number and section digest. When a revision changes that section the stream says so and re-resolves; a revision that changes only another section does not. |
| Field traffic | Opening a stream changes nothing on the field network. The node collects enabled points at their own rates (AIO-8) and the stream carries what is collected. |
| Limits | At most 2,000 points for a stream, 16 streams for one caller, all sessions together, and 160, 400 or 800 for the node by class: 16 for each of the 10, 25 or 50 workspace sessions of the design load. A heartbeat every 15 seconds. The caps are guesses for the bench. Eight for a caller, the first figure, is fewer than the tabs one operator keeps open (amended 2026-12-22, AIO-483). “How the node serves a request” says whose stream makes room when all are taken; it is told `place_taken`. |

Server-Sent Events are recommended over WebSocket because the traffic is one-way, it is plain HTTP, browsers reconnect by themselves, and it passes through proxies and a future site link without special handling. A WebSocket can be added later with the same event shapes. The frame instants a client sees for a sequence are the host’s `t0 + k * period` values until the engine’s frame helpers land.

### Webhooks

A webhook sends events out to a system that cannot hold a stream open, such as a maintenance system (the work handoff decision of 2026-12-18).

- Events only: alarm raised and cleared, fault opened and closed, work item changed, deployment state changed, proposal waiting, occupant request and comfort call status. Never samples. The last two only to an endpoint that names an application, which receives what that application’s stream would.
- The body is the same event shape as the stream.
- Each delivery is signed with a per-endpoint secret over the body and a timestamp, so a receiver can reject forgeries and replays.
- Delivery is at least once, with backoff, a bounded queue per endpoint and a visible list of failures. A receiver must tolerate duplicates.
- Registering an endpoint is an administrator action and is audited. The node refuses addresses on its own field networks.

## Describing the site and what the caller may do

A client that has never seen this site can learn it from the API alone. Meaning travels with the data, so no client infers anything from a point name.

| Operation | Returns |
| --- | --- |
| `describe.site` | Site name and time zone, node version, engine version, vocabulary pack versions, the published site revision number and the model section’s digest, counts by class, and which features are on, AI included. |
| `describe.vocabulary` | The classes, quantities, units and point roles this site uses, with their definitions. |
| `describe.operations` | The catalog, filtered to what this caller may call, with schemas and error codes. |
| `describe.openapi` | The OpenAPI document of the node's version, the same for every caller (“One catalog of operations”). |
| `describe.me` | Who the caller is, its sponsor if it is an agent, its grants in readable form, its autonomy level, what is left of its budgets, when its credential expires, and the state of the stop switches as the command ledger holds it (AIO-183). |
| `authorize.explain` | For one operation and one target: allowed or refused, and the rule that decided. Nothing is changed and nothing is sent. |
| `model.equipment`, `model.points` | Equipment and points with class, owner, quantity, unit and role, from accepted facts. Proposed facts are returned only when asked for and are marked proposed. |
| `points.control` | Why this output has its present value: the claim in control, the claims it shadows, and the audit record behind each (AIO-15). |

Three rules hold for every answer:

1. **Provenance comes back with the data.** An answer names the site revision and model section digest, the sample times and, for a fault, the rule and the inputs behind it. An agent can then cite its evidence to a person.
2. **Answers are bounded.** Lists page. Histories and large selections offer a summary form (counts by class, statistics per column) so a large site does not flood a model’s context or a script’s memory.
3. **Rights are readable before they are used.** This is the command authority rule, applied to every operation and not only to writes.

## Changes: plan, commit and propose

The API holds no write logic. Each kind of change has one path, owned by the note that designed it.

| Change | Path | Who may finish it |
| --- | --- | --- |
| Command a point | `commands.plan`, then `commands.commit` with the plan token. Command authority decides. | A person, or an agent at level 3 inside its bounds. |
| Release a point | One call and no plan: `claims.release` for one claim, or its form for a list of at most 100 claims. It has the line of its own of “How the node serves a request”. “Release every override on this air handler” is such a list. The definition of the action gives the right for this list. | Whoever command authority lets end the claim; an agent only its own, and it proposes the release of another writer's. |
| Run a named action | `actions.plan`, then `actions.commit`. The action’s definition sets the bounds. It never carries a release. | Any holder of Invoke on that action; an agent only where the action’s definition gives it the commit road ([agent-tools.md](agent-tools.md), “Named actions”). |
| Change the site model | Edit a draft, then publish (AIO-9). | Anyone with the right may edit a draft. Only a person accepts facts. A person publishes; an agent at level 4 with the Publish right may publish a draft of its own label and additive changes. A shadow run that an agent starts changes no site model. |
| Deploy a sequence or rule | Admit, bind, run in shadow, propose, promote (AIO-31). | Only a named person promotes. |
| Grants, the level table, a stop switch reset, users, webhooks | Administrator operations with a fresh sign-in. | People only. Never offered to an agent. One exception for people: a person holding Connect own agent makes one sponsored agent for themselves at Observe ([agent-experience.md](agent-experience.md)). |

### Plan and commit

A plan runs the same decision function as the real change and returns what would happen: applied, shadowed by a named level, or refused with a code, with every limit that applied. It also returns a plan token.

- The token is sealed by the node, bound to the caller, usable once, and short-lived (candidate: two minutes).
- A commit that presents the token is refused with `state_moved` if the claims, the site revision or the device’s state changed since the plan.
- An agent cannot commit without a token. The writes that are not commits are a closed list ([agent-tools.md](agent-tools.md), “Writes that need no plan”). A person’s client may commit directly; the node runs the same decision either way. The workspace always plans first, because the plan is what it shows as the preview.
- The result is one of four outcomes: applied, shadowed, refused or failed.

### Proposals

A proposal is how a caller that may not finish a change hands it to a person who may. It wraps a validated plan with a reason.

- The node builds what the approver sees from the plan itself: target, current value, proposed value, bound, expiry and predicted outcome. The proposer’s own words are shown as a marked, untrusted note and nowhere else.
- At approval the plan is run again, and the approver sees the fresh result. Approval of a plan that would now be refused is refused.
- No caller approves its own proposal. A proposal expires. Approval performs the act the approver chose, as that person: a node-held setting change, a schedule edit or an override with an end date. It passes the same checks as if the person had made it directly, and its record links the proposal.
- Proposals queue with AI off and with the agent gone. They are ordinary records. Stop agents withdraws the ones agents made (owner, 2026-12-21).
- How many may be open, duplicates, lifetimes and what the proposer hears back are in [agent-tools.md](agent-tools.md), “Limits on proposals” and “Watching”.

## Identity, sign-in and agent identity

Every call has a principal, and there are three kinds that call the API. Sequences and schedules are writers inside the node and never callers.

| Principal | What it is | Credential | Rights come from |
| --- | --- | --- | --- |
| Person | An operator, integrator, engineer or administrator | Sign-in, then a browser session | Roles and grants |
| Service | A program: a tenant app, a maintenance system, a script, a portfolio service | A token issued by an administrator, with an expiry | Its own grants |
| Agent | A model-driven client, sponsored by a person or standalone | A short-lived token issued to the agent record | Its grant; for a sponsored agent, capped by its sponsor’s rights at the moment of each call. Until agent records arrive at v0.11, an agent reads with an application token marked as an agent’s ([agent-experience.md](agent-experience.md), “Signing in”) |

### Sign-in

- Local accounts are built in, with passwords hashed by Argon2id. A node on an isolated network needs nothing else.
- A site with an identity provider can use it through OpenID Connect. The node is a client of that provider and is not itself a provider for others.
- Tokens are opaque random strings, stored hashed and looked up on every call. Revocation is therefore immediate. One node has no need for self-contained signed tokens.
- Administrator operations need a fresh sign-in, as the command authority note requires.
- The first milestone has no sign-in and listens on localhost only. Sign-in and roles arrive at v0.4 Serve, when the listener opens to the management network.

Password rules, invite codes, lockout and what a session holds are in [configuration-identity.md](configuration-identity.md); certificate handling is in [node-lifecycle-security.md](node-lifecycle-security.md).

### One decision function

The catalog dispatch calls one function for every operation: principal, operation, target, in; allowed or refused with a rule, out. Cedar sits behind it (decided 2026-12-20, AIO-59); the [configuration and identity note](configuration-identity.md) says how. Every right any note names is listed in one rights register, with its note, its default roles and whether an agent may hold it (AIO-113). The API surface does not depend on the engine, and `authorize.explain` is that same function without the side effect.

### What an agent is

| Property | Rule |
| --- | --- |
| Sponsor | Two kinds, by the owner’s decision of 2026-12-19. A sponsored agent has one named person as sponsor; the workspace assistant is always this kind. A standalone agent has no sponsor: an administrator creates it with a fresh sign-in and gives it its own grants. It keeps running when staff change. |
| Rights | Sponsored: the agent’s grant, cut down to what the sponsor holds now. If the sponsor loses a right or is disabled, the agent loses it on its next call. For Shadow own draft, which no person holds, the sponsor needs Fault work (a rule) or Publish (a routine) at that place. Standalone: its own grant only, and it publishes only label and additive changes with the Publish right (AIO-17), and a shadow run of its own draft with Shadow own draft ([agent-tools.md](agent-tools.md)). Every other rule in this table applies to both kinds, and no agent of either kind can hold an administrator operation. |
| Scope | Equipment classes and point roles from the site model, as in the command authority grant. |
| Autonomy | A level from 0 to 4 per kind of action, set by an administrator. See the table below. |
| Budgets | A request rate, and the device write budgets command authority enforces. `describe.me` shows what is left. |
| Credential | An access token that lasts at most an hour (15 minutes on a remote road), renewed with a secret held by the agent’s host through the OAuth client credentials grant ([agent-experience.md](agent-experience.md)). The agent record itself expires and its sponsor renews it, or an administrator for a standalone agent. Candidate ceiling: 90 days. Both figures are guesses. |
| Off switches | Three: the sponsor (if there is one) or anyone with End access disables the one agent; anyone with Trip Stop agents trips it for the site; an administrator turns AI off for the site. |
| Misbehaviour | Repeated refusals in a short window suspend the agent to observe only. A person restores it. |
| Never | Create an agent, a grant or a token. Raise its own level. Approve its own proposal. Use the Emergency level. Be treated as on site. |
| Audit | Every record names the agent, its sponsor or the administrator who created it, the interface it came through, and a digest of what it was shown. |

| Level | Name | Catalog operations open to the agent |
| --- | --- | --- |
| 0 | Off | None. Calls are refused with `agents_stopped` or `ai_off`. |
| 1 | Observe | Read operations inside its scope. Start a replay with the Run replay right, and take back its own proposal or job. |
| 2 | Propose | Also plan, create proposals, and add marked notes and draft work items. |
| 3 | Act within bounds | Also commit the changes on the commit road inside its grant’s limits, a command at the Agent level always with a lease; renew and release its own claims; run a probe with the Diagnose right. |
| 4 | Author | Also write model drafts, submit sequences or rules for verification, and, with the Publish right, publish a draft of its own label and additive changes; with the Shadow own draft right, start a shadow run of a rule or routine it wrote. Never accept or promote. |

## The agent interface

The agent interface is an MCP server inside the node, served at `/mcp` on the management listener (the assistant reaches the node over its agent socket instead, [assistant-process.md](assistant-process.md)) and behind the same sign-in and decision function as the HTTP routes. Its tools are generated from the catalog entries marked for agents. With AI off for the site the route is not mounted at all.

### What the Rust SDK gives us

The official Rust SDK, `rmcp`, was read at release 3.16.0 (2026-12-17). It fits this design closely.

| Fact read in the SDK | Consequence for the node |
| --- | --- |
| Its HTTP server is a Tower service that mounts on an axum router at one path. | `/mcp` lives in the same axum application as the API, with the same TLS, sign-in and limits. No second network listener; the assistant reaches the same application over the agent socket ([assistant-process.md](assistant-process.md)). |
| It serves the 2026-07-28 protocol revision statelessly: no session id, no standing GET stream, no resume. Older revisions keep per-session state unless `legacy_session_mode` is turned off. | The node turns legacy session mode off, so the MCP door holds no state of its own for any revision. All state is in the node’s services, which is what the catalog already assumes. |
| A tool can be registered at run time from a schema and a closure (`ToolRoute::new_dyn`), not only by macro. | Tools are built from the catalog at start-up, so the HTTP route and the tool share one schema by construction. |
| The HTTP request’s parts, including what the node’s own middleware attached, reach the tool handler. | The principal is resolved once, by the same middleware as for HTTP, and handed to the tool call. |
| Host checking is on by default and allows localhost only. Origin checking is off by default and must be switched on. | The node sets both explicitly and tests them. |
| Its OAuth support is for the client role. The server examples do bearer checks in their own middleware. | The node checks its own agent tokens, and serves OAuth protected resource metadata for `/mcp` so an agent host can discover how to sign in ([agent experience](agent-experience.md)). |
| It supports `subscriptions/listen`, multi round-trip requests (which carry elicitation), the tasks extension and sampling, which the revision deprecates. | None is used in the first agent milestone. Watching points is the `kelva_watch` tool with a cursor, because few hosts open a subscription stream. Sampling is never used. |
| It follows semantic versioning with a stated policy, needs Rust 1.88 or later, and passes the conformance suites for 2025-11-25 and 2026-07-28. | It can be pinned exactly, as rusty-bacnet does, and it builds on the node’s toolchain (1.99.1). |

rusty-bacnet pins `rmcp` to an exact version and takes a release only after it has aged two weeks, because the SDK had three major versions and two server-side advisories in 2026. The node should adopt the same rule and keep `rmcp` inside `kelva-api`.

### Rules for tools

1. **Few tools that compose.** Tools are named `kelva_*` and are not one per route. A tool groups the operations that answer one kind of question.
2. **The tool list depends on the site’s configuration and the caller’s grants, never on what is happening at the moment.** The protocol allows a list to vary by authorization. Tripping a stop switch does not change the list; the calls are refused with a code.
3. **Every result is structured**, with an output schema and a short text rendering of the same data.
4. **Targets are ids.** A tool that changes something never resolves a name. Names are strings anyone on the field network can set.
5. **Text from devices and people is data.** It comes back in a marked envelope, cleaned and capped. It never appears in a tool description, a title or anything the node writes as its own words.
6. **A call that returns untrusted text cannot also write.** Reading and changing are always separate calls, with the plan between them.
7. **Plan is the only road to a change.** The commit tool takes a plan token and nothing else. The few writes that need no plan, a release and a renewal of the agent's own claims among them, are a closed list the gate holds ([agent-tools.md](agent-tools.md), “Writes that need no plan”).
8. **Limits are in the schema and in the result.** A write tool states its bounds, and each result says what is left of the budget.
9. **The node never asks the caller’s model to do work for it**, and never treats a confirmation from the agent’s host as a person’s approval. Approval happens in the workspace, by a signed-in person.
10. **Annotations are hints.** The node enforces policy itself whatever a tool is annotated as.

### First tool set

| Tool | Purpose | Lowest level |
| --- | --- | --- |
| `kelva_describe_site` | The site, its vocabulary pack version and what is switched on; class search and class detail are `kelva_vocabulary` | 1 |
| `kelva_vocabulary` | Search the pinned vocabulary pack by words; a class's ancestors, quantity, kind and expected unit ([device-onboarding.md](device-onboarding.md)) | 1 |
| `kelva_check_proposal` | Dry run of proposed facts against the acceptance checks and the pack's shapes, bounded as [site-model.md](site-model.md) says | 1 |
| `kelva_try_rule` | What a draft naming rule or device profile would propose, miss and clash with over the site's points | 1 |
| `kelva_fit_template` | Library templates ranked by fit for a device or a set of points, with missing and extra points | 1 |
| `kelva_my_permissions` | What this agent may do, its budgets and expiry; explain one case | 1 |
| `kelva_find` | Equipment and points by filter, with meaning; summary form for large answers | 1 |
| `kelva_read_points` | Latest samples with quality and age | 1 |
| `kelva_point_control` | Why an output has its present value | 1 |
| `kelva_history` | Trend rows, or statistics only | 1 |
| `kelva_alarms` | Alarms and events | 1 |
| `kelva_faults` | Faults with the rule, the evidence and the playbook. A case's logic snapshot is `kelva_deployments`' to read, with Read logic | 1 |
| `kelva_deployments` | Sequences and rules: state, shadow divergence | 1 |
| `kelva_watch` | Changes since a cursor to points (at most 500), alarms, cases, deployments, device health, and the agent's own claims, proposals, remarks, look-agains and jobs, with a 30-second wait ([agent-tools.md](agent-tools.md)) | 1 |
| `kelva_plan` | Dry run of any kind of change the agent may commit or propose | 2 |
| `kelva_propose` | Hand a plan to a person | 2 |
| `kelva_commit` | Carry out a plan | 3 |
| `kelva_release` | Release this agent’s own claims | 3 |
| `kelva_draft_model` | Propose classes, site types, relations and bindings, or a draft naming rule or device profile, in a draft | 4 |

More tools, for diagnostics, schedules, energy, reports, drafts, settings, logs, replay, notes, the agent's own open work, cancelling and renewing, are in [agent-tools.md](agent-tools.md), “The tools added”.

The four onboarding reads (`kelva_vocabulary` through `kelva_fit_template`) change nothing. `kelva_try_rule` and `kelva_fit_template` return point and device names read from the field, so their results carry those names in the untrusted text envelope (rule 5) (design lead, 2026-12-21, [device-onboarding.md](device-onboarding.md)).

Never offered as a tool: tripping or resetting a stop switch (the rights register's never; `kelva_stop_agents` was removed by the agent experience note), promoting a deployment, accepting model facts, publishing anything but a draft of its own label and additive changes or a shadow run of its own draft, an occupant request of any type, approving a proposal, anything about grants, users, tokens, the level table or webhooks, the Emergency level, node update and restore. The full list is in [agent-tools.md](agent-tools.md), “Not for agents”. Replay against history is the tool `kelva_replay`, on the design in [histories.md](histories.md) (AIO-62).

### The existing MCP servers

| Server | Relation to the node |
| --- | --- |
| bacnet-mcp (rusty-bacnet 0.16.0) | A tool for an engineer’s laptop: discovery, decoding, trend and alarm reads, and guarded writes under its own ledger. It is its own BACnet client. The node does not embed it, because that would be a second way to equipment around command authority. At a Kelva site it should run read-only; a write from it would appear to the node as an outside writer. Reused as ideas: the untrusted envelope, signed cursors, the cost block, layered rate limits, and “refused” kept apart from “sent then failed”. |
| The MCP server in rusty-haystack’s app shell | Ideas only, by the decision of 2026-12-19. |
| The MCP server of an earlier private prototype | Archived. The one idea kept is that both doors call one application layer. |
| The engine | Has no MCP server and needs none: it has no listener by rule. Agents reach engine results through the node. |

### Where the model runs

The node contains no code that calls a model. An assistant in the workspace is a separate, optional process that holds the provider interface and connects to `/mcp` as an agent whose sponsor is the signed-in person. An outside agent host, such as Claude Code on an engineer’s machine, connects the same way. Remove the assistant process and nothing else changes, which is the AI-optional rule made physical. Decided by the owner on 2026-12-19 (AIO-161): the assistant ships as its own package, built from the same repository and released with the same version number as the node, so a site that never opts in installs nothing that can call a model (with the package installed and AI off, the assistant is parked and makes no model call; [assistant-process.md](assistant-process.md)). It supports two providers in the first release, Claude through the Anthropic API and an OpenAI-compatible endpoint that also covers local models. The provider interface stays provider-neutral, a site picks its provider in configuration, and with no provider configured the assistant is off.

A cloud-hosted connector needs a public HTTPS address. A site node should not have one. Such agents wait for the site link (remote access, FS-29) and are not a first-release target.

## Occupant request actions

An occupant asks for a bounded thing and never commands a point. The site defines request types; each one is an Invoke action from the command authority note.

| A request type fixes | Example |
| --- | --- |
| Name and wording | “Too warm” |
| Where it is offered | Office spaces on floors 2 to 5, by filter |
| Effect | Lower the zone’s cooling setpoint by 1 °F |
| Bound | Never more than 2 °F from the scheduled setpoint |
| Duration | An adjustment: 2 hours, then released. After hours: the end the occupant asks for, such as 22:00, within the type’s limits |
| Rate | An adjustment: 2 per space per hour. After hours: the limits in [after-hours-requests.md](after-hours-requests.md) |
| Hours | An adjustment: while the space is occupied, by schedule or by an after-hours request. A separate type covers after-hours air |
| Level | The Request level (13) of the command authority level table: below Demand, people and agents, above sequences (decided 2026-12-19, AIO-159) |
| How requests combine | Fixed by the kind of request type, *adjustment*, *after hours* or *report*; see “Kinds of request type” below. Stop automation releases request claims, ends the requests behind them and refuses new ones |

### Kinds of request type

| Kind | Example | Two requests on the same point |
| --- | --- | --- |
| Adjustment | Too warm, too cold | The latest request inside the bound wins and restarts its duration. The bound is measured from the value beneath, so requests never stack. An opposite request cancels the first (decided 2026-12-19, AIO-159) |
| After hours | Air until 22:00 | Every accepted request is kept, and the air runs until the latest end. A later, shorter request never ends another tenant’s air early (owner, 2026-12-21, AIO-159) |
| Report | Stuffy, noise | Has no effect and no point. It becomes a comfort call for staff ([occupant-services.md](occupant-services.md), “The report type”) |

Two tenants on one air handler show why. One asks for air until 22:00, then the other until 20:00. Under “latest wins” the first would lose its air at 20:00.

For after-hours requests this means:

- The point still carries one Request claim, held by the request service. Its end is the latest end of the requests in place ([command-authority.md](command-authority.md), “Two writers at one level”).
- Each request keeps its own start, end, status and occupant reference, so its use can be recorded on its own.
- Cancelling one request ends only that request. The air stops when none is left (design lead, 2026-12-21).
- An adjustment and an after-hours type never share a point: a type that could command a point the other kind commands is refused when it is saved (design lead, 2026-12-21).
- When the claim ends early, for example at Stop automation, every request behind it ends with its own status and cause, and none comes back at a reset, a restart or a restore (design lead, 2026-12-21).

What an after-hours request commands, booking ahead, limits, cancelling, restarts, a lost link and the list of statuses are in [after-hours-requests.md](after-hours-requests.md).

### Operations and callers

The API offers four operations to an app: list the request types offered for a space, submit a request, read its status and cancel it. Staff can also list requests, plan and make an end of one or of all on a point, and keep one whose app lost its access ([occupant-services.md](occupant-services.md), “Operations”). The status read and the cancel answer another app’s id like one that does not exist. A submit returns accepted or refused with a code and an end time. Accepted for now means starting: the status says when the air is on.

The caller is a tenant app, which is a service principal with Invoke on named request types over named spaces. The app passes an opaque reference for the occupant. The node keeps it on the request only, as untrusted text, blanks it after 13 months and never copies it into the audit trail, which names the app and the request (owner, 2026-12-21, AIO-270). The node keeps no occupant accounts in the first release. A rate applies per space, and that is the one the node relies on, since the reference is text the app chooses. An adjustment type may add a rate per occupant reference, so one person cannot starve a floor while the app tells people apart honestly.

Before the site link ships, a tenant app reaches the node over the site’s own network or a VPN road. A VPN road is remote, so the app’s grant needs the remote flag there, under the rules for its party ([remote-administration.md](remote-administration.md), “Remote as a permission”). Afterwards an off-site tenant app may also use the link, under a setting that covers occupant requests and no other write, off by default ([site-link.md](site-link.md), “Control in”; owner, 2026-12-21, AIO-51).

Submitting, cancelling or ending an occupant request, of any kind, is never an agent operation (design lead, 2026-12-21). The node refuses it to an agent, and to any token marked as an agent’s, even when the grant names the request type, and offers no proposal for it. Otherwise an agent could place a Request claim that Stop agents does not release. A tenant app stays an application whatever software it runs inside: its requests keep their bounds, and Stop automation ends them.

With no tenant app, an operator submits the same request on an occupant’s behalf, through the same operations or on the workspace’s Occupants page ([occupant-services.md](occupant-services.md), “The staff page”). With AI on, a conversational intake belongs to the tenant app and ends in the same operations.

## The extension model

The node is extended at four seams. None of them puts another party’s application code inside the node process.

| Seam | What it adds | How | When |
| --- | --- | --- | --- |
| API client | Apps, dashboards, tenant apps, analytics, maintenance links, a portfolio service | A service principal with grants; HTTP, the stream and webhooks | From v0.4 |
| Content | Sequences and fault rules from the library, equipment templates, device profiles, request types, report templates | Schema-checked data with a digest, imported through the API | As each service lands |
| Driver | A new protocol or device family | A compiled-in Rust crate now; later a signed WebAssembly file in a locked process beside the node ([driver-plugins.md](driver-plugins.md), AIO-8) | Loader on demand after the first release, no date (owner, 2026-12-23) |
| Agent | Model-driven work | The agent interface | v0.11 |

A commercial product, a hosted or portfolio service included, uses the public API only. If it needs something the API lacks, the operation is added to the catalog for everyone. There are no private routes. This is what keeps the open core honest and the fork unnecessary.

Not offered: plugins that run inside the node, scripts stored and run by the node, and routes mounted by a third party. Each would widen the safety case of a process that commands equipment. A driver plugin does not change this: it runs in its own locked process, decodes a protocol and calls no operation of this API ([driver-plugins.md](driver-plugins.md)). A later kind of extension would follow it and stay outside the node process too.

Clients are generated from the OpenAPI document. The TypeScript client is the one the workspace uses, so it is exercised every day. A Python SDK for notebooks and data work follows at v0.12. A command line client is one more API client.

## Haystack as an external interface

Serving Haystack lets analytics tools that already speak it pull a Kelva site’s data without new code. The node serves a read-only Haystack and Brick view of the site on its existing HTTPS listener in v0.17 Integrate (owner decision, 2026-12-20, AIO-531; it replaces the earlier “after the first release”). There is no new port, and the view takes no write. It is an adapter in `kelva-api`: each operation is a catalog entry checked by the same decision function as the native reads. The Haystack operations are listed by `describe.operations` and in the rights description, but not in the OpenAPI document, because their wire format is Haystack’s, not the API’s JSON. No operation of the view has agent exposure: agents read the native API and MCP.

**One setting.** One setting in the Integration group turns both views on, as the settings note lists it; it is off by default. While it is off, `/haystack/` and `model.graph` answer 404. Turning it on is a looser change (Administer access, a fresh sign-in and a reason), and the register marks it as widening remote reach, so a remote session cannot turn it on (`setting_remote_cannot_widen`).

**Who may call it.** Application principals (`ap_`) only; a person, an agent or a node service is refused on `/haystack/` (configuration-identity note: a node service has no credential an outside caller could present).

- *An application token.* Sent as `Authorization: BEARER authToken=…`, it works on every road the application’s grant allows. On a remote road it is taken only under the grant’s remote flag or an open access window that names the application, inside the remote ceiling (remote administration note, “Remote as a permission”); the 15-minute remote token of that note is a rule for agents and does not apply.
- *Haystack’s own sign-in.* `HELLO`, then SCRAM with SHA-256, against a Haystack secret on the application. Because SCRAM is a password exchange with no second factor, it is refused on a remote road (the second-factor floor of the remote administration note); there a client uses an application token.
- *The Haystack secret.* The node makes it: 256 random bits, shown once, rotated or removed by Administer access with a fresh sign-in, each act journalled without the secret. A person never chooses it. The node keeps only salt, iteration count, stored key and server key, encrypted under the data key in the secrets table. Iterations default to 10,000, and never fewer than 4,096 (RFC 7677’s floor); a random secret, not the count, carries the strength. PLAINTEXT, BASIC and SHA-512 are refused.
- *The exchange.* At most 64 open handshakes on the node and 4 per source; each expires after 30 seconds and is used once. A source is an IPv4 address or an IPv6 /64, here and in the counts below. An unknown name gets a salt and iteration count derived from it by HMAC-SHA-256 under the view's salt key, 256 random bits the node makes when the view is first turned on and keeps under the data key in the secrets table, never exported; so the answer is stable across calls and does not reveal which names exist. The view keeps its own failure counts, built with its SCRAM issue (AIO-770, v0.17). The listener lockout of the API security pass (AIO-155, v0.12) is there before it and may take over the per-source count only, never loosen it; the count per application stays the view's own: 10 failed proofs from one source in 15 minutes refuse SCRAM from that source for 15 minutes, and 5 failed proofs for one application in 15 minutes pause SCRAM for that application for 15 minutes, while its tokens keep working. A refused exchange counts as a failure and is answered like any other. The node tracks at most 4,096 sources; a source leaves the table 15 minutes after its last failure. While the table is full, a SCRAM attempt from a source not in it is refused with 429 and no count is dropped to make room. Both counts and the handshake cap can be tripped by someone else, but they stop SCRAM only: application tokens keep working. Proofs are compared in constant time.
- *The token SCRAM issues.* A token of the application with a one-hour life, accepted only on `/haystack/*` and only on the site network (refused on a remote road, like the exchange that issued it), stored hashed, audited, and listed with the application’s open sessions. `close` revokes a SCRAM-issued token and does nothing to any other.

rusty-haystack’s core crate has the server half of SCRAM and the Zinc and Haystack 4 JSON codecs (read in `rusty-haystack-core` 0.10.1); it keeps no handshake store, so the bounds above are the node’s. The node does not use the crate’s server or app crates (decision of 2026-12-19).

**Operations served** (Haystack 4.0, `haystackVersion` 4.0 in `about`).

| Operation | What it answers | Bounds | Audit |
| --- | --- | --- | --- |
| `about` | The node’s name, product, version, Haystack version, server time and time zone | None needed | Counted |
| `ops`, `filetypes` | The operations of this table and the two encodings, nothing more | None needed | Counted |
| `read` by filter | One row per matching entity the caller may read | Filter text at most 2,048 bytes, at most 64 terms, a `->` path at most 3 deep. `siteTag()` and `siteType()` are refused on this route. A `->` path that reaches an entity the caller may not read stops there and matches nothing. At most 10,000 rows: a request that matches more without a smaller `limit` is refused, never cut short | Counted |
| `read` by ids | One row per id, in request order; an unknown id and an id the caller may not read both get an all-null row, so the answer shows neither existence nor order shifts | At most 1,000 ids | Counted |
| `nav` | One level of the location tree: site, building, level, space, equipment, point. Equipment with no space is listed under its site after the buildings | 10,000 rows, refused over the cap like `read` | Counted |
| `hisRead` | Raw history of one or more points for a Haystack range | At most 32 points; the raw read’s sample ceiling and time budget count across all points of the call; over them, refused | Counted |
| `close` | Ends the session and revokes its SCRAM-issued token | None needed | Recorded always |

Not served: `defs`, `libs`, Haystack 3’s `formats`, the watch operations, `pointWrite`, `hisWrite` and `invokeAction`. A client polls `read` instead of watching. A Haystack write stays later, if at all: its point write has its own priority levels, mapping them onto the node’s named levels is a design question of its own, and a write would still go through plan and commit.

**Answers and refusals.** As Haystack 4 does, a request that fails is answered with HTTP 200 and an error grid: `err`, a `dis` sentence and the node’s stable code as `errCode`. Sign-in answers use the statuses of Haystack’s authentication chapter, and a rate refusal is 429 with `Retry-After`, as on the rest of the API. Zinc and Haystack 4 JSON are chosen by `Accept`. A request is query parameters (at most 8 KiB of query string, inside the listener’s head limit) or a request grid in the body (at most 64 KiB), parsed by the core crate inside the node’s parser bounds; the grid parser and the auth header parser are fuzz targets in suite S2.

**Rows.** Each row is an accepted entity with its generated tag set (site model note, “Going out”): `id`, `dis`, the Brick-associated markers, `siteRef`, `equipRef`, `spaceRef`, and on points `kind` and `unit`. `dis` is cleaned and capped like any untrusted text the API returns (AIO-482). The view adds:

- `tz`, the site’s zone in Haystack’s form, the last segment of the IANA name. The view builds this mapping itself, ahead of AIO-134; a site zone whose last segment is not unique in the pinned time zone database cannot turn the view on, and the refusal says why.
- `his` on points with a series.
- `curStatus` from the point’s quality: ok is `ok`, stale `stale`, bad `fault`, down `down`, disabled `disabled`, never read `unknown`. `curVal` only when the quality is ok or stale. `curErr` carries the node’s own reason code and sentence, never device text.

Never in a row: protocol addresses, proposed or rejected facts, drafts, site types, site tags and secrets.

**`hisRead`.** Values come in the point’s own unit, in the site’s zone. A sample whose quality is not ok is an `NA` row at its time. Each status mark, gap mark and overflow mark is an `NA` row at its time; a marked-invalid span is an `NA` row at its start, and its samples are left out; a span held only in the archive is an `NA` row at its start too ([histories.md](histories.md), “Reading what only the archive holds”). So a gap never reads as a flat line (histories note: every read states its gaps). A point the caller may not read gets the same answer as an unknown id: an error grid for a single id, or in a batch an empty column with `err` in its meta. Haystack defines no per-column error, so that marker is a Kelva extension and `about` says so.

**The Brick view.** `model.graph` (`GET /api/v0/model/graph`) returns the site’s instance graph for the current published revision as Turtle: the generated graph the site model note describes, from the same generator as the RDF export of AIO-286, with the revision number and digest in the graph and the pinned vocabulary pack’s versions named in its header. The module files themselves come from the vocabulary description. It needs the read right on the model for the whole site; a grant scoped to part of the site is refused with a code that names the scope. It leaves out site types and site tags, as the Haystack rows do, besides live values and protocol addresses (the BACnet reference export option stays a separate operation for an Engineer, later).

- *Where the bytes come from.* The first request after a publish writes the Turtle of the current revision to the node’s cache directory (`/var/lib/kelva/cache/graph/`, node lifecycle note) from the typed tables; it needs neither Oxigraph nor the graph path and is never backed up. One writer makes the file: it writes a temporary file, syncs it and renames it into place, and a concurrent request waits for that writer, so a crash or two first requests never serve a partial file. The current revision's file is removed at the next publish or a node update. It is streamed, at most 256 MiB; a larger export is refused with a code that names the bound. The `ETag` is the quoted digest of the bytes served, so a node update that changes the generator’s output changes it; `If-None-Match` answers 304.
- *When the publish check fails.* If the generated graph of the current revision failed the SHACL check at publish, the view serves the last revision that passed, and says so in a `Kelva-Graph-Stale` header naming both revisions. That revision's file is kept, through later publishes and node updates, until a newer revision passes; the typed tables hold only the current revision, so the file is never rewritten from them. If it is gone, the view answers 503 with a code saying no checked graph is available, rather than serve a graph that failed. The cache directory so holds at most two files, 512 MiB in all. Where no check ran (the graph path switched off on a small box), the header says the graph is unchecked.
- A SPARQL endpoint is not part of this view; it stays with the graph path (AIO-205), with its own time and row limits.

**What it changes elsewhere.** The listener table and the exposure statement show the view on the HTTPS row while the setting is on (node lifecycle note). The threat model has its own row and its S1, S2 and S3 cases. FS-04 (AIO-26) is these read-only views, at v0.17 Integrate; a Haystack or BACnet server that accepts writes stays later, apart from the Load Control object a person enables (AIO-58).

## AI off, AI on, and the build order

|  | AI off | AI on adds |
| --- | --- | --- |
| Surface | The whole HTTP API, the stream, webhooks | The `/mcp` route |
| Principals | People and services | Agents, sponsored or standalone |
| Changes | Plan and commit, proposals between people | Agents plan, propose, and at level 3 commit inside bounds |
| Description | Site, vocabulary, rights, all readable | The same answers, as tools |
| When the model or its network is lost | Nothing | Leases run out and claims release; proposals stay queued; the route keeps answering |

The catalog, the error shape, the stream and plan and commit are all needed with AI off. The agent work at v0.11 is then mostly exposure.

| Milestone | API work |
| --- | --- |
| v0.1 Thin slice | The catalog with the five operations of AIO-72, routes, the OpenAPI document checked by the gate, the stream with snapshot and resume, the error shape, an idempotency key on the command. Localhost, no sign-in. |
| v0.4 Serve | The describe operations, paging and filters, the generated TypeScript client. Sign-in, people and services, roles, the permission check on Cedar and the rights register (AIO-113), when the listener opens to the management network. `logs.read` and `logs.tail` (AIO-801). Before that listener opens: HTTP/2 with the limits of one request and one connection (AIO-1044), then the totals and places of the whole node (AIO-1055), both in “How the node serves a request”. Also `/healthz`, the closed list of routes, files in and out, stored selections (AIO-1045, AIO-1046, AIO-657). |
| v0.5.1 Faults | Model drafts, review (accept and reject proposed facts), the publish plan and publish; naming rules as checked text; the onboarding reads behind `kelva_vocabulary`, `kelva_check_proposal`, `kelva_try_rule` and `kelva_fit_template`, for people and the `kelva` tool ([device-onboarding.md](device-onboarding.md)). |
| v0.6 Command | Plan and commit, the audit view, `points.control`. |
| v0.7 Diagnose | The live logic topic, a deployment's graph, and a case's logic snapshot. The snapshot is a read of its own with the Read logic right: the case read, and `kelva_faults` with it, returns the rest of the evidence and says that a snapshot exists. |
| v0.7.1 Commission | The commissioning job and its findings, which an agent may open and note and never close ([engineering-workflows.md](engineering-workflows.md), AIO-1070). |
| v0.9 Notify | Signed webhooks on the one outbox (AIO-153, AIO-316). |
| v0.10 Sequences | Deployment operations. |
| v0.10.1 Engineer | Edit operations on a program draft; reading and saving a layout record; replay as a job, with forced inputs only for a caller with Force in replay, and a comparison of two revisions as the same kind of job; the written sequence, the checks and their answers, patterns; the roll out, which no agent starts, confirms or resumes ([engineering-workflows.md](engineering-workflows.md)). |
| v0.11 Agents | Proposals and their approval (owner, 2026-12-20, alignment review: they arrive with agents and the proposals inbox), agent records and tokens, autonomy levels, the MCP route and first tool set, the assistant as a separate process. |
| v0.12 First release | Python SDK, limits tuned on the bench, a security pass on the listener (AIO-155). The read-only Haystack and Brick view lands later, in v0.17 Integrate (AIO-531); a Haystack server that accepts writes stays later. |
| v0.16 Tenants | Occupant request actions (AIO-159), tenant and after-hours records. |

## What the service notes hand to the API

The service notes define their own resources. Each lands in the catalog as ordinary operations under the conventions above.

| From | What it asks for | How it lands |
| --- | --- | --- |
| Alarms and events (AIO-10) | One attention list over alarms and open fault cases; the node-wide journal as the stream’s source; acknowledge, shelve and out of service; agents read, note and propose; signed webhooks with a delivery id | One read operation; the stream resumes from the journal; the actions are Invoke on named actions; matches autonomy levels 1 and 2; same webhook design |
| Logging (AIO-796; [logging.md](logging.md)) | Read the node log by cursor with a search budget and tail it on the event stream; the Read logs right, with personal fields behind Read audit | `logs.read` and `logs.tail`, at v0.4 Serve (AIO-801) |
| Histories and trends (AIO-55) | Three read shapes: raw, aligned, and rollup with coverage; a list of history manifests and a fetch by digest; a served Haystack history read | Three read operations, each paged and each with a statistics-only form; two read operations for manifests, the fetch streamed and checked against its digest; an operation that starts the job of fetching a span back from the archive target; the Haystack `hisRead` of the read-only view (AIO-531) uses the raw read’s bounds |

## Options rejected

| Option | Why not |
| --- | --- |
| A separate MCP gateway process that calls the HTTP API | Two hops, two places to check rights, and the agent’s identity has to be passed along. The built-in route shares everything. |
| Embedding bacnet-mcp in the node | A second path to equipment that command authority does not see. |
| One tool per HTTP route | A long tool list costs every agent context on every call and reads worse than a few tools that compose. |
| A model client inside the node | Breaks “AI is a client, not a component” and puts a provider’s failure modes inside the process that commands equipment. |
| Agents as plain service accounts with no sponsor | Not rejected: the owner allowed standalone agents on 2026-12-19. The risk named in the draft, that nobody answers for the agent, is met by recording the administrator who created it, by the expiry on the agent record, and by a list of standalone agents on the administrator’s page. |
| Accounts for occupants on the node | Thousands of identities and a sign-in surface the node does not need. The tenant app already knows its users. |
| Approval through the agent host’s own confirmation prompt | The node cannot verify that a person answered it. |
| Self-contained signed tokens | Revocation is delayed and there is only one node to ask. |
| WebSocket as the first streaming transport | Two-way framing is not needed, and it is harder through proxies. |

## What this asks of the engine, library and drivers

Nothing new. This note files no issue in OCE, OCL or RB.

It relies on work already asked for:

- OCE #1241: a stability statement for the leverage crates, which the later replay and verify tools would call.
- OCE #1190 and #1239: the frame helpers, after which stream events for sequences use the engine’s instants.
- RB-3123: per-slot source and current priority, which `points.control` shows for other writers.
- The engine’s diagnostic codes already have stable names (`DiagCode::as_str`), so the API can pass them through as they are.

## Owner decisions needed

All eight were answered by the owner on 2026-12-19, on decision cards.

| # | Question | Recommendation | Status |
| --- | --- | --- | --- |
| 1 | What style is the API? | HTTP and JSON with OpenAPI, one Server-Sent Events stream, every operation defined once in a catalog that also generates the agent tools. | Decided by the owner, 2026-12-19, as recommended |
| 2 | Where does the agent interface live? | An MCP server built into the node on the official Rust SDK, absent until a site turns AI on. | Decided by the owner, 2026-12-19, as recommended |
| 3 | Where does the model run? | Outside the node, in a separate optional assistant process that connects as an agent. | Decided by the owner, 2026-12-19, as recommended |
| 4 | Must every agent have a sponsor? | Recommended: yes, sponsor required. | Decided by the owner, 2026-12-19, against the recommendation: standalone agents are allowed. Sponsored agents remain, capped by the sponsor. |
| 5 | How do occupants reach request actions? | Through a tenant app’s service identity holding Invoke. No occupant accounts on the node. | Decided by the owner, 2026-12-19, as recommended |
| 6 | May a commercial product use anything the public API does not offer? | No. Public API only, no private routes, and no third-party code inside the node. | Decided by the owner, 2026-12-19, as recommended |
| 7 | When does the node serve Haystack? | After the first release, read-only first. | Decided by the owner, 2026-12-19, as recommended; superseded by the owner on 2026-12-20: a read-only Haystack and Brick view in v0.8 Operate (AIO-531), moved to v0.17 Integrate on 2026-12-22 |
| 8 | How do people sign in? | Local accounts built in, with a site’s own identity provider as an option. | Decided by the owner, 2026-12-19, as recommended |

## Amendments after the cross-feature reviews

Made on 2026-12-19, in place in the text above, by owner decision (fold the review corrections into the accepted notes). Sources: the command and safety review (C, G), the data flow review (DF), the plan check and the loose ends doc. No owner decision of this note was changed.

1. Occupant request actions claim at the Request level (13), decided 2026-12-19 (G1; AIO-181). Settled since on AIO-159: Stop automation releases request claims and refuses new ones (2026-12-19), and how requests combine depends on the kind of request type (2026-12-19 and 2026-12-21).
2. An approved proposal performs the act the approver chose, as that person, and links the proposal (G8).
3. The stream and describe operations cite the site revision number and the model section’s digest, never a bare model revision (DF3).
4. The stream resumes from the node’s one journal in a bottom crate (DF17, decided; AIO-79).
5. A standalone agent publishes only label and additive changes, inside its own grants (C6; AIO-114). Since 2026-12-24 also a shadow run of its own draft, under a grant (AIO-157).
6. One rights register lists every right with its note, default roles and whether an agent may hold it (G4; AIO-113).
7. The stop switch state the API shows is the state held in the command ledger (plan check; AIO-157, AIO-183).
8. The Cedar trial (AIO-59) and the rights register (AIO-113) move to v0.2 (plan check). Amended 2026-12-20 (design lead, AIO-548): the trial is done, and the rights register is built with sign-in and the permission check in v0.4 Serve, as the milestones re-cut on 20 December place them; v0.2 Core and v0.3 Collect open no listener.
9. The assistant’s packaging and providers, loose ends questions 5 and 6, were decided by the owner on 2026-12-19 (AIO-161): its own package at the node’s version, with Claude and an OpenAI-compatible endpoint both in the first release.

## Sources, and what was not checked

Read for this note on 2026-12-19:

- The issue AIO-18 and its carry-over comment from the archived prior work; AIO-72, AIO-47 and AIO-48.
- The accepted notes: [AI-optional control](ai-optional-control.md), [command authority](command-authority.md), [sequence deployment](sequence-deployment.md), [runtime host](runtime-host.md), [driver binding](driver-binding.md), [site model](site-model.md), and the platform outline.
- rusty-bacnet at f7b6df9: the `bacnet-mcp` crate and its design document `docs/design/mcp.md`.
- The [MCP Rust SDK](https://github.com/modelcontextprotocol/rust-sdk) at release 3.16.0: its README, versioning policy, roadmap, feature list, HTTP server configuration and tool router.
- The engine at a6f44d6f: the diagnostic vocabulary crate. The kelva repository after its scaffold.
- Current versions on crates.io: axum 0.8.9, utoipa 6.0.0, rmcp 3.16.0, cedar-policy 4.16.0, openidconnect 4.1.0 (which `cargo deny` refuses today: [configuration-identity.md](configuration-identity.md), “Not checked”).

Not checked:

- The MCP specification text itself. Statements about the 2026-07-28 revision come from the SDK’s documentation and rusty-bacnet’s design document.
- Which agent hosts support which revision today. rusty-bacnet’s document lists Claude Code and Codex; that list was not re-verified.
- Nothing was built, so the claim that the catalog can generate both the routes and the tools is untested. The thin slice (AIO-72) is the place to prove it with one operation.
- The limits of “How the node serves a request”: the sums are arithmetic, and the buffers of a connection and of a stream are estimates. What hyper 1.13.1 and h2 0.4.21 offer was read in their source on 2026-12-22. One thing was run, in a small program and not in the node: ending one HTTP/2 answer alone. The Argon2id figures are the defaults of the `argon2` crate 0.6.0; how long a check takes on the reference box is for the bench.
- Stream buffer sizes, caps, token lifetimes and the plan token lifetime are guesses to be set on the bench.
- The OpenID Connect crate against a real provider. Of the Haystack server side, only the file list and signatures of `rusty-haystack-core` 0.10.1 were read (its `auth` module has the server half of SCRAM, its `codecs` Zinc and JSON); nothing was compiled, and which clients complete the exchange against it is for the bench.

### Amendment on supervision (2026-12-20)

The supervision note ([`supervision-recovery.md`](supervision-recovery.md), AIO-537) adds the `parts.*` operations (list, get, restart, park and unpark a service; the API and the log writer refuse park and stop with `part_not_stoppable`), `node.restart` (a planned restart that keeps claims, with a fresh sign-in) and `node.diagnose`. Part control is of the administer class: people only, never offered to an agent (owner, 2026-12-20, AIO-537); an agent reads part state and may recommend an action. Under overload the API answers new calls of the supervision note's last group (reads, streams, reports, diagnostics, graph builds, and agents' calls other than releases) with `503` and `Retry-After`. Every release, whoever asks, and the stop switches keep a reserved lane and are never refused for load; the console socket offers people the same, and is the only route when the service runtime is wedged.
